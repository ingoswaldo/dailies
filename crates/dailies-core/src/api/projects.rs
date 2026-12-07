//! Projects (PR-1) and their config (PR-2, PR-5).

use std::path::Path;

use dailies_domain::config::draft::draft;
use dailies_domain::config::presets::Stack;
use dailies_domain::config::{FILE, LOCAL_FILE};
use dailies_domain::events::{ProjectChange, ProjectEvent};
use dailies_domain::naming::ProjectName;
use dailies_domain::project::MainCheckoutUrl;
use dailies_domain::session::SessionMode;
use serde::{Deserialize, Serialize};
use tracing::info;

use super::{ApiError, Core, parse};
use crate::view_models::{AddedProjectView, ConfigView, ProjectPreviewView, ProjectView};
use crate::workflows::{add_project, preview_project, show_config};

/// What the user chose when adding a project. Each is optional: with none, the project is
/// named after its folder and Dailies writes nothing into it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectChoices {
    /// The project's name, a slug. A taken name is refused, never suffixed.
    pub name: Option<String>,
    /// The stack preset for the draft `.dailies.toml`: `laravel`, or none.
    pub stack: Option<String>,
    /// The default session mode for the draft: `worktree` (the default) or `single`.
    pub default_mode: Option<String>,
    /// Where the user's own setup serves the main checkout: an absolute `http` or `https`
    /// URL. Not part of the preview.
    pub url: Option<String>,
}

impl ProjectChoices {
    /// The stack preset and default session mode, parsed.
    fn draft_choices(&self) -> Result<(Option<Stack>, SessionMode), ApiError> {
        let stack = self.stack.as_deref().map(parse).transpose()?;
        let mode = self.default_mode.as_deref().map(parse).transpose()?;
        Ok((stack, mode.unwrap_or(SessionMode::Worktree)))
    }
}

impl Core {
    /// Adds the git repository at `path` as a project (PR-1): named `choices.name`, or
    /// after its folder, with the main checkout URL if given. `path` must be the top of the
    /// repository's work tree. When the repository has no `.dailies.toml` and the chosen
    /// stack preset and default mode differ from the defaults, writes their draft there
    /// (ADR-0004). All or nothing: a refusal stores nothing and writes nothing.
    pub async fn add_project(
        &self,
        path: &Path,
        choices: ProjectChoices,
    ) -> Result<AddedProjectView, ApiError> {
        let url: Option<MainCheckoutUrl> = choices.url.as_deref().map(parse).transpose()?;
        let (stack, mode) = choices.draft_choices()?;
        let added = add_project::run(
            self,
            path,
            choices.name.as_deref(),
            &draft(stack, mode),
            url,
        )
        .await?;
        let is_uncommitted = show_config::is_file_uncommitted(self, &added.project.path).await?;
        Ok(AddedProjectView {
            project: ProjectView::from(&added.project),
            written_file: added.written,
            note: is_uncommitted.then(uncommitted_note),
        })
    }

    /// A project preview of the folder at `path` with `choices`: what adding it would name
    /// it, the `.dailies.toml` it would write or find, and the effective config. Stores and
    /// writes nothing.
    pub async fn preview_project(
        &self,
        path: &Path,
        choices: &ProjectChoices,
    ) -> Result<ProjectPreviewView, ApiError> {
        let (stack, mode) = choices.draft_choices()?;
        preview_project::run(self, path, choices.name.as_deref(), stack, mode).await
    }

    /// Sets where the user's own setup serves `project`'s main checkout to `url`, an
    /// absolute `http` or `https` URL, or clears it when `url` is `None`. Dailies only shows
    /// it.
    pub async fn set_main_checkout_url(
        &self,
        project: &str,
        url: Option<&str>,
    ) -> Result<ProjectView, ApiError> {
        let name: ProjectName = parse(project)?;
        let url: Option<MainCheckoutUrl> = url.map(parse).transpose()?;
        let project = {
            let (lookup, url) = (name.clone(), url.clone());
            self.store
                .run(move |store| {
                    let Some(mut project) = store.project_by_name(&lookup)? else {
                        return Ok(None);
                    };
                    store.set_main_checkout_url(project.id, url.as_ref())?;
                    project.main_checkout_url = url;
                    Ok(Some(project))
                })
                .await?
                .ok_or_else(|| ApiError::not_found(format!("there is no project {name}")))?
        };
        self.events.publish(ProjectEvent {
            project: name,
            change: ProjectChange::MainCheckoutUrlChanged(url),
        });
        Ok(ProjectView::from(&project))
    }

    /// Removes `project` from Dailies (PR-6): forgets everything stored about it, and
    /// leaves its main checkout untouched. Refused while it has any session, naming them,
    /// so the user keeps, cuts or ends them first.
    pub async fn remove_project(&self, project: &str) -> Result<ProjectView, ApiError> {
        let name: ProjectName = parse(project)?;
        let _workflow = self.begin_workflow().await?;
        let lookup = name.clone();
        let removed = self
            .store
            .run(move |store| {
                let Some(project) = store.project_by_name(&lookup)? else {
                    return Ok(Err(ApiError::not_found(format!(
                        "there is no project {lookup}"
                    ))));
                };
                let sessions = store.session_names_of(project.id)?;
                if !sessions.is_empty() {
                    return Ok(Err(ApiError::conflict(format!(
                        "{lookup} still has {}: {}; keep, cut or end {} first",
                        if sessions.len() == 1 {
                            "a session".to_owned()
                        } else {
                            format!("{} sessions", sessions.len())
                        },
                        sessions.join(", "),
                        if sessions.len() == 1 { "it" } else { "them" },
                    ))));
                }
                store.delete_project(project.id)?;
                Ok(Ok(project))
            })
            .await??;
        // The folder its worktrees went in, if cutting and keeping left it empty.
        let worktrees = self.home.project_worktrees(&name);
        let _ = tokio::fs::remove_dir(&worktrees).await;
        info!(project = %name, "removed a project");
        self.events.publish(ProjectEvent {
            project: name,
            change: ProjectChange::Removed,
        });
        Ok(ProjectView::from(&removed))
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
            note: shown.is_file_uncommitted.then(uncommitted_note),
        })
    }
}

/// Why new worktree sessions won't read the main checkout's `.dailies.toml`, and the fix.
fn uncommitted_note() -> String {
    format!(
        "{FILE} isn't committed, so new worktree sessions won't read it; commit it, or move \
         its settings to {LOCAL_FILE}"
    )
}
