//! The host itself (ADR-0001): what quitting it stops.

use dailies_domain::session::SetupState;

use super::{ApiError, Core};
use crate::view_models::{QuitView, SessionView};

impl Core {
    /// What quitting the host stops, for the user to confirm: each session whose
    /// environment has processes up, crashing ones included, with its processes, which the
    /// next host starts again (SE-7); and each session whose setup is running, which quitting
    /// interrupts, so it fails. Empty when nothing runs.
    pub async fn quit_stops(&self) -> Result<QuitView, ApiError> {
        let records = self.store.run(|store| store.session_records()).await?;
        let environments = self.environments();
        let sessions = records
            .iter()
            .filter_map(|record| {
                let environment = environments
                    .get(&record.row.id)
                    .filter(|group| !group.is_empty());
                let is_creating = record.row.setup == SetupState::Creating;
                (environment.is_some() || is_creating)
                    .then(|| SessionView::new(record, environment, self.proxy_port))
            })
            .collect();
        Ok(QuitView { sessions })
    }
}
