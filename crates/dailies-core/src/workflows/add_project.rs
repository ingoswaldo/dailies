//! Add a project (PR-1): check that the folder is the top of a git work tree, then store it
//! under the name the user gave or one derived from the folder. When the repository has no
//! `.dailies.toml`, write the draft the user chose there (ADR-0004), all or nothing.

use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};

use dailies_domain::config::FILE;
use dailies_domain::events::{ProjectChange, ProjectEvent};
use dailies_domain::naming::ProjectName;
use dailies_domain::project::MainCheckoutUrl;
use tokio::io::AsyncWriteExt;
use tracing::info;

use crate::api::ApiError;
use crate::app::Core;
use crate::git::{self, GitError};
use crate::store::ProjectRow;

/// A project just added.
pub(crate) struct Added {
    pub(crate) project: ProjectRow,
    /// The `.dailies.toml` Dailies wrote, if it wrote one.
    pub(crate) written: Option<PathBuf>,
}

/// Adds the repository at `path`, named `name` if given, writing `draft` into it as its
/// `.dailies.toml` unless `draft` is empty or the repository has one.
pub(crate) async fn run(
    core: &Core,
    path: &Path,
    name: Option<&str>,
    draft: &str,
    main_checkout_url: Option<MainCheckoutUrl>,
) -> Result<Added, ApiError> {
    let _workflow = core.begin_workflow().await?;
    let path = check_folder(core, path).await?;
    let name = match name {
        Some(name) => check_name(core, name).await?,
        None => suggested_name(core, &path).await?,
    };
    let (project, written) = with_draft(&path, draft, {
        let path = path.clone();
        async move {
            Ok(core
                .store
                .run(move |store| store.insert_project(&name, &path, main_checkout_url.as_ref()))
                .await?)
        }
    })
    .await?;
    info!(project = %project.name, path = %project.path.display(), "added a project");
    core.events.publish(ProjectEvent {
        project: project.name.clone(),
        change: ProjectChange::Added,
    });
    Ok(Added { project, written })
}

/// `path` canonicalized, if it is the top of a git work tree that isn't a project yet.
/// Refuses it as invalid or a conflict otherwise.
pub(crate) async fn check_folder(core: &Core, path: &Path) -> Result<PathBuf, ApiError> {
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
    Ok(path)
}

/// `name`, typed by the user, if it is a valid project name no project has. A typed name
/// never gets a suffix.
pub(crate) async fn check_name(core: &Core, name: &str) -> Result<ProjectName, ApiError> {
    let name: ProjectName = name
        .parse()
        .map_err(|error: dailies_domain::naming::NameError| ApiError::invalid(error.to_string()))?;
    let holder = {
        let name = name.clone();
        core.store
            .run(move |store| store.project_by_name(&name))
            .await?
    };
    match holder {
        Some(holder) => Err(ApiError::conflict(format!(
            "the project at {} is already named {name}",
            holder.path.display()
        ))),
        None => Ok(name),
    }
}

/// The name a project at `path` gets when the user gives none: its folder's, with a suffix
/// if another project has it.
pub(crate) async fn suggested_name(core: &Core, path: &Path) -> Result<ProjectName, ApiError> {
    let folder = path
        .file_name()
        .map(|folder| folder.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(core
        .store
        .run(move |store| {
            let taken = store.project_names()?;
            Ok(ProjectName::for_folder(&folder, |name| {
                taken.iter().any(|t| t == name)
            }))
        })
        .await?)
}

/// Writes `draft` as `main_checkout`'s `.dailies.toml`, unless it is empty or the file
/// exists, then runs `then`. Removes the file it wrote if `then` fails.
async fn with_draft<T>(
    main_checkout: &Path,
    draft: &str,
    then: impl Future<Output = Result<T, ApiError>>,
) -> Result<(T, Option<PathBuf>), ApiError> {
    let written = if draft.is_empty() {
        None
    } else {
        create_file(&main_checkout.join(FILE), draft).await?
    };
    match then.await {
        Ok(value) => Ok((value, written)),
        Err(error) => {
            if let Some(file) = &written {
                // The error says what failed; a file left behind only adds noise.
                let _ = tokio::fs::remove_file(file).await;
            }
            Err(error)
        }
    }
}

/// Creates `path` holding `text`, or does nothing and returns `None` if it exists. Never
/// replaces a file, even one that appeared since it was last checked.
async fn create_file(path: &Path, text: &str) -> Result<Option<PathBuf>, ApiError> {
    let failed = |error: &io::Error| ApiError::failed(format!("could not write {FILE}"), error);
    let mut file = match tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .await
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(None),
        Err(error) => return Err(failed(&error)),
    };
    let wrote = async {
        file.write_all(text.as_bytes()).await?;
        file.flush().await
    }
    .await;
    if let Err(error) = wrote {
        let _ = tokio::fs::remove_file(path).await;
        return Err(failed(&error));
    }
    Ok(Some(path.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_draft_is_removed_when_what_follows_it_fails() {
        let dir = tempfile::TempDir::new().unwrap();

        let result = with_draft(dir.path(), "stack = \"laravel\"\n", async {
            Err::<(), _>(ApiError::invalid("the store failed"))
        })
        .await;

        assert!(result.is_err());
        assert!(!dir.path().join(FILE).exists());
    }

    #[tokio::test]
    async fn a_file_that_exists_is_neither_replaced_nor_removed() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join(FILE);
        std::fs::write(&file, "mine").unwrap();

        let result = with_draft(dir.path(), "stack = \"laravel\"\n", async {
            Err::<(), _>(ApiError::invalid("the store failed"))
        })
        .await;

        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
    }
}
