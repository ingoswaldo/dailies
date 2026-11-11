//! Add a project (PR-1): check that the folder is the top of a git work tree, then store it
//! under a name derived from the folder.

use std::path::Path;

use dailies_domain::events::{ProjectChange, ProjectEvent};
use dailies_domain::naming::ProjectName;
use dailies_domain::project::MainCheckoutUrl;
use tracing::info;

use crate::api::ApiError;
use crate::app::Core;
use crate::git::{self, GitError};
use crate::store::ProjectRow;

pub(crate) async fn run(
    core: &Core,
    path: &Path,
    main_checkout_url: Option<MainCheckoutUrl>,
) -> Result<ProjectRow, ApiError> {
    let _workflow = core.begin_workflow().await?;
    let shown = path.display();
    let path = tokio::fs::canonicalize(path)
        .await
        .map_err(|error| ApiError::invalid(format!("can't add {shown}: {error}")))?;
    let toplevel = match git::toplevel(&core.host_env, &path).await {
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
        core.store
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
    let project = core
        .store
        .run(move |store| {
            let taken = store.project_names()?;
            let name = ProjectName::for_folder(&folder, |name| taken.iter().any(|t| t == name));
            store.insert_project(&name, &path, main_checkout_url.as_ref())
        })
        .await?;
    info!(project = %project.name, path = %project.path.display(), "added a project");
    core.events.publish(ProjectEvent {
        project: project.name.clone(),
        change: ProjectChange::Added,
    });
    Ok(project)
}
