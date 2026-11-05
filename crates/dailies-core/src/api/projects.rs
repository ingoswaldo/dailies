//! Projects (PR-1) and their config (PR-2, PR-5).

use std::path::Path;

use dailies_domain::config::{FILE, LOCAL_FILE};
use dailies_domain::naming::ProjectName;

use super::{ApiError, Core, parse};
use crate::view_models::{ConfigView, ProjectView};
use crate::workflows::{add_project, show_config};

impl Core {
    /// Adds the git repository at `path` as a project, named after its folder (PR-1).
    /// `path` must be the top of the repository's work tree.
    pub async fn add_project(&self, path: &Path) -> Result<ProjectView, ApiError> {
        let project = add_project::run(self, path).await?;
        Ok(ProjectView::from(&project))
    }

    /// The effective config of `project`'s main checkout (PR-5): its stack preset, then
    /// `.dailies.toml`, then `.dailies.local.toml`, with where each value came from. Notes
    /// when new worktree sessions won't read the same: the main checkout's `.dailies.toml`
    /// isn't committed.
    pub async fn config(&self, project: &str) -> Result<ConfigView, ApiError> {
        let name: ProjectName = parse(project)?;
        let shown = show_config::run(self, &name).await?;
        Ok(ConfigView {
            project: name.to_string(),
            text: shown.config.to_string(),
            note: shown.is_file_uncommitted.then(|| {
                format!(
                    "{FILE} isn't committed, so new worktree sessions won't read it; commit it, or \
                     move its settings to {LOCAL_FILE}"
                )
            }),
        })
    }
}
