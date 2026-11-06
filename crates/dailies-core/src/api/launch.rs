//! Opening sessions in the user's own tools (EN-7).

use dailies_domain::naming::SessionRef;

use super::{ApiError, Core, parse};
use crate::view_models::SessionView;
use crate::workflows::open_session;

impl Core {
    /// Opens the session URL of the session `reference` (`<project>/<slug>`) names in the
    /// user's browser (EN-7). The session must have a URL and be running.
    pub async fn open_session(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let record = open_session::run(self, &reference).await?;
        Ok(self.view(&record))
    }
}
