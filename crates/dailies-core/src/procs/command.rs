//! A command that setup runs to its end, such as a dependency pair's install command (EN-2):
//! its output is passed on line by line as it comes, and its last lines are kept for when it
//! fails.
//!
//! Like a process, it runs through `sh -c` in a process group of its own, so whatever it
//! started stops with it: right after it exits, and when the run is dropped before then.

use std::io;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use nix::sys::signal::Signal;
use nix::unistd::Pid;
use tokio::process::Command;
use tokio::task::JoinSet;

use super::logs::LogBuffer;
use super::process::{read_lines, signal_group};

/// How long the output of a command that has exited gets to be read to its end. Ending its
/// process group closes it, unless something the command started left the group.
const OUTPUT_GRACE: Duration = Duration::from_secs(1);

/// Runs `command` with `sh -c` in `dir` until it exits, handing each line it writes to
/// stdout or stderr to `output` as it comes. Fails unless the command exits with status 0,
/// with the last `kept` lines it wrote.
pub(crate) async fn run_to_end(
    command: &str,
    dir: &Path,
    kept: usize,
    output: impl Fn(&str) + Send + Sync + 'static,
) -> Result<(), CommandError> {
    let mut child = Command::new("/bin/sh")
        .arg("-c")
        .arg(command)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .map_err(CommandError::Spawn)?;
    let mut group = Group(
        child
            .id()
            .and_then(|pid| i32::try_from(pid).ok())
            .map(Pid::from_raw),
    );

    let output = Arc::new(output);
    let tail = Arc::new(Mutex::new(LogBuffer::new(kept)));
    let pass_on = || {
        let (output, tail) = (Arc::clone(&output), Arc::clone(&tail));
        move |line: String| {
            output(&line);
            tail.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(line);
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
    // Timing out only stops reading: everything the command wrote before it exited has
    // been read by then.
    let _ = tokio::time::timeout(OUTPUT_GRACE, readers.join_all()).await;
    if status.success() {
        return Ok(());
    }
    let output = tail
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .tail(kept);
    Err(CommandError::Failed { status, output })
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
