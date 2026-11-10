//! `dailies serve`: hosts the core in the foreground (ADR-0001).

use dailies_core::DailiesHome;
use dailies_core::host::{self, HostOptions};

pub(crate) fn run(proxy_port: u16, http_port: u16) -> anyhow::Result<()> {
    let home = DailiesHome::from_env()?;
    host::serve(HostOptions {
        home: Some(home),
        proxy_port,
        http_port,
        login_shell: None,
    })?;
    Ok(())
}
