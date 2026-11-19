//! Opening sessions and checkouts in the user's own tools: the browser (EN-7) and the editor
//! (RV-3), as the settings say.

use dailies_domain::checkout_path::CheckoutPath;
use dailies_domain::naming::SessionRef;

use super::{ApiError, Core, parse};
use crate::view_models::{EditorOpenedView, SessionView};
use crate::workflows::open_in_editor::{self, EditorTarget};
use crate::workflows::open_session;

impl Core {
    /// Opens the session URL of the session `reference` (`<project>/<slug>`) names in the
    /// user's browser (EN-7). The session must have a URL and be running.
    pub async fn open_session(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let record = open_session::run(self, &reference).await?;
        Ok(self.view(&record))
    }

    /// Opens a checkout in the user's editor (RV-3): the main checkout of the project
    /// `target` names (`<project>`), or the session's own checkout (`<project>/<slug>`),
    /// whatever its status. With `path`, a file or folder inside the checkout, relative to
    /// its top folder; it must exist, and not lead out of the checkout.
    pub async fn open_in_editor(
        &self,
        target: &str,
        path: Option<&str>,
    ) -> Result<EditorOpenedView, ApiError> {
        let target: EditorTarget = parse(target)?;
        let path: Option<CheckoutPath> = path.map(parse).transpose()?;
        open_in_editor::run(self, &target, path.as_ref()).await
    }
}
