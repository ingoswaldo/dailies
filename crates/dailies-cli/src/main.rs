//! `dailies`, the Dailies command line (architecture §4.12).
//!
//! `dailies serve` will host the core and every other command will be a client of the host's
//! control endpoint (ADR-0001). For now it only answers `--help` and `--version`.

use anyhow::Context as _;
use clap::Parser;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;

#[derive(Debug, Parser)]
#[command(name = "dailies", version, about)]
struct Cli {}

fn main() -> anyhow::Result<()> {
    let Cli {} = Cli::parse();
    init_tracing()?;
    Ok(())
}

/// Sends logs to stderr, so stdout carries only command output. `RUST_LOG` sets the filter;
/// when it is unset or empty the level is `info`, and when it is invalid `dailies` stops.
fn init_tracing() -> anyhow::Result<()> {
    let filter = EnvFilter::builder()
        .with_default_directive(LevelFilter::INFO.into())
        .from_env()
        .context("RUST_LOG is not a valid log filter")?;
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    Ok(())
}
