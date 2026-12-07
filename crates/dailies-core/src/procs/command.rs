//! A command that setup runs to its end, such as a dependency pair's install command (EN-2):
//! its output is passed on line by line as it comes, and its last lines are kept for when it
//! fails.
//!
//! Like a process, it runs through `sh -c` in a process group of its own, so whatever it
//! started stops with it: right after it exits, and when the run is dropped before then.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::process::ExitStatus;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use nix::sys::signal::Signal;
use nix::unistd::Pid;
use tokio::task::JoinSet;
use tracing::debug;

use super::logs::LogBuffer;
use super::process::{group_of, keep_in, read_lines, shell, signal_group};
use crate::host::env::HostEnv;

/// How long the output of a command that has exited gets to be read to its end. Ending its
/// process group closes it, unless something the command started left the group.
const OUTPUT_GRACE: Duration = Duration::from_secs(1);

/// Runs `command` with `sh -c` in `dir`, with `variables` added to the host's, until
/// it exits, handing each line it writes to stdout or stderr to `output` as it comes. Fails
/// unless the command exits with status 0, with the last `kept` lines it wrote.
pub(crate) async fn run_to_end(
    host_env: &HostEnv,
    command: &str,
    dir: &Path,
    variables: &BTreeMap<String, String>,
    kept: usize,
    output: impl Fn(&str) + Send + Sync + 'static,
) -> Result<(), CommandError> {
    let mut child = shell(host_env, command, dir)
        .envs(variables)
        .spawn()
        .map_err(CommandError::Spawn)?;
    let mut group = Group(group_of(&child));

    let output = Arc::new(output);
    let tail = Arc::new(Mutex::new(LogBuffer::<String>::new(kept)));
    let pass_on = || {
        let output = Arc::clone(&output);
        let mut keep = keep_in(Arc::clone(&tail));
        move |line: String| {
            output(&line);
            keep(line);
        }
    };
    let mut readers = JoinSet::new();
    if let Some(stdout) = child.stdout.take() {
        readers.spawn(read_lines(stdout, pass_on()));
    }
    if let Some(stderr) = child.stderr.take() {
        readers.spawn(read_lines(stderr, pass_on()));
    }

    let status = child.wait().await.map_err(CommandError::Wait)?;
    group.end();
    if tokio::time::timeout(OUTPUT_GRACE, readers.join_all())
        .await
        .is_err()
    {
        // What the command wrote before it exited has been read by now; only what a
        // process that left its group writes later is missed.
        debug!("stopped reading a command's output, which something outside its group holds");
    }
    if status.success() {
        return Ok(());
    }
    let output = tail
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .tail(kept);
    Err(CommandError::Failed { status, output })
}

/// What a command run with [`capture`] wrote, and how it exited.
#[derive(Debug)]
pub(crate) struct Captured {
    pub(crate) status: ExitStatus,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// Runs `command` with `sh -c` in `dir`, with the host's variables, until it exits, and
/// returns what it wrote: for a command whose output is its result, such as `php artisan
/// dev:list --json`.
pub(crate) async fn capture(host_env: &HostEnv, command: &str, dir: &Path) -> io::Result<Captured> {
    let child = shell(host_env, command, dir).spawn()?;
    let mut group = Group(group_of(&child));
    let output = child.wait_with_output().await;
    group.end();
    let output = output?;
    Ok(Captured {
        status: output.status,
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// The command's process group, ended when dropped, so a run dropped before the command
/// exits leaves nothing running.
#[derive(Debug)]
struct Group(Option<Pid>);

impl Group {
    /// Kills every process left in the group. Only while the leader runs, or right after
    /// it exits: later, its id could belong to another process.
    fn end(&mut self) {
        if let Some(group) = self.0.take() {
            signal_group(group, Signal::SIGKILL);
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.end();
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum CommandError {
    #[error("the command could not start")]
    Spawn(#[source] io::Error),
    #[error("could not wait for the command to exit")]
    Wait(#[source] io::Error),
    #[error("the command failed ({status}){}", last_output(output))]
    Failed {
        status: ExitStatus,
        output: Vec<String>,
    },
}

fn last_output(lines: &[String]) -> String {
    if lines.is_empty() {
        " and wrote nothing".to_owned()
    } else {
        format!("; its last output:\n{}", lines.join("\n"))
    }
}
