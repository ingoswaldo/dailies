//! One module per command group (architecture §4.12).

pub(crate) mod agent;
pub(crate) mod changes;
pub(crate) mod config;
pub(crate) mod edit;
pub(crate) mod env;
pub(crate) mod logs;
pub(crate) mod open;
pub(crate) mod project;
pub(crate) mod pull_request;
pub(crate) mod serve;
pub(crate) mod session;
pub(crate) mod settings;
pub(crate) mod trust;

use dailies_core::DailiesHome;
use dailies_core::client::ControlClient;

/// The running host on `$DAILIES_HOME`.
fn client() -> anyhow::Result<ControlClient> {
    let home = DailiesHome::from_env()?;
    Ok(ControlClient::connect(&home)?)
}
