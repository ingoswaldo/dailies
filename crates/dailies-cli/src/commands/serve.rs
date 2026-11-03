//! `dailies serve`: hosts the core in the foreground (ADR-0001).

use dailies_core::DailiesHome;
use dailies_core::host::{self, HostOptions};

pub(crate) fn run(proxy_port: u16, control_port: u16) -> anyhow::Result<()> {
    let home = DailiesHome::from_env()?;
    host::serve(HostOptions {
        home,
        proxy_port,
        control_port,
    })?;
    Ok(())
}
