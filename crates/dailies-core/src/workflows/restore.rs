//! Restore (SE-7, ADR-0001): when the host starts, start again every set-up session the
//! user hadn't stopped, as it was when the host stopped.

use dailies_domain::session::SetupState;
use tracing::{info, warn};

use crate::api::ApiError;
use crate::app::Core;
use crate::workflows::stop_start;

/// Starts every set-up session that wasn't stopped, one after another, until the host starts
/// to stop. A session that can't start is logged and left stopped; the next one still
/// starts.
pub(crate) async fn run(core: &Core) {
    let records = match core.store.run(|store| store.session_records()).await {
        Ok(records) => records,
        Err(error) => {
            let error = ApiError::from(error);
            warn!(error = %error, "could not read the sessions to restore");
            return;
        }
    };
    let mut restored = 0_usize;
    for record in records {
        let session = &record.row;
        if session.setup != SetupState::Ready || session.stopped {
            continue;
        }
        if core.is_stopping() {
            info!(
                sessions = restored,
                "stopped restoring as the host is stopping"
            );
            return;
        }
        let reference = session.reference();
        match stop_start::restore(core, &reference).await {
            Ok(true) => restored += 1,
            Ok(false) => {}
            Err(error) => {
                warn!(session = %reference, error = %error, "could not restore a session");
            }
        }
    }
    info!(
        sessions = restored,
        "restored the sessions that were running"
    );
}
