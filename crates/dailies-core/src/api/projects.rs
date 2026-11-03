//! Projects (PR-1).

use std::path::Path;

use super::{ApiError, Core};
use crate::view_models::ProjectView;
use crate::workflows::add_project;

impl Core {
    /// Adds the git repository at `path` as a project, named after its folder (PR-1).
    /// `path` must be the top of the repository's work tree.
    pub async fn add_project(&self, path: &Path) -> Result<ProjectView, ApiError> {
        let project = add_project::run(self, path).await?;
        Ok(ProjectView::from(&project))
    }
}
