//! One running process (EN-5): a task that owns the child, keeps its output and stops it.
//!
//! Each process runs through `sh -c` in a process group of its own, so stopping it also
//! stops whatever it started (`php -S` workers, `npm run dev` children). The group is
//! signalled while its leader runs, and once more right after the leader exits, to kill
//! what the leader left behind; never later, when its id could belong to another process.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use dailies_domain::environment::ProcessName;
use nix::errno::Errno;
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{oneshot, watch};
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};

use super::logs::LogBuffer;

/// Lines kept per process.
const LOG_LINES: usize = 2_000;

/// Longer lines are cut, so a process that never writes a newline can't fill the memory.
const MAX_LINE_BYTES: usize = 16 * 1024;

/// How long a process gets to exit after SIGTERM before it gets SIGKILL.
const STOP_GRACE: Duration = Duration::from_secs(5);

/// A running process. Dropping it stops the process in the background; [`stop`](Self::stop)
/// also waits until it has exited.
#[derive(Debug)]
pub(crate) struct Process {
    name: ProcessName,
    port: u16,
    logs: Arc<Mutex<LogBuffer>>,
    /// How the process ended, once it has.
    exit: watch::Receiver<Option<String>>,
    stop: Option<oneshot::Sender<()>>,
    supervisor: JoinHandle<()>,
}

impl Process {
    /// Runs `command` with `sh -c` in `dir`, with `variables` added to the environment it
    /// inherits.
    pub(crate) fn spawn(
        name: ProcessName,
        command: &str,
        dir: &Path,
        port: u16,
        variables: &BTreeMap<String, String>,
    ) -> io::Result<Self> {
        let mut child = shell(command, dir).envs(variables).spawn()?;
        let group = group_of(&child);
        // Commands can carry secrets (`API_KEY=… php …`), so only debug logs show them.
        info!(process = %name, port, "started a process");
        debug!(process = %name, command, "the process's command");

        let logs = Arc::new(Mutex::new(LogBuffer::new(LOG_LINES)));
        if let Some(stdout) = child.stdout.take() {
            tokio::spawn(read_lines(stdout, keep_in(Arc::clone(&logs))));
        }
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(read_lines(stderr, keep_in(Arc::clone(&logs))));
        }
        let (exit_sender, exit) = watch::channel(None);
        let (stop, stop_requested) = oneshot::channel();
        let supervisor = tokio::spawn(supervise(
            child,
            group,
            stop_requested,
            exit_sender,
            name.clone(),
        ));
        Ok(Self {
            name,
            port,
            logs,
            exit,
            stop: Some(stop),
            supervisor,
        })
    }

    pub(crate) fn name(&self) -> &ProcessName {
        &self.name
    }

    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    pub(crate) fn is_running(&self) -> bool {
        self.exit.borrow().is_none()
    }

    /// Waits until the process has exited, and says how.
    pub(crate) async fn exited(&self) -> String {
        let mut exit = self.exit.clone();
        match exit.wait_for(Option::is_some).await {
            Ok(status) => status.clone().unwrap_or_default(),
            Err(_) => "its supervisor stopped".to_owned(),
        }
    }

    /// The last `count` lines the process wrote.
    pub(crate) fn output_tail(&self, count: usize) -> Vec<String> {
        self.logs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .tail(count)
    }

    /// Stops the process and everything in its group, and waits until they have exited.
    pub(crate) async fn stop(mut self) {
        if let Some(stop) = self.stop.take() {
            // Fails only when the process already exited; nothing is left to stop then.
            let _ = stop.send(());
        }
        if let Err(error) = (&mut self.supervisor).await {
            warn!(process = %self.name, %error, "a process supervisor failed");
        }
    }
}

/// `sh -c command` in `dir`, in a process group of its own, with no input and its output
/// piped. Killed when dropped: a backstop for when the host's runtime goes away without
/// stopping it.
pub(super) fn shell(command: &str, dir: &Path) -> Command {
    let mut shell = Command::new("/bin/sh");
    shell
        .arg("-c")
        .arg(command)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    shell
}

/// The process group `child` leads, as [`shell`] started it in one of its own.
pub(super) fn group_of(child: &Child) -> Option<Pid> {
    child
        .id()
        .and_then(|pid| i32::try_from(pid).ok())
        .map(Pid::from_raw)
}

/// Owns the child until it exits on its own or is told to stop.
async fn supervise(
    mut child: Child,
    group: Option<Pid>,
    stop_requested: oneshot::Receiver<()>,
    exit: watch::Sender<Option<String>>,
    name: ProcessName,
) {
    let status = tokio::select! {
        status = child.wait() => status,
        // Asked to stop, or the `Process` was dropped.
        _ = stop_requested => terminate(&mut child, group).await,
    };
    // The leader is gone; anything it left in its group would otherwise run on unowned.
    if let Some(group) = group {
        signal_group(group, Signal::SIGKILL);
    }
    let status = match status {
        Ok(status) => status.to_string(),
        Err(error) => format!("could not wait for it: {error}"),
    };
    info!(process = %name, %status, "a process exited");
    exit.send_replace(Some(status));
}

/// SIGTERM to the group, then SIGKILL if the leader is still running after the grace time.
async fn terminate(child: &mut Child, group: Option<Pid>) -> io::Result<ExitStatus> {
    match group {
        Some(group) => signal_group(group, Signal::SIGTERM),
        None => child.start_kill()?,
    }
    if let Ok(status) = tokio::time::timeout(STOP_GRACE, child.wait()).await {
        return status;
    }
    if let Some(group) = group {
        signal_group(group, Signal::SIGKILL);
    }
    child.kill().await?;
    child.wait().await
}

pub(super) fn signal_group(group: Pid, signal: Signal) {
    match killpg(group, signal) {
        // The group has no processes left.
        Ok(()) | Err(Errno::ESRCH) => {}
        Err(error) => {
            warn!(group = group.as_raw(), %signal, %error, "could not signal a process group");
        }
    }
}

/// Adds each line it is given to `logs`.
pub(super) fn keep_in(logs: Arc<Mutex<LogBuffer>>) -> impl FnMut(String) {
    move |line| {
        logs.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(line);
    }
}

/// Reads `stream` line by line until it closes, and hands each line, without its line
/// ending, to `push`.
pub(super) async fn read_lines(stream: impl AsyncRead + Unpin, mut push: impl FnMut(String)) {
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    loop {
        line.clear();
        match read_line(&mut reader, &mut line).await {
            Ok(0) => break,
            Ok(_) => {
                let text = String::from_utf8_lossy(&line);
                push(text.trim_end_matches(['\n', '\r']).to_owned());
            }
            Err(error) => {
                debug!(%error, "stopped reading a process's output");
                break;
            }
        }
    }
}

/// Reads one line into `line`, keeping at most [`MAX_LINE_BYTES`] of it. Returns how many
/// bytes it consumed, 0 at the end of the stream.
async fn read_line(
    reader: &mut (impl AsyncBufRead + Unpin),
    line: &mut Vec<u8>,
) -> io::Result<usize> {
    let mut consumed = 0;
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok(consumed);
        }
        let (chunk, ends_line) = match available.iter().position(|&byte| byte == b'\n') {
            Some(end) => (&available[..=end], true),
            None => (available, false),
        };
        let room = MAX_LINE_BYTES.saturating_sub(line.len());
        line.extend_from_slice(&chunk[..chunk.len().min(room)]);
        let used = chunk.len();
        reader.consume(used);
        consumed += used;
        if ends_line {
            return Ok(consumed);
        }
    }
}
