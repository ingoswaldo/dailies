//! One program in a terminal of a session: its agent in the agent terminal (AG-2), or its
//! session shell (TN-1). An actor that owns the pseudo-terminal, keeps the program's output,
//! streams it to viewers, passes on their input and resizes, says when it last saw each (for
//! the guessed agent state, AG-5), and stops the program.
//!
//! The terminal's blocking ends each get a thread: one reads the output, one writes the
//! input, and one waits for the program to exit. The output goes into a bounded scrollback
//! and, under the same lock, to the live viewers, so a viewer that attaches gets the
//! scrollback then the live output with no gap and nothing twice. A viewer that falls too
//! far behind is sent a terminal reset and the scrollback again, so it never holds up the
//! program or the other viewers.

use std::collections::VecDeque;
use std::fmt;
use std::io::{self, ErrorKind, Read, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc as std_mpsc};
use std::thread;
use std::time::{Duration, Instant};

use dailies_domain::terminal::TerminalExit;
use nix::errno::Errno;
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use portable_pty::{Child, ExitStatus, MasterPty};
use tokio::sync::{broadcast, mpsc, watch};
use tracing::{debug, info, warn};

use crate::pty::{self, PtyCommand, PtyError, TerminalSize};
use crate::session;

/// How much of the program's output is kept: the oldest bytes go first.
pub const SCROLLBACK_BYTES: usize = 4 * 1024 * 1024;
/// How long the program gets to exit after SIGHUP before it gets SIGKILL.
pub const STOP_GRACE: Duration = Duration::from_secs(5);
/// How long to keep reading after the program exits, for output still in the terminal.
const OUTPUT_GRACE: Duration = Duration::from_secs(1);
/// Chunks of output a viewer may fall behind by before it is sent the scrollback again.
const LIVE_CHUNKS: usize = 1024;
/// The most read from the terminal at once.
const READ_BYTES: usize = 16 * 1024;
/// Writes a viewer may queue before writing waits for the program to read its input.
const INPUT_QUEUE: usize = 64;
/// RIS, which resets an xterm-like terminal: what a viewer that fell behind is sent before
/// the scrollback again.
const RESET: &[u8] = b"\x1bc";

/// A running, or exited, program and its terminal. Cheap to clone. Dropping every clone
/// doesn't stop the program, whose terminal stays open while it runs: [`stop`](Self::stop)
/// it first.
#[derive(Clone)]
pub struct TerminalRunner {
    pid: u32,
    output: Arc<Mutex<Output>>,
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    input: mpsc::Sender<Vec<u8>>,
    exit: watch::Receiver<Option<TerminalExit>>,
    activity: Arc<watch::Sender<Activity>>,
}

/// When the terminal last saw output, input and a resize; `None` until it saw one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    pub output: Option<Instant>,
    pub input: Option<Instant>,
    pub resize: Option<Instant>,
}

impl fmt::Debug for TerminalRunner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TerminalRunner")
            .field("pid", &self.pid)
            .field("exit", &*self.exit.borrow())
            .finish_non_exhaustive()
    }
}

impl TerminalRunner {
    /// Starts `command` in a new terminal of [`TerminalSize::INITIAL`].
    pub fn start(command: &PtyCommand) -> Result<Self, PtyError> {
        let pty::Pty {
            master,
            mut child,
            reader,
            writer,
            pid,
        } = pty::spawn(command, TerminalSize::INITIAL)?;
        let output = Arc::new(Mutex::new(Output::new()));
        let (exit_sender, exit) = watch::channel(None);
        let (input, input_requests) = mpsc::channel(INPUT_QUEUE);
        let (read_all, all_read) = std_mpsc::channel();
        let activity = Arc::new(watch::Sender::new(Activity::default()));
        let threads = spawn_thread("terminal-output", {
            let output = Arc::clone(&output);
            let activity = Arc::clone(&activity);
            move || read_output(reader, &output, &activity, &read_all)
        })
        .and_then(|()| {
            spawn_thread("terminal-input", move || {
                write_input(writer, input_requests);
            })
        })
        .and_then(|()| {
            let output = Arc::clone(&output);
            spawn_thread("terminal-wait", move || {
                wait_for_exit(child.as_mut(), pid, &output, &all_read, &exit_sender);
            })
        });
        if let Err(error) = threads {
            // Without its threads nobody could stop or reap it.
            signal_group(pid, Signal::SIGKILL);
            return Err(PtyError::Thread(error));
        }
        info!(pid, program = %command.program.display(), "started a program in a terminal");
        Ok(Self {
            pid,
            output,
            master: Arc::new(Mutex::new(master)),
            input,
            exit,
            activity,
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// How the program exited; `None` while it runs.
    pub fn exit(&self) -> Option<TerminalExit> {
        self.exit.borrow().clone()
    }

    /// Waits until the program has exited, and says how.
    pub async fn exited(&self) -> TerminalExit {
        let mut exit = self.exit.clone();
        match exit.wait_for(Option::is_some).await {
            Ok(exit) => exit.clone().unwrap_or_else(unknown_exit),
            Err(_) => unknown_exit(),
        }
    }

    /// When the terminal last saw output, input and a resize, updated as they happen.
    pub fn activity(&self) -> watch::Receiver<Activity> {
        self.activity.subscribe()
    }

    /// A new viewer of the terminal: the scrollback, then the live output.
    pub fn attach(&self) -> Viewer {
        Viewer::new(Arc::clone(&self.output))
    }

    /// Sends `bytes` to the program as typed input. Waits while the program isn't reading
    /// its input, but not past its exit. Fails once the program has exited.
    pub async fn write(&self, bytes: Vec<u8>) -> Result<(), Exited> {
        self.activity
            .send_modify(|activity| activity.input = Some(Instant::now()));
        let mut exit = self.exit.clone();
        tokio::select! {
            biased;
            _ = exit.wait_for(Option::is_some) => Err(Exited),
            sent = self.input.send(bytes) => sent.map_err(|_| Exited),
        }
    }

    /// Resizes the terminal, which tells the program its new size. The last resize wins.
    pub fn resize(&self, size: TerminalSize) -> Result<(), PtyError> {
        self.activity
            .send_modify(|activity| activity.resize = Some(Instant::now()));
        lock(&self.master)
            .resize(size.pty())
            .map_err(|error| PtyError::Resize(error.into()))
    }

    /// Stops the program and everything it started that is still in its session, other
    /// process groups and `nohup` jobs included: SIGHUP, then SIGKILL once [`STOP_GRACE`]
    /// has passed or once the program exits, whichever comes first for each. Returns how
    /// it exited, once nothing is left; a program that already exited is left as it is.
    pub async fn stop(&self) -> TerminalExit {
        if let Some(exit) = self.exit() {
            return exit;
        }
        signal_group(self.pid, Signal::SIGHUP);
        let pid = self.pid;
        // The rest of its session: a job in a group of its own doesn't get the group's.
        if let Err(error) =
            tokio::task::spawn_blocking(move || session::signal(pid, Signal::SIGHUP)).await
        {
            warn!(pid, %error, "could not signal a terminal's session");
        }
        if let Ok(exit) = tokio::time::timeout(STOP_GRACE, self.exited()).await {
            return exit;
        }
        warn!(
            pid = self.pid,
            "a terminal's program didn't exit after SIGHUP; killing it"
        );
        signal_group(self.pid, Signal::SIGKILL);
        self.exited().await
    }
}

/// The program has exited, so it takes no more input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the terminal's program has exited")]
pub struct Exited;

/// What a viewer gets from the terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalChunk {
    /// Output, as the program wrote it.
    Bytes(Vec<u8>),
    /// The program exited; nothing follows.
    Exited(TerminalExit),
}

/// One viewer of a terminal.
pub struct Viewer {
    output: Arc<Mutex<Output>>,
    /// What to hand out before reading live output again.
    pending: VecDeque<TerminalChunk>,
    live: broadcast::Receiver<Live>,
    /// The program's exit was handed out.
    done: bool,
}

impl fmt::Debug for Viewer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Viewer")
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl Viewer {
    fn new(output: Arc<Mutex<Output>>) -> Self {
        let (pending, live) = lock(&output).snapshot(&[]);
        Self {
            output,
            pending,
            live,
            done: false,
        }
    }

    /// The next output or the exit. The first is the scrollback, unless it is empty. `None`
    /// after the exit.
    pub async fn next(&mut self) -> Option<TerminalChunk> {
        loop {
            if let Some(chunk) = self.pending.pop_front() {
                self.done = matches!(chunk, TerminalChunk::Exited(_));
                return Some(chunk);
            }
            if self.done {
                return None;
            }
            match self.live.recv().await {
                Ok(Live::Bytes(bytes)) => return Some(TerminalChunk::Bytes(bytes.to_vec())),
                Ok(Live::Exited(exit)) => {
                    self.done = true;
                    return Some(TerminalChunk::Exited(exit));
                }
                Err(broadcast::error::RecvError::Lagged(missed)) => {
                    debug!(
                        missed,
                        "a terminal viewer fell behind; resending the scrollback"
                    );
                    (self.pending, self.live) = lock(&self.output).snapshot(RESET);
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }
}

/// What the live viewers are sent.
#[derive(Debug, Clone)]
enum Live {
    Bytes(Arc<[u8]>),
    Exited(TerminalExit),
}

/// The program's output: what is kept of it, and where it goes live.
struct Output {
    scrollback: VecDeque<u8>,
    live: broadcast::Sender<Live>,
    exit: Option<TerminalExit>,
}

impl Output {
    fn new() -> Self {
        Self {
            scrollback: VecDeque::new(),
            live: broadcast::Sender::new(LIVE_CHUNKS),
            exit: None,
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        self.scrollback.extend(bytes);
        let excess = self.scrollback.len().saturating_sub(SCROLLBACK_BYTES);
        self.scrollback.drain(..excess);
        // Fails only when nobody views the terminal.
        let _ = self.live.send(Live::Bytes(Arc::from(bytes)));
    }

    fn finish(&mut self, exit: TerminalExit) {
        self.exit = Some(exit.clone());
        let _ = self.live.send(Live::Exited(exit));
    }

    /// `prefix` and the scrollback, then the exit if there is one, and a receiver of what
    /// comes next.
    fn snapshot(&mut self, prefix: &[u8]) -> (VecDeque<TerminalChunk>, broadcast::Receiver<Live>) {
        let mut pending = VecDeque::new();
        let kept = self.scrollback.make_contiguous();
        if !kept.is_empty() || !prefix.is_empty() {
            pending.push_back(TerminalChunk::Bytes([prefix, kept].concat()));
        }
        if let Some(exit) = &self.exit {
            pending.push_back(TerminalChunk::Exited(exit.clone()));
        }
        (pending, self.live.subscribe())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn spawn_thread(name: &str, run: impl FnOnce() + Send + 'static) -> io::Result<()> {
    thread::Builder::new()
        .name(name.to_owned())
        .spawn(run)
        .map(drop)
}

/// Reads the terminal until the program and everything holding its terminal are gone, then
/// says so on `read_all`.
fn read_output(
    mut reader: Box<dyn Read + Send>,
    output: &Mutex<Output>,
    activity: &watch::Sender<Activity>,
    read_all: &std_mpsc::Sender<()>,
) {
    let mut buffer = vec![0; READ_BYTES];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                lock(output).push(&buffer[..read]);
                activity.send_modify(|activity| activity.output = Some(Instant::now()));
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            // Linux reports the terminal's other end closing as EIO.
            Err(error) => {
                debug!(%error, "stopped reading a terminal");
                break;
            }
        }
    }
    let _ = read_all.send(());
}

/// Writes each input to the terminal, until every [`TerminalRunner`] is gone.
fn write_input(mut writer: Box<dyn Write + Send>, mut requests: mpsc::Receiver<Vec<u8>>) {
    while let Some(bytes) = requests.blocking_recv() {
        if let Err(error) = writer.write_all(&bytes).and_then(|()| writer.flush()) {
            debug!(%error, "could not write to a terminal");
        }
    }
}

/// Waits for the program to exit, kills what it left in its group and its session, waits
/// a little for the rest of its output, then records the exit after it.
fn wait_for_exit(
    child: &mut (dyn Child + Send + Sync),
    pid: u32,
    output: &Mutex<Output>,
    all_read: &std_mpsc::Receiver<()>,
    exit_sender: &watch::Sender<Option<TerminalExit>>,
) {
    let exit = match child.wait() {
        Ok(status) => terminal_exit(&status),
        Err(error) => {
            warn!(pid, %error, "could not wait for a terminal's program");
            unknown_exit()
        }
    };
    // The program is gone; anything it left in its group or its session, such as a `nohup`
    // job, would otherwise run on unowned.
    signal_group(pid, Signal::SIGKILL);
    session::kill_all(pid);
    if all_read.recv_timeout(OUTPUT_GRACE).is_err() {
        debug!(
            pid,
            "a terminal is still held open after its program exited"
        );
    }
    info!(pid, exit = %exit, "a terminal's program exited");
    lock(output).finish(exit.clone());
    exit_sender.send_replace(Some(exit));
}

fn terminal_exit(status: &ExitStatus) -> TerminalExit {
    match status.signal() {
        Some(signal) => TerminalExit {
            code: None,
            signal: Some(signal.to_owned()),
        },
        None => TerminalExit {
            code: i32::try_from(status.exit_code()).ok(),
            signal: None,
        },
    }
}

fn unknown_exit() -> TerminalExit {
    TerminalExit {
        code: None,
        signal: None,
    }
}

/// Sends `signal` to the process group the program leads.
fn signal_group(pid: u32, signal: Signal) {
    let Ok(group) = i32::try_from(pid) else {
        return;
    };
    match killpg(Pid::from_raw(group), signal) {
        // The group has no processes left.
        Ok(()) | Err(Errno::ESRCH) => {}
        Err(error) => warn!(group, %signal, %error, "could not signal a terminal's process group"),
    }
}
