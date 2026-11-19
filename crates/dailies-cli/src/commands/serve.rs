//! `dailies serve`: hosts the core in the foreground (ADR-0001).

use dailies_core::DailiesHome;
use dailies_core::clean_urls::CleanUrlsOptions;
use dailies_core::host::{self, HostOptions};

/// `proxy_port`: `None` for the session URL port setting.
pub(crate) fn run(proxy_port: Option<u16>, http_port: u16) -> anyhow::Result<()> {
    let home = DailiesHome::from_env()?;
    host::serve(HostOptions {
        home: Some(home),
        proxy_port,
        http_port,
        login_shell: None,
        clean_urls: CleanUrlsOptions::system(),
    })?;
    Ok(())
}
