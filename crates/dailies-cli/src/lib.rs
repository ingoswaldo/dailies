//! The `dailies` command line (architecture §4.12).
//!
//! `dailies serve` will host the core and every other command will be a client of the host's
//! control endpoint (ADR-0001). For now `dailies` only answers `--help` and `--version`.

use clap::Parser;

/// The parsed `dailies` command line.
#[derive(Debug, Parser)]
#[command(name = "dailies", version, about, long_about = None)]
pub struct Cli {}

/// Runs the command `cli` asks for.
pub fn run(cli: &Cli) -> anyhow::Result<()> {
    // No commands yet: clap answers `--help` and `--version` before `run` is called.
    let Cli {} = cli;
    Ok(())
}
