//! Process sources (EN-5, ADR-0006): the project's own list of its dev processes, such as
//! Laravel's `php artisan dev:list --json`, read from the worktree.

use std::path::Path;
use std::process::ExitStatus;

use dailies_domain::config::placeholders::Template;
use dailies_domain::environment::{ProcessNameError, ProcessSourceKind, ProcessSpec};
use serde::Deserialize;

use super::command::capture;
use crate::host::env::HostEnv;

/// Output lines shown when listing the processes fails.
const OUTPUT_SHOWN: usize = 10;

/// What a process source listed.
#[derive(Debug)]
pub(crate) enum Listed {
    Processes(Vec<ProcessSpec>),
    /// The checkout doesn't have the source, such as a Laravel without `artisan dev`.
    Missing,
}

/// Runs the source's list command in `checkout`, with the host's variables, and reads the
/// processes it prints.
pub(crate) async fn list(
    host_env: &HostEnv,
    kind: ProcessSourceKind,
    checkout: &Path,
) -> Result<Listed, SourceError> {
    let output = capture(host_env, kind.list_command(), checkout)
        .await
        .map_err(SourceError::Run)?;
    if !output.status.success() {
        let text = format!("{}{}", output.stdout, output.stderr);
        if kind.is_missing_from(&text) {
            return Ok(Listed::Missing);
        }
        return Err(SourceError::Failed {
            status: output.status,
            output: last_lines(&text),
        });
    }
    parse(&output.stdout).map(Listed::Processes)
}

/// One entry of `dev:list --json`. Its other fields (colour, source, priority) are for
/// `artisan dev`'s own screen.
#[derive(Debug, Deserialize)]
struct Entry {
    name: String,
    command: String,
}

/// The processes of `dev:list --json`'s output: a JSON array on its last line that holds
/// one, as PHP may print notices before it.
fn parse(stdout: &str) -> Result<Vec<ProcessSpec>, SourceError> {
    let json = stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| line.starts_with('['))
        .ok_or_else(|| SourceError::NotJson {
            output: last_lines(stdout),
            source: None,
        })?;
    let entries: Vec<Entry> = serde_json::from_str(json).map_err(|error| SourceError::NotJson {
        output: last_lines(stdout),
        source: Some(error),
    })?;
    entries
        .into_iter()
        .map(|entry| {
            let name = entry
                .name
                .parse()
                .map_err(|error| SourceError::BadName { error })?;
            Ok(ProcessSpec {
                name,
                command: Template::literal(entry.command),
            })
        })
        .collect()
}

fn last_lines(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let skip = lines.len().saturating_sub(OUTPUT_SHOWN);
    lines[skip..]
        .iter()
        .map(|line| (*line).to_owned())
        .collect()
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SourceError {
    #[error("the list command could not run")]
    Run(#[source] std::io::Error),
    #[error("the list command failed ({status}); its last output:\n{}", output.join("\n"))]
    Failed {
        status: ExitStatus,
        output: Vec<String>,
    },
    #[error(
        "the list command printed no JSON list of processes; its last output:\n{}",
        output.join("\n")
    )]
    NotJson {
        output: Vec<String>,
        /// Why the line that looked like the list isn't one.
        #[source]
        source: Option<serde_json::Error>,
    },
    #[error("it lists a process whose name Dailies can't use")]
    BadName {
        #[source]
        error: ProcessNameError,
    },
}
