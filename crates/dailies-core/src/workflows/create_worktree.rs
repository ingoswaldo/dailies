//! Create a worktree session (SE-2, architecture §7): branch → worktree → copied files →
//! certificate → processes → route. Each step that creates something records it as owned
//! before the next step runs (principle 10), so a setup that fails halfway can still be cut
//! cleanly.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dailies_domain::config::merge::Origin;
use dailies_domain::config::placeholders::{MissingValue, Placeholder};
use dailies_domain::environment::{ProcessName, ProcessSourceKind, ProcessSpec};
use dailies_domain::naming::{ProjectName, SessionRef, SessionSlug};
use dailies_domain::session::{OwnedResource, ResourceKind, SessionId, SetupState};
use dailies_domain::session_url::SessionHost;
use tokio::net::TcpStream;
use tracing::{info, warn};

use crate::api::{ApiError, Chain, ErrorKind};
use crate::app::Core;
use crate::config::{self, ConfigError};
use crate::env::{self, CopyError, CopyList, SkipReason, Skipped};
use crate::git::{self, GitError};
use crate::procs::{Process, ProcessGroup, allocate_port};
use crate::proxy::ca::{CaError, TlsFiles};
use crate::store::{NewSession, SessionRecord, SessionRow, StoreError};

/// The process the session URL routes to when the config's `[proxy] process` names none
/// (EN-5).
fn default_routed_process() -> ProcessName {
    "web".parse().expect("`web` is a valid process name")
}

/// How long the routed process gets to start accepting connections.
const START_TIMEOUT: Duration = Duration::from_secs(30);

/// Output lines shown when a process exits during setup.
const OUTPUT_SHOWN: usize = 10;

pub(crate) async fn run(
    core: &Core,
    name: &ProjectName,
    branch: &str,
) -> Result<SessionRecord, ApiError> {
    let _workflow = core.begin_workflow().await?;

    let project = {
        let lookup = name.clone();
        core.store
            .run(move |store| store.project_by_name(&lookup))
            .await?
            .ok_or_else(|| ApiError::not_found(format!("there is no project {name}")))?
    };
    let repo = &project.path;
    if !git::is_valid_branch_name(repo, branch)
        .await
        .map_err(|error| git_failed(&error))?
    {
        return Err(ApiError::invalid(format!(
            "`{branch}` is not a valid branch name"
        )));
    }
    if git::branch_exists(repo, branch)
        .await
        .map_err(|error| git_failed(&error))?
    {
        return Err(ApiError::conflict(format!(
            "the branch {branch} already exists in {name}; Dailies starts sessions on new \
             branches only, so it created and adopted nothing"
        )));
    }
    let base = git::current_branch(repo)
        .await
        .map_err(|error| git_failed(&error))?
        .ok_or_else(|| {
            ApiError::invalid(format!(
                "the main checkout of {name} is not on a branch, so there is no base branch"
            ))
        })?;

    let slug = free_slug(core, &project.name, project.id, branch).await?;
    let worktree = core.home.worktree(&project.name, &slug);
    let session = {
        let (project, slug, branch, base, worktree) = (
            project.clone(),
            slug.clone(),
            branch.to_owned(),
            base.clone(),
            worktree.clone(),
        );
        core.store
            .run(move |store| {
                store.insert_session(&NewSession {
                    project: &project,
                    slug: &slug,
                    branch: &branch,
                    base_branch: &base,
                    worktree: &worktree,
                })
            })
            .await?
    };

    let reference = SessionRef {
        project: name.clone(),
        slug,
    };
    match set_up(core, &session).await {
        Ok(processes) => {
            core.environments().insert(session.id, processes);
            set_setup(core, session.id, SetupState::Ready, None).await?;
            info!(session = %reference, "created a worktree session");
        }
        Err(failure) => {
            let message = Chain(&failure).to_string();
            warn!(session = %reference, error = %message, "setting up a worktree session failed");
            set_setup(core, session.id, SetupState::Failed, Some(message.clone())).await?;
            return Err(ApiError::new(
                ErrorKind::Failed,
                format!(
                    "setting up {reference} failed: {message}; cutting the session removes \
                     what was created"
                ),
            ));
        }
    }
    core.store
        .run(move |store| store.session_record(&reference))
        .await?
        .ok_or_else(|| {
            ApiError::new(
                ErrorKind::Failed,
                "the new session is missing from the store",
            )
        })
}

/// The steps after the session is in the store. Stops at the first failure, leaving what
/// it created recorded as owned and no process running.
async fn set_up(core: &Core, session: &SessionRow) -> Result<ProcessGroup, SetupError> {
    let repo = &session.project.path;
    git::create_branch(repo, &session.branch, &session.base_branch)
        .await
        .map_err(SetupError::Branch)?;
    record_owned(
        core,
        session.id,
        ResourceKind::Branch,
        session.branch.clone(),
    )
    .await?;

    if let Some(parent) = session.worktree.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|source| SetupError::Folder {
                path: parent.to_owned(),
                source,
            })?;
    }
    git::add_worktree(repo, &session.worktree, &session.branch)
        .await
        .map_err(SetupError::Worktree)?;
    record_owned(
        core,
        session.id,
        ResourceKind::Worktree,
        path_name(&session.worktree),
    )
    .await?;

    let config = config::load(&session.worktree, repo).await?;
    let copy = CopyList {
        files: config
            .copy
            .files
            .map(|files| files.value)
            .unwrap_or_default(),
        link: config.copy.link.map(|link| link.value).unwrap_or_default(),
    };
    let skipped = env::bring_in(repo, &session.worktree, copy).await?;
    warn_skipped(session, &skipped);

    if let Some(source) = config.processes.from {
        return Err(SetupError::UnsupportedProcessSource {
            kind: source.value,
            origin: source.origin,
        });
    }
    let specs: Vec<ProcessSpec> = config
        .processes
        .entries
        .into_iter()
        .map(|(name, command)| ProcessSpec {
            name,
            command: command.value,
        })
        .collect();
    let routed = config
        .proxy
        .process
        .map_or_else(default_routed_process, |process| process.value);
    let ports = allocate_ports(core, session, &specs).await?;
    let host = SessionHost::new(&session.project.name, &session.slug);
    let tls = if specs.iter().any(|spec| spec.name == routed) {
        Some(prepare_route(core, session.id, &host).await?)
    } else {
        None
    };
    let processes = start_processes(core, session, &host, &specs, &ports, tls.as_ref()).await?;
    // The routed process is among the processes exactly when the route was prepared.
    let live = match processes.get(routed.as_str()) {
        Some(process) => go_live(core, &host, process).await,
        None => Ok(()),
    };
    match live {
        Ok(()) => Ok(processes),
        Err(failure) => {
            processes.stop().await;
            Err(failure)
        }
    }
}

/// Logs each `[copy]` entry the copy step left out.
fn warn_skipped(session: &SessionRow, skipped: &[Skipped]) {
    let reference = SessionRef {
        project: session.project.name.clone(),
        slug: session.slug.clone(),
    };
    for Skipped { path, reason } in skipped {
        match reason {
            SkipReason::Missing => warn!(
                session = %reference,
                %path,
                "left out a [copy] path the main checkout doesn't have"
            ),
            SkipReason::Exists => warn!(
                session = %reference,
                %path,
                "left a [copy] path as the session's branch has it, instead of replacing it"
            ),
        }
    }
}

/// Gives each process a port and records it, before any process starts, so commands can
/// refer to each other's ports.
async fn allocate_ports(
    core: &Core,
    session: &SessionRow,
    specs: &[ProcessSpec],
) -> Result<BTreeMap<ProcessName, u16>, SetupError> {
    let names: Vec<ProcessName> = specs.iter().map(|spec| spec.name.clone()).collect();
    let (id, project, slug) = (
        session.id,
        session.project.name.clone(),
        session.slug.clone(),
    );
    core.store
        .run(move |store| {
            let mut allocated = store.allocated_ports()?;
            let mut ports = BTreeMap::new();
            for name in names {
                let Some(port) = allocate_port(&project, &slug, &name, &allocated) else {
                    return Ok(Err(SetupError::NoFreePort(name)));
                };
                store.record_port(id, &name, port)?;
                allocated.insert(port);
                ports.insert(name, port);
            }
            Ok(Ok(ports))
        })
        .await
        .map_err(SetupError::Record)?
}

/// Starts every process in the worktree. If one can't start, stops the ones that did.
/// `tls` is the session host's certificate, when the session has a route.
async fn start_processes(
    core: &Core,
    session: &SessionRow,
    host: &SessionHost,
    specs: &[ProcessSpec],
    ports: &BTreeMap<ProcessName, u16>,
    tls: Option<&TlsFiles>,
) -> Result<ProcessGroup, SetupError> {
    // The values known before the processes start. `{{branch}}` is left out on purpose:
    // a branch name may hold shell syntax, and commands run through a shell.
    let value = |placeholder: &Placeholder| match placeholder {
        Placeholder::Port(name) => ports.get(name).map(u16::to_string),
        Placeholder::Url => Some(host.url(core.proxy_port)),
        Placeholder::Domain => Some(host.to_string()),
        Placeholder::Session => Some(session.slug.to_string()),
        Placeholder::ProxyPort => Some(core.proxy_port.to_string()),
        Placeholder::TlsCert => tls.map(|files| path_name(&files.certificate)),
        Placeholder::TlsKey => tls.map(|files| path_name(&files.key)),
        Placeholder::Branch | Placeholder::Database | Placeholder::DatabaseUrl => None,
    };
    let mut commands = Vec::with_capacity(specs.len());
    for spec in specs {
        let command = spec
            .command
            .render(value)
            .map_err(|source| SetupError::Placeholder {
                process: spec.name.clone(),
                source,
            })?;
        commands.push((spec.name.clone(), command, ports[&spec.name]));
    }

    let mut processes = ProcessGroup::default();
    for (name, command, port) in commands {
        match Process::spawn(name.clone(), &command, &session.worktree, port) {
            Ok(process) => processes.push(process),
            Err(source) => {
                processes.stop().await;
                return Err(SetupError::Spawn {
                    process: name,
                    source,
                });
            }
        }
    }
    Ok(processes)
}

/// Records the session URL's route and issues its host's certificate, before the processes
/// start, so they can serve TLS with it themselves.
async fn prepare_route(
    core: &Core,
    session: SessionId,
    host: &SessionHost,
) -> Result<TlsFiles, SetupError> {
    // Recorded before anything is made for it, unlike the branch and worktree: cutting a
    // route that was never made removes nothing, while a certificate or live route without
    // a record could never be cut.
    record_owned(core, session, ResourceKind::Route, host.to_string()).await?;
    core.certificates
        .issue(host)
        .await
        .map_err(SetupError::Certificate)
}

/// Routes the session URL to the `routed` process and waits until it accepts connections.
async fn go_live(core: &Core, host: &SessionHost, routed: &Process) -> Result<(), SetupError> {
    core.routes.insert(host, routed.port());
    wait_until_serving(core, routed).await
}

/// Waits until `process` accepts connections on its port. Fails if it exits first, takes
/// longer than [`START_TIMEOUT`], or the host starts to stop.
async fn wait_until_serving(core: &Core, process: &Process) -> Result<(), SetupError> {
    let port = process.port();
    let serving = async {
        while TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .is_err()
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::select! {
        () = serving => Ok(()),
        status = process.exited() => Err(SetupError::Exited {
            process: process.name().clone(),
            status,
            output: process.output_tail(OUTPUT_SHOWN),
        }),
        () = tokio::time::sleep(START_TIMEOUT) => Err(SetupError::NotServing {
            process: process.name().clone(),
            port,
        }),
        () = core.stopped() => Err(SetupError::HostStopping),
    }
}

/// A slug for `branch` that no other session of the project uses and whose worktree folder
/// doesn't exist yet, so Dailies never takes over a folder it didn't create.
async fn free_slug(
    core: &Core,
    project: &ProjectName,
    project_id: dailies_domain::project::ProjectId,
    branch: &str,
) -> Result<SessionSlug, ApiError> {
    let mut taken: HashSet<String> = core
        .store
        .run(move |store| store.session_slugs(project_id))
        .await?
        .into_iter()
        .collect();
    let folder = core.home.root().join("worktrees").join(project.as_str());
    match tokio::fs::read_dir(&folder).await {
        Ok(mut entries) => {
            while let Some(entry) = entries
                .next_entry()
                .await
                .map_err(|error| ApiError::failed("could not list the worktrees", &error))?
            {
                taken.insert(entry.file_name().to_string_lossy().into_owned());
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(ApiError::failed("could not list the worktrees", &error)),
    }
    Ok(SessionSlug::for_branch(branch, |slug| taken.contains(slug)))
}

async fn record_owned(
    core: &Core,
    session: SessionId,
    kind: ResourceKind,
    name: String,
) -> Result<(), SetupError> {
    let resource = OwnedResource { kind, name };
    core.store
        .run(move |store| store.record_owned(session, &resource))
        .await
        .map_err(SetupError::Record)
}

async fn set_setup(
    core: &Core,
    session: SessionId,
    state: SetupState,
    error: Option<String>,
) -> Result<(), StoreError> {
    core.store
        .run(move |store| store.set_setup(session, state, error.as_deref()))
        .await
}

fn path_name(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn git_failed(error: &GitError) -> ApiError {
    ApiError::failed("git failed", error)
}

/// Why a setup step failed.
#[derive(Debug, thiserror::Error)]
enum SetupError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Copy(#[from] CopyError),
    #[error("the process source `{}` (from the {origin}) is not supported yet", kind.as_str())]
    UnsupportedProcessSource {
        kind: ProcessSourceKind,
        origin: Origin,
    },
    #[error("no session port is free for the process {0}")]
    NoFreePort(ProcessName),
    #[error("could not fill in the command of the process {process}")]
    Placeholder {
        process: ProcessName,
        #[source]
        source: MissingValue,
    },
    #[error("could not start the process {process}")]
    Spawn {
        process: ProcessName,
        #[source]
        source: io::Error,
    },
    #[error(
        "{process} exited before it accepted connections ({status}); its last output:\n{}",
        output.join("\n")
    )]
    Exited {
        process: ProcessName,
        status: String,
        output: Vec<String>,
    },
    #[error(
        "{process} did not accept connections on port {port} within {} seconds",
        START_TIMEOUT.as_secs()
    )]
    NotServing { process: ProcessName, port: u16 },
    #[error("the Dailies host started to stop")]
    HostStopping,
    #[error("could not create the branch")]
    Branch(#[source] GitError),
    #[error("could not create {}", path.display())]
    Folder {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not create the worktree")]
    Worktree(#[source] GitError),
    #[error("could not record what was created")]
    Record(#[source] StoreError),
    #[error("could not issue the session URL's certificate")]
    Certificate(#[source] CaError),
}
