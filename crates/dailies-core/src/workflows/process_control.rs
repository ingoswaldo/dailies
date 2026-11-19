//! Restart, start or stop an environment's processes (EN-9): one, or all of them, each on
//! its own port, without touching the rest of the session. A process stopped this way stays
//! down until it is started or restarted, or its environment starts again.

use dailies_domain::environment::ProcessName;
use dailies_domain::naming::SessionRef;
use tokio::task::JoinSet;
use tracing::{info, warn};

use crate::api::{ApiError, Chain, ErrorKind, no_process, not_running};
use crate::app::Core;
use crate::procs::{Control, RestartError};
use crate::store::SessionRecord;
use crate::workflows::stop_start;

/// What to do with the processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// Stop each and start it again at once, even one that was stopped by hand.
    Restart,
    /// Start each that is down; leave the running ones as they are.
    Start,
    /// Stop each and keep it down.
    Stop,
}

impl Action {
    fn verb(self) -> &'static str {
        match self {
            Self::Restart => "restarting",
            Self::Start => "starting",
            Self::Stop => "stopping",
        }
    }

    async fn apply(self, control: Control) -> Result<(), RestartError> {
        match self {
            Self::Restart => control.restart().await.map(drop),
            Self::Start => control.start().await.map(drop),
            Self::Stop => control.stop().await,
        }
    }
}

/// Does `action` to `process` of the session `reference` names, whose record is `record`,
/// or to every process of it when `process` is `None`, and waits until each is done. A
/// restart or start first rewrites the session URL's values in the env file and gives the
/// processes the `DAILIES_*` variables of the URL as it is now, as starting the environment
/// does (EN-6); if that fails, they start as before, with a warning.
pub(crate) async fn run(
    core: &Core,
    reference: &SessionRef,
    record: &SessionRecord,
    process: Option<&ProcessName>,
    action: Action,
) -> Result<(), ApiError> {
    if let Some(name) = process
        && !record.ports.contains_key(name)
    {
        return Err(no_process(reference, name));
    }
    if action != Action::Stop {
        match stop_start::refresh_url_values(core, reference, record).await {
            Ok(variables) => {
                if let Some(environment) = core.environments().get(&record.row.id) {
                    environment.set_variables(&variables);
                }
            }
            Err(error) => warn!(
                session = %reference,
                error = %Chain(&error),
                "could not bring the session URL's values up to date before starting processes"
            ),
        }
    }
    // Taken out of the lock first: it is never held across an `.await`.
    let controls = {
        let environments = core.environments();
        let environment = environments
            .get(&record.row.id)
            .ok_or_else(|| not_running(reference))?;
        environment.controls(process).ok_or_else(|| {
            let name = process.expect("only a named process can be missing");
            no_process(reference, name)
        })?
    };
    let mut acting = JoinSet::new();
    for control in controls {
        acting.spawn(action.apply(control));
    }
    let mut failures: Vec<RestartError> = Vec::new();
    for done in acting.join_all().await {
        if let Err(error) = done {
            failures.push(error);
        }
    }
    if !failures.is_empty() {
        let reasons: Vec<String> = failures
            .iter()
            .map(|error| Chain(error).to_string())
            .collect();
        return Err(ApiError::new(
            ErrorKind::Failed,
            format!(
                "{} {reference} failed: {}",
                action.verb(),
                reasons.join("; ")
            ),
        ));
    }
    if let Some(name) = process {
        info!(session = %reference, process = %name, ?action, "acted on a process");
    } else {
        info!(session = %reference, ?action, "acted on every process");
    }
    Ok(())
}
