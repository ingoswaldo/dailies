//! Show a project's effective config (PR-5): find the project, then read the config files
//! of its main checkout over their stack preset. Only reads, so it runs beside other
//! workflows.

use std::path::Path;

use dailies_domain::config::FILE;
use dailies_domain::config::merge::Config;
use dailies_domain::naming::ProjectName;

use crate::api::{ApiError, Chain};
use crate::app::Core;
use crate::config::{self, ConfigError};
use crate::git;

/// A main checkout's effective config.
pub(crate) struct Shown {
    pub(crate) config: Config,
    /// The main checkout has a `.dailies.toml` its branch hasn't committed, so the
    /// worktrees of new sessions won't have it.
    pub(crate) is_file_uncommitted: bool,
}

pub(crate) async fn run(core: &Core, name: &ProjectName) -> Result<Shown, ApiError> {
    let project = {
        let lookup = name.clone();
        core.store
            .run(move |store| store.project_by_name(&lookup))
            .await?
            .ok_or_else(|| ApiError::not_found(format!("there is no project {name}")))?
    };
    let main_checkout = &project.path;
    let config = config::load(main_checkout, main_checkout)
        .await
        .map_err(|error| config_failed(&error))?;
    let is_file_uncommitted = is_file_uncommitted(core, main_checkout).await?;
    Ok(Shown {
        config,
        is_file_uncommitted,
    })
}

/// Whether `main_checkout` has a `.dailies.toml` its branch hasn't committed.
pub(crate) async fn is_file_uncommitted(
    core: &Core,
    main_checkout: &Path,
) -> Result<bool, ApiError> {
    Ok(config::has_file(main_checkout)
        .await
        .map_err(|error| config_failed(&error))?
        && !git::is_committed(&core.host_env, main_checkout, FILE)
            .await
            .map_err(|error| ApiError::failed("git failed", &error))?)
}

pub(crate) fn config_failed(error: &ConfigError) -> ApiError {
    match error {
        ConfigError::Invalid { .. } => ApiError::invalid(Chain(error).to_string()),
        ConfigError::Read { .. } => ApiError::failed("could not read the config", error),
    }
}
