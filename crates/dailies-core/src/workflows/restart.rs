//! Restart an environment's processes (EN-9): one, or all of them, each on its own port,
//! without touching the rest of the session.

use dailies_domain::environment::ProcessName;
use dailies_domain::naming::SessionRef;
use tokio::task::JoinSet;
use tracing::info;

use crate::api::{ApiError, Chain, ErrorKind, no_process, not_running};
use crate::app::Core;
use crate::procs::RestartError;
use crate::store::SessionRecord;

/// Restarts `process` of the session `reference` names, whose record is `record`, or every
/// process of it when `process` is `None`, and waits until each has started again.
pub(crate) async fn run(
    core: &Core,
    reference: &SessionRef,
    record: &SessionRecord,
    process: Option<&ProcessName>,
) -> Result<(), ApiError> {
    // Taken out of the lock first: it is never held across an `.await`.
    let restarters = {
        let environments = core.environments();
        let environment = environments
            .get(&record.row.id)
            .ok_or_else(|| not_running(reference))?;
        environment.restarters(process).ok_or_else(|| {
            let name = process.expect("only a named process can be missing");
            no_process(reference, name)
        })?
    };
    let mut restarting = JoinSet::new();
    for restarter in restarters {
        restarting.spawn(restarter.restart());
    }
    let mut failures: Vec<RestartError> = Vec::new();
    for restarted in restarting.join_all().await {
        if let Err(error) = restarted {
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
            format!("restarting {reference} failed: {}", reasons.join("; ")),
        ));
    }
    if let Some(name) = process {
        info!(session = %reference, process = %name, "restarted a process");
    } else {
        info!(session = %reference, "restarted every process");
    }
    Ok(())
}
