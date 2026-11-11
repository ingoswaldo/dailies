//! Projects (PR-1) and their config (PR-2, PR-5).

use std::path::Path;

use dailies_domain::config::{FILE, LOCAL_FILE};
use dailies_domain::events::{ProjectChange, ProjectEvent};
use dailies_domain::naming::ProjectName;
use dailies_domain::project::MainCheckoutUrl;

use super::{ApiError, Core, parse};
use crate::view_models::{ConfigView, ProjectView};
use crate::workflows::{add_project, show_config};

impl Core {
    /// Adds the git repository at `path` as a project, named after its folder (PR-1), with
    /// `main_checkout_url`, where the user's own setup serves it, if given. `path` must be
    /// the top of the repository's work tree; the URL, an absolute `http` or `https` one.
    pub async fn add_project(
        &self,
        path: &Path,
        main_checkout_url: Option<&str>,
    ) -> Result<ProjectView, ApiError> {
        let url: Option<MainCheckoutUrl> = main_checkout_url.map(parse).transpose()?;
        let project = add_project::run(self, path, url).await?;
        Ok(ProjectView::from(&project))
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
