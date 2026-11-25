//! Entry point of the Linux app: logging, its resources and the core's tokio runtime, then
//! the application, whose primary instance becomes the host (ADR-0016).

mod application;
mod ui;

use std::io::IsTerminal;
use std::time::Duration;

use anyhow::Context;
use dailies_core::clean_urls::CleanUrlsOptions;
use dailies_core::host::{DEFAULT_HTTP_PORT, HostOptions, LoginShell};
use dailies_linux_model::HostStart;
use gtk::prelude::*;
use gtk::{gio, glib};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;

use crate::application::DailiesApplication;

/// How long the core's runtime gets to finish once the app has quit and the host stopped.
const RUNTIME_SHUTDOWN: Duration = Duration::from_secs(5);

fn main() -> anyhow::Result<glib::ExitCode> {
    init_tracing();
    gio::resources_register_include!("dailies.gresource")
        .context("could not register the app's resources")?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("dailies-core")
        .build()
        .context("could not start the core's runtime")?;
    let start = HostStart::new(runtime.handle().clone(), host_options());
    let exit = DailiesApplication::new(start).run();
    runtime.shutdown_timeout(RUNTIME_SHUTDOWN);
    Ok(exit)
}

/// The host's options. Started from the desktop rather than a terminal, the app inherits
/// the desktop session's environment, without what the login shell's profile sets (a
/// `PATH` with `php`, `composer` and `node`, `DAILIES_HOME`), so the host reads the login
/// shell's variables, as the macOS app does.
fn host_options() -> HostOptions {
    let is_from_terminal = std::io::stdin().is_terminal();
    HostOptions {
        home: None,
        proxy_port: None,
        http_port: DEFAULT_HTTP_PORT,
        login_shell: (!is_from_terminal).then(LoginShell::user),
        clean_urls: CleanUrlsOptions::system(),
    }
}

/// Logs to stderr, as `dailies serve` does. `RUST_LOG` sets the filter (default `info`).
fn init_tracing() {
    let filter = EnvFilter::builder()
        .with_default_directive(LevelFilter::INFO.into())
        .from_env_lossy();
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .init();
}
