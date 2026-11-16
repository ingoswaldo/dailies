//! Cut a worktree session (SE-8, NF-6): run its `before_delete` hooks (EN-8), stop its
//! agent and its processes, then remove what it owns, newest first, and nothing else. Each
//! ownership record is dropped only once its resource is gone, so a cut that stops halfway
//! can simply be run again.

use std::path::Path;

use dailies_domain::database::{Connection, DbRef, DbRefError, Server};
use dailies_domain::environment::LifecycleHook;
use dailies_domain::naming::SessionRef;
use dailies_domain::policies::destructive::{
    self, Commit, DropRefused, Listing, Loss, SessionWork, may_drop_database,
};
use dailies_domain::session::{OwnedResource, ResourceKind, SessionId};
use dailies_domain::session_url::SessionHost;
use tracing::{debug, info, warn};

use crate::api::{ApiError, BeforeDelete, Chain, ErrorKind, WorktreeCall};
use crate::app::Core;
use crate::config::{self, ConfigError};
use crate::db::{self, MysqlAdmin, MysqlError, SqliteError};
use crate::env;
use crate::git::{self, GitError};
use crate::host::env::HostEnv;
use crate::proxy::ca::CaError;
use crate::store::{SessionRecord, SessionRow, StoreError};
use crate::workflows::changes;
use crate::workflows::database::{self, ReadConnectionError};
use crate::workflows::hooks::{self, HookError};
use crate::workflows::session_branch;
use crate::workflows::values::SessionValues;

/// The exact list of what cutting the session `reference` names loses (NF-6): what it owns,
/// with the commits on its branch that its base branch doesn't have and the changes in its
/// worktree that aren't committed. Only an owned branch or worktree is looked into. What git
/// can't read is listed as unknown, with why, so a broken session can still be cut.
pub(crate) async fn losses(core: &Core, reference: &SessionRef) -> Result<Vec<Loss>, ApiError> {
    let record = core.record_for(reference, WorktreeCall::Cut).await?;
    let session = &record.row;
    let owned = |kind, name: &str| {
        record
            .owned
            .iter()
            .any(|resource| resource.kind == kind && resource.name == name)
    };
    let unmerged = if owned(ResourceKind::Branch, &session.branch) {
        listing(unmerged(&core.host_env, session).await)
    } else {
        Listing::default()
    };
    let uncommitted = if owned(ResourceKind::Worktree, &session.worktree.to_string_lossy()) {
        listing(uncommitted(&core.host_env, &session.worktree).await)
    } else {
        Listing::default()
    };
    let work = SessionWork {
        base_branch: &session.base_branch,
        unmerged: &unmerged,
        uncommitted: &uncommitted,
    };
    Ok(destructive::losses(&record.owned, &work, core.proxy_port))
}

/// The branch of the session `reference` names when it exists but Dailies doesn't own it,
/// as it was a local branch before the session: a cut leaves it.
pub(crate) async fn kept_branch(
    core: &Core,
    reference: &SessionRef,
) -> Result<Option<String>, ApiError> {
    let record = core.record_for(reference, WorktreeCall::Cut).await?;
    let session = &record.row;
    let is_owned = record
        .owned
        .iter()
        .any(|resource| resource.kind == ResourceKind::Branch && resource.name == session.branch);
    if is_owned {
        return Ok(None);
    }
    let exists = git::branch_exists(&core.host_env, &session.project.path, &session.branch)
        .await
        .map_err(|error| session_branch::git_failed(&error))?;
    Ok(exists.then(|| session.branch.clone()))
}

/// What git listed, or why it couldn't.
fn listing<T>(listed: Result<Vec<T>, WorkError>) -> Listing<T> {
    match listed {
        Ok(items) => Listing::Listed(items),
        Err(error) => Listing::Unknown(Chain(&error).to_string()),
    }
}

/// The commits on the session's branch that its base branch doesn't have; none once the
/// branch is gone.
async fn unmerged(host_env: &HostEnv, session: &SessionRow) -> Result<Vec<Commit>, WorkError> {
    let repo = &session.project.path;
    if !git::branch_exists(host_env, repo, &session.branch).await? {
        return Ok(Vec::new());
    }
    Ok(git::unmerged_commits(host_env, repo, &session.branch, &session.base_branch).await?)
}

/// The files in `worktree` whose changes aren't committed; none once the worktree is gone.
async fn uncommitted(host_env: &HostEnv, worktree: &Path) -> Result<Vec<String>, WorkError> {
    if !tokio::fs::try_exists(worktree).await? {
        return Ok(Vec::new());
    }
    // Without it, git would look in the folders above, and could list another repository.
    if !tokio::fs::try_exists(worktree.join(".git")).await? {
        return Err(WorkError::NoGitLink);
    }
    Ok(git::uncommitted_files(host_env, worktree).await?)
}

/// Why git couldn't list part of a session's work.
#[derive(Debug, thiserror::Error)]
enum WorkError {
    #[error("could not look in the worktree")]
    Io(#[from] std::io::Error),
    #[error("the worktree's .git file is missing, so git can't say what isn't committed")]
    NoGitLink,
    #[error(transparent)]
    Git(#[from] GitError),
}

/// What a cut did.
#[derive(Debug)]
pub(crate) struct Outcome {
    /// What it removed, in the order it did.
    pub(crate) removed: Vec<OwnedResource>,
    /// What it couldn't remove, with why; still recorded, so cutting again retries it.
    pub(crate) left: Vec<Leftover>,
}

/// An owned resource a cut couldn't remove.
#[derive(Debug)]
pub(crate) struct Leftover {
    pub(crate) resource: OwnedResource,
    pub(crate) problem: String,
}

/// Cuts the session `reference` names. A failing `before_delete` hook stops it before it
/// stops or removes anything. After that, a resource that can't be removed is reported and
/// the cut goes on with the next; the session then stays, stopped, owning only what is
/// left, and leaves the store once a cut removes everything.
pub(crate) async fn run(
    core: &Core,
    reference: &SessionRef,
    before_delete: BeforeDelete,
) -> Result<Outcome, ApiError> {
    let _workflow = core.begin_workflow().await?;
    let record = core.record_for(reference, WorktreeCall::Cut).await?;
    let session = &record.row;

    if before_delete == BeforeDelete::Run {
        run_before_delete(core, reference, &record)
            .await
            .map_err(|error| {
                // Going on without the hooks is no answer when the host is stopping.
                let kind = match error {
                    BeforeDeleteError::Hook(HookError::HostStopping) => ErrorKind::Failed,
                    _ => ErrorKind::HookFailed,
                };
                ApiError::new(
                    kind,
                    format!(
                        "cutting {reference} stopped before it removed anything: {}",
                        Chain(&error)
                    ),
                )
            })?;
    }

    core.stop_agent_of(session.id).await;
    changes::stop_watching(core, session.id);
    let processes = core.environments().remove(&session.id);
    if let Some(processes) = processes {
        processes.stop().await;
    }

    let mut outcome = Outcome {
        removed: Vec::with_capacity(record.owned.len()),
        left: Vec::new(),
    };
    for resource in destructive::removal_order(&record.owned) {
        match remove(core, session, resource).await {
            Ok(()) => {
                forget(core, session.id, resource.clone()).await?;
                outcome.removed.push(resource.clone());
            }
            Err(error) => {
                let problem = Chain(&error).to_string();
                warn!(
                    session = %reference,
                    kind = %resource.kind,
                    name = %resource.name,
                    error = %problem,
                    "could not remove an owned resource; the cut goes on with the next"
                );
                outcome.left.push(Leftover {
                    resource: resource.clone(),
                    problem,
                });
            }
        }
    }

    let id = session.id;
    if outcome.left.is_empty() {
        core.store
            .run(move |store| store.delete_session(id))
            .await?;
        core.publish_cut(id, reference);
        info!(session = %reference, "cut a worktree session");
    } else {
        let problem = format!(
            "cutting it left {} of what Dailies created; cut it again to retry",
            outcome.left.len()
        );
        core.store
            .run(move |store| {
                store.set_stopped(id, true)?;
                store.set_broken(id, Some(&problem))
            })
            .await?;
        core.refresh_status(reference).await;
    }
    Ok(outcome)
}

/// Runs the session's `before_delete` hooks while everything it owns is still there and its
/// processes still run, with the config its worktree has. A session whose setup failed
/// before its worktree existed has nowhere to run them, so it runs none.
async fn run_before_delete(
    core: &Core,
    reference: &SessionRef,
    record: &SessionRecord,
) -> Result<(), BeforeDeleteError> {
    let session = &record.row;
    let owns = |kind| record.owned.iter().any(|resource| resource.kind == kind);
    if !owns(ResourceKind::Worktree) || !tokio::fs::try_exists(&session.worktree).await? {
        debug!(session = %reference, "no worktree to run before_delete hooks in");
        return Ok(());
    }
    let config = config::load(&session.worktree, &session.project.path).await?;
    let host = SessionHost::new(&session.project.name, &session.slug);
    let tls = owns(ResourceKind::Route).then(|| core.certificates.files(&host.to_string()));
    let values = SessionValues {
        home: &core.home,
        session,
        host: &host,
        proxy_port: core.proxy_port,
        ports: &record.ports,
        tls: tls.as_ref(),
        database: session.database.as_deref(),
    };
    hooks::run(
        core,
        reference,
        LifecycleHook::BeforeDelete,
        &config.hooks,
        &values,
    )
    .await?;
    Ok(())
}

/// Why the `before_delete` hooks didn't all run.
#[derive(Debug, thiserror::Error)]
enum BeforeDeleteError {
    #[error("could not look for the worktree")]
    Worktree(#[from] std::io::Error),
    #[error("could not read the config, so the before_delete hooks could not run")]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Hook(#[from] HookError),
}

/// Removes one owned resource. A worktree or branch is removed only through the main
/// checkout's git; a route through the proxy, which also deletes its host's certificate
/// files in `$DAILIES_HOME/certs`; a SQLite session database by deleting its file; a MySQL
/// one by dropping it.
async fn remove(
    core: &Core,
    session: &SessionRow,
    resource: &OwnedResource,
) -> Result<(), RemoveError> {
    let repo = &session.project.path;
    match resource.kind {
        ResourceKind::Route => {
            core.routes.remove(&resource.name);
            Ok(core.certificates.remove(&resource.name).await?)
        }
        ResourceKind::Worktree => {
            Ok(git::remove_worktree(&core.host_env, repo, Path::new(&resource.name)).await?)
        }
        ResourceKind::Branch => Ok(git::delete_branch(&core.host_env, repo, &resource.name).await?),
        ResourceKind::Database => match resource.name.parse::<DbRef>()? {
            DbRef::SqliteFile(file) => Ok(db::remove_sqlite(&session.worktree, &file).await?),
            DbRef::Mysql { server, name } => drop_mysql(session, &server, &name).await,
        },
    }
}

/// Drops the MySQL session database `name` on `server`, as its ownership record names it,
/// with the admin login of the main checkout's config and env file. That env file also
/// names the main checkout's database, which is never dropped, whatever the record says
/// (NF-6).
async fn drop_mysql(session: &SessionRow, server: &Server, name: &str) -> Result<(), RemoveError> {
    let main_checkout = &session.project.path;
    let config = config::load(main_checkout, main_checkout).await?;
    let env_file = config
        .env
        .file
        .map_or_else(env::default_env_file, |file| file.value);
    let (connection, env) =
        database::read_connection(&config.database, main_checkout, &env_file, main_checkout)
            .await?;
    let Connection::Mysql(main) = connection else {
        return Err(RemoveError::MainNotMysql);
    };
    may_drop_database(name, &main.database)?;
    let admin = database::admin(&config.database.admin, &env, &main.app);
    let mut connection = MysqlAdmin::connect(&session.project.name, server, &admin).await?;
    let dropped = connection.drop_database(name).await;
    connection.close().await;
    Ok(dropped?)
}

/// Why an owned resource couldn't be removed.
#[derive(Debug, thiserror::Error)]
enum RemoveError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Certificate(#[from] CaError),
    #[error(transparent)]
    Database(#[from] SqliteError),
    #[error(transparent)]
    Record(#[from] DbRefError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("could not read the main checkout's database connection")]
    MainConnection(#[from] ReadConnectionError),
    #[error(
        "the main checkout's env file doesn't name a MySQL database any more, so Dailies \
         can't check that it isn't the one to drop"
    )]
    MainNotMysql,
    #[error(transparent)]
    Refused(#[from] DropRefused),
    #[error(transparent)]
    Mysql(#[from] MysqlError),
}

async fn forget(
    core: &Core,
    session: SessionId,
    resource: OwnedResource,
) -> Result<(), StoreError> {
    core.store
        .run(move |store| store.forget_owned(session, &resource))
        .await
}
