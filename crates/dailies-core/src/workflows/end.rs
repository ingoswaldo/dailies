//! End a single session (SE-8): stop its agent and its session shell, and the session leaves
//! Dailies, as after Keep or Cut; there is no archive in v1. The main checkout is never
//! touched: its files, branch, index, stash and uncommitted changes stay as the agent left
//! them.

use dailies_domain::naming::SessionRef;
use tracing::info;

use crate::api::ApiError;
use crate::app::Core;
use crate::store::{SessionEntry, SingleRow};
use crate::workflows::changes;

/// Ends the single session `reference` names, and returns it as it was.
pub(crate) async fn run(core: &Core, reference: &SessionRef) -> Result<SingleRow, ApiError> {
    let _workflow = core.begin_workflow().await?;
    let row = match core.entry(reference).await? {
        SessionEntry::Single(row) => row,
        SessionEntry::Worktree(_) => {
            return Err(ApiError::invalid(format!(
                "{reference} is a worktree session, and only a single session ends: stop it \
                 to keep everything, or cut it to remove what Dailies created for it"
            )));
        }
    };
    tokio::join!(core.stop_agent_of(row.id), core.remove_shell_of(row.id));
    changes::stop_watching(core, row.id);
    let id = row.id;
    core.store
        .run(move |store| store.delete_session(id))
        .await?;
    core.publish_ended(id, reference);
    info!(session = %reference, "ended a single session");
    Ok(row)
}
