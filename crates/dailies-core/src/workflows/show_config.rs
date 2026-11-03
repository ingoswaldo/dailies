//! Show a project's effective config (PR-5): find the project, then read the config files
//! of its main checkout over their stack preset. Only reads, so it runs beside other
//! workflows.

use dailies_domain::config::merge::Config;
use dailies_domain::naming::ProjectName;

use crate::api::{ApiError, Chain};
use crate::app::Core;
use crate::config::{self, ConfigError};

pub(crate) async fn run(core: &Core, name: &ProjectName) -> Result<Config, ApiError> {
    let project = {
        let lookup = name.clone();
        core.store
            .run(move |store| store.project_by_name(&lookup))
            .await?
            .ok_or_else(|| ApiError::not_found(format!("there is no project {name}")))?
    };
    config::load(&project.path, &project.path)
        .await
        .map_err(|error| match &error {
            ConfigError::Invalid { .. } => ApiError::invalid(Chain(&error).to_string()),
            ConfigError::Read { .. } => ApiError::failed("could not read the config", &error),
        })
}
