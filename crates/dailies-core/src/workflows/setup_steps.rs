//! Setup steps (EN-9): each step of a worktree session's setup, recorded in the store as it
//! starts and ends, so the steps survive a host restart, and published on the event bus, so
//! the Environment tab fills in while the session is `creating`. No label or detail holds a
//! credential: commands are shown as the config writes them, never filled in. What each
//! step's label and detail say is worked out here too.

use std::path::Path;
use std::time::SystemTime;

use dailies_domain::checkout_path::CheckoutPath;
use dailies_domain::database::DatabaseMode;
use dailies_domain::environment::{ProcessName, ProcessSpec};
use dailies_domain::session_url::SessionHost;

use dailies_domain::events::{SetupStepChange, SetupStepEvent};
use dailies_domain::naming::SessionRef;
use dailies_domain::session::SessionId;
use tracing::warn;

use crate::app::Core;
use crate::env::{SkipReason, Skipped};

/// The steps of one session's setup, one running at a time.
#[derive(Debug)]
pub(crate) struct SetupSteps {
    session: SessionId,
    reference: SessionRef,
    next: u32,
    running: Option<Running>,
}

/// The step in progress.
#[derive(Debug)]
struct Running {
    position: u32,
    label: String,
    detail: String,
    started_at: SystemTime,
}

impl SetupSteps {
    pub(crate) fn new(session: SessionId, reference: SessionRef) -> Self {
        Self {
            session,
            reference,
            next: 0,
            running: None,
        }
    }

    /// Starts the next step, labelled `label`, doing what `detail` says. The step before
    /// it has to have ended.
    pub(crate) async fn start(&mut self, core: &Core, label: &str, detail: &str) {
        debug_assert!(self.running.is_none(), "a setup step is still running");
        let running = Running {
            position: self.next,
            label: label.to_owned(),
            detail: detail.to_owned(),
            started_at: SystemTime::now(),
        };
        self.next += 1;
        let (session, position, at) = (self.session, running.position, running.started_at);
        let (label, detail) = (label.to_owned(), detail.to_owned());
        let stored = core
            .store
            .run(move |store| store.start_setup_step(session, position, &label, &detail, at))
            .await;
        if let Err(error) = stored {
            warn!(session = %self.reference, %error, "could not record a setup step");
        }
        self.publish(
            core,
            &running,
            SetupStepChange::Started {
                detail: running.detail.clone(),
            },
        );
        self.running = Some(running);
    }

    /// Ends the running step as done, now labelled `label` and saying what it did in
    /// `detail`.
    pub(crate) async fn done(&mut self, core: &Core, label: &str, detail: &str) {
        let Some(mut running) = self.running.take() else {
            return;
        };
        running.label = label.to_owned();
        running.detail = detail.to_owned();
        let finished = SystemTime::now();
        self.store_end(core, &running, finished, None).await;
        let took = finished
            .duration_since(running.started_at)
            .unwrap_or_default();
        self.publish(
            core,
            &running,
            SetupStepChange::Finished {
                detail: running.detail.clone(),
                took,
            },
        );
    }

    /// Ends the running step as failed with `error`. When setup failed between steps, so
    /// none is running, records a failed step of its own, so the failure shows among them.
    pub(crate) async fn fail(&mut self, core: &Core, error: &str) {
        if self.running.is_none() {
            self.start(core, "Setup stopped", "").await;
        }
        let Some(running) = self.running.take() else {
            return;
        };
        self.store_end(core, &running, SystemTime::now(), Some(error))
            .await;
        self.publish(
            core,
            &running,
            SetupStepChange::Failed {
                error: error.to_owned(),
            },
        );
    }

    async fn store_end(&self, core: &Core, running: &Running, at: SystemTime, error: Option<&str>) {
        let (session, position) = (self.session, running.position);
        let (label, detail) = (running.label.clone(), running.detail.clone());
        let error = error.map(str::to_owned);
        let stored = core
            .store
            .run(move |store| {
                store.finish_setup_step(session, position, &label, &detail, at, error.as_deref())
            })
            .await;
        if let Err(error) = stored {
            warn!(session = %self.reference, %error, "could not record a setup step's end");
        }
    }

    fn publish(&self, core: &Core, running: &Running, change: SetupStepChange) {
        core.events.publish(SetupStepEvent {
            session: self.reference.clone(),
            position: running.position,
            label: running.label.clone(),
            change,
        });
    }
}

/// Between the parts of a setup step's detail.
pub(super) const STEP_SEPARATOR: &str = " · ";

/// `1 key`, `5 keys`.
pub(super) fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// `path`, with the user's home folder written `~`.
pub(super) fn shown_path(path: &Path) -> String {
    if let Some(home) = std::env::home_dir()
        && let Ok(inside) = path.strip_prefix(&home)
    {
        return format!("~/{}", inside.display());
    }
    path.display().to_string()
}

/// What the copy step did: what it copied, what it linked, and what it left out.
pub(super) fn describe_copy(
    files: &[CheckoutPath],
    links: &[CheckoutPath],
    skipped: &[Skipped],
) -> String {
    let left_out = |path: &CheckoutPath| skipped.iter().any(|skip| skip.path == *path);
    let joined = |paths: &[CheckoutPath]| {
        paths
            .iter()
            .filter(|path| !left_out(path))
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut parts = Vec::new();
    let copied = joined(files);
    if !copied.is_empty() {
        parts.push(format!("{copied} copied"));
    }
    let linked = joined(links);
    if !linked.is_empty() {
        parts.push(format!("{linked} linked"));
    }
    for Skipped { path, reason } in skipped {
        parts.push(match reason {
            SkipReason::Missing => format!("{path} left out: the main checkout has none"),
            SkipReason::Exists => format!("{path} kept as the branch has it"),
        });
    }
    parts.join(STEP_SEPARATOR)
}

/// What became of one dependency pair.
pub(super) enum Brought {
    /// Cloned from the main checkout, then `after_clone`, as written, when it has one.
    Cloned {
        dir: CheckoutPath,
        after_clone: Option<String>,
    },
    /// Made by its install command, as written.
    Installed { dir: CheckoutPath, command: String },
    /// Neither, for this reason.
    LeftOut { dir: CheckoutPath, reason: String },
}

/// The dependency step's label and detail.
pub(super) fn describe_dependencies(brought: &[Brought]) -> (String, String) {
    let dirs = |pick: fn(&Brought) -> Option<&CheckoutPath>| {
        brought
            .iter()
            .filter_map(pick)
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    let cloned = dirs(|pair| match pair {
        Brought::Cloned { dir, .. } => Some(dir),
        _ => None,
    });
    let installed = dirs(|pair| match pair {
        Brought::Installed { dir, .. } => Some(dir),
        _ => None,
    });
    let label = if installed.is_empty() && !cloned.is_empty() {
        format!("Reused {}", cloned.join(" and "))
    } else if cloned.is_empty() && !installed.is_empty() {
        format!("Installed {}", installed.join(" and "))
    } else {
        "Brought in dependencies".to_owned()
    };
    let detail = brought
        .iter()
        .map(|pair| match pair {
            Brought::Cloned {
                dir,
                after_clone: Some(after_clone),
            } => format!("{dir} copy-on-write clone, then {after_clone}"),
            Brought::Cloned {
                dir,
                after_clone: None,
            } => format!("{dir} copy-on-write clone"),
            Brought::Installed { dir, command } => format!("{dir} installed with {command}"),
            Brought::LeftOut { dir, reason } => format!("{dir} left out: {reason}"),
        })
        .collect::<Vec<_>>()
        .join(STEP_SEPARATOR);
    (label, detail)
}

/// The label of the database step while it runs.
pub(super) fn starting_database(mode: DatabaseMode) -> &'static str {
    match mode {
        DatabaseMode::Clone => "Cloning the database",
        DatabaseMode::Empty => "Creating an empty database",
        DatabaseMode::Shared => "Using the main checkout's database",
    }
}

/// The process step's label and detail once `specs` started.
pub(super) fn describe_started(
    specs: &[ProcessSpec],
    routed: &ProcessName,
    host: &SessionHost,
    proxy_port: u16,
) -> (String, String) {
    let started = counted(specs.len(), "process", "processes");
    if specs.is_empty() {
        return (
            "Started no processes".to_owned(),
            "the config names none".to_owned(),
        );
    }
    if specs.iter().any(|spec| spec.name == *routed) {
        let url = host.url(proxy_port);
        let shown = url.strip_prefix("https://").unwrap_or(&url).to_owned();
        return (format!("Started {started} and the session URL"), shown);
    }
    let names: Vec<String> = specs.iter().map(|spec| spec.name.to_string()).collect();
    (format!("Started {started}"), names.join(", "))
}
