//! Opening sessions in the user's own tools (EN-7).

use dailies_domain::naming::SessionRef;

use super::{ApiError, Core, parse};
use crate::browser;
use crate::view_models::{SessionStatus, SessionView};

impl Core {
    /// Opens the session URL of the session `reference` (`<project>/<slug>`) names in the
    /// user's browser (EN-7). The session must have a URL and be running.
    pub async fn open_session(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let session = self.session(&reference.to_string()).await?;
        let Some(url) = &session.url else {
            return Err(ApiError::invalid(format!(
                "{reference} has no session URL: none of its processes receives it"
            )));
        };
        if session.status != SessionStatus::Running {
            return Err(ApiError::invalid(format!(
                "{reference} isn't running ({}), so nothing serves {url}",
                session.status.as_str()
            )));
        }
        browser::open(url)
            .await
            .map_err(|error| ApiError::failed(format!("could not open {url}"), &error))?;
        Ok(session)
    }
}
