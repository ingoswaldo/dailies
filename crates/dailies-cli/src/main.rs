//! Entry point of the `dailies` binary: parses the command line, installs logging, and hands
//! over to the `dailies_cli` library.

use std::io::IsTerminal;

use clap::Parser;
use dailies_cli::Cli;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    init_tracing();
    dailies_cli::run(cli)
}

/// Sends logs to stderr, so stdout carries only command output, in colour only when stderr
/// is a terminal. `RUST_LOG` sets the filter (default `info`). Directives it can't parse are
/// reported on stderr and skipped, so a typo in `RUST_LOG` never stops a command.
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
