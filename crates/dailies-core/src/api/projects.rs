//! Projects (PR-1).

use std::path::Path;

use dailies_domain::naming::ProjectName;
use tracing::info;

use super::{ApiError, Core};
use crate::git::{self, GitError};
use crate::view_models::ProjectView;

impl Core {
    /// Adds the git repository at `path` as a project, named after its folder (PR-1).
    /// `path` must be the top of the repository's work tree.
    pub async fn add_project(&self, path: &Path) -> Result<ProjectView, ApiError> {
        let _workflow = self.begin_workflow().await?;
        let shown = path.display();
        let path = tokio::fs::canonicalize(path)
            .await
            .map_err(|error| ApiError::invalid(format!("can't add {shown}: {error}")))?;
        let toplevel = match git::toplevel(&path).await {
            Ok(toplevel) => tokio::fs::canonicalize(&toplevel).await.unwrap_or(toplevel),
            Err(GitError::Failed { .. }) => {
                return Err(ApiError::invalid(format!(
                    "{shown} is not a git repository"
                )));
            }
            Err(error) => return Err(ApiError::failed("could not check the folder", &error)),
        };
        if toplevel != path {
            return Err(ApiError::invalid(format!(
                "{shown} is inside the git repository {}; add that folder instead",
                toplevel.display()
            )));
        }

        let existing = {
            let path = path.clone();
            self.store
                .run(move |store| store.project_by_path(&path))
                .await?
        };
        if let Some(existing) = existing {
            return Err(ApiError::conflict(format!(
                "{shown} is already the project {}",
                existing.name
            )));
        }

        let folder = path
            .file_name()
            .map(|folder| folder.to_string_lossy().into_owned())
            .unwrap_or_default();
        let project = self
            .store
            .run(move |store| {
                let taken = store.project_names()?;
                let name = ProjectName::for_folder(&folder, |name| taken.iter().any(|t| t == name));
                store.insert_project(&name, &path)
            })
            .await?;
        info!(project = %project.name, path = %project.path.display(), "added a project");
        Ok(ProjectView::from(&project))
    }
}
