//! Opening sessions and checkouts in the user's own tools: the browser (EN-7) and the editor
//! (RV-3), as the settings say.

use dailies_domain::checkout_path::CheckoutPath;
use dailies_domain::naming::{ProjectName, SessionRef};

use super::{ApiError, Core, parse};
use crate::view_models::{BrowserOpenedView, EditorOpenedView};
use crate::workflows::open_in_browser;
use crate::workflows::open_in_editor::{self, EditorTarget};

impl Core {
    /// Opens the session `reference` (`<project>/<slug>`) names in the user's browser
    /// (EN-7): a worktree session's session URL, which needs it running; a single
    /// session's project's main checkout URL, which needs the project to have one.
    pub async fn open_session(&self, reference: &str) -> Result<BrowserOpenedView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        open_in_browser::session(self, &reference).await
    }

    /// Opens the main checkout URL of `project` in the user's browser (EN-7). Refused when
    /// the project has none. Dailies doesn't check that anything serves it: the user's own
    /// setup does (ADR-0004).
    pub async fn open_main_checkout(&self, project: &str) -> Result<BrowserOpenedView, ApiError> {
        let name: ProjectName = parse(project)?;
        open_in_browser::main_checkout(self, &name).await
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
