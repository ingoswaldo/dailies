//! One process of an environment (EN-5, EN-9): an actor that runs it, starts it again
//! when it crashes, after a wait that grows with each crash in a row, restarts it when asked,
//! keeps its output and stops it. A crash that starting it again can't help, such as a
//! command that wasn't found, leaves it down until it is restarted. It reports each start,
//! crash and stop as an event and as a line in the process's logs.
//!
//! Each run of the process goes through `sh -c` in a process group of its own, so stopping
//! it also stops whatever it started (`php -S` workers, `npm run dev` children). The group is
//! signalled while its leader runs, and once more right after the leader exits, to kill
//! what the leader left behind; never later, when its id could belong to another process.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use dailies_domain::environment::{ProcessName, STABLE_RUN, is_worth_restarting, restart_delay};
use dailies_domain::events::{ProcessChange, ProcessEvent};
use dailies_domain::naming::SessionRef;
use nix::errno::Errno;
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{JoinHandle, JoinSet};
use tracing::{debug, info, warn};

use super::logs::{EnvironmentLogs, LineSource, LogBuffer};
use crate::events::EventBus;
use crate::host::env::HostEnv;

/// Longer lines are cut, so a process that never writes a newline can't fill the memory.
const MAX_LINE_BYTES: usize = 16 * 1024;

/// How long a process gets to exit after SIGTERM before it gets SIGKILL.
const STOP_GRACE: Duration = Duration::from_secs(5);
/// How long to keep reading a run's output after it exits, for lines still in the pipe.
const OUTPUT_GRACE: Duration = Duration::from_secs(1);

/// Restart requests a process holds before asking for more waits.
const RESTART_QUEUE: usize = 4;

/// What a process tells about itself, and to whom: the session it belongs to, the event bus
/// and its environment's logs.
#[derive(Debug, Clone)]
pub(crate) struct Owner {
    pub(crate) session: SessionRef,
    pub(crate) events: EventBus,
    pub(crate) logs: EnvironmentLogs,
}

/// What the process is doing, as its actor last said.
#[derive(Debug, Clone, Default)]
struct Status {
    /// While it runs.
    pid: Option<u32>,
    /// When the run in progress started.
    started: Option<Instant>,
    /// How many times it has exited, or failed to start again.
    exits: u64,
    /// How it last exited.
    last_exit: Option<String>,
    /// Its last crash, until it is restarted. It still counts once a run after it has lasted
    /// [`STABLE_RUN`]; [`Process::crash`] leaves it out then.
    crash: Option<Crash>,
}

/// A crash a process hasn't got over yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Crash {
    /// How the run ended, or why it couldn't start.
    pub(crate) status: String,
    /// Whether Dailies stopped starting it again, as starting it again can't help.
    pub(crate) gave_up: bool,
}

/// The answer to a restart request: the new run's pid, or why it couldn't start.
type RestartReply = oneshot::Sender<Result<u32, Arc<io::Error>>>;

/// A process of an environment. Dropping it stops the process in the background;
/// [`stop`](Self::stop) also waits until it has exited.
#[derive(Debug)]
pub(crate) struct Process {
    name: ProcessName,
    port: u16,
    logs: EnvironmentLogs,
    status: watch::Receiver<Status>,
    restarts: mpsc::Sender<RestartReply>,
    stop: Option<oneshot::Sender<()>>,
    supervisor: JoinHandle<()>,
}

impl Process {
    /// Runs `command` with `sh -c` in `dir`, with `variables` added to the host's, and
    /// keeps it running. Fails only when the first run can't start.
    pub(crate) fn spawn(
        name: ProcessName,
        command: &str,
        dir: &Path,
        port: u16,
        variables: &BTreeMap<String, String>,
        host_env: &HostEnv,
        owner: Owner,
    ) -> io::Result<Self> {
        let logs = owner.logs.clone();
        let launch = Launch {
            name: name.clone(),
            command: command.to_owned(),
            dir: dir.to_owned(),
            variables: variables.clone(),
            host_env: host_env.clone(),
            owner,
        };
        // Commands can carry secrets (`API_KEY=… php …`), so only debug logs show them.
        debug!(process = %name, command, "the process's command");
        let first = launch.start()?;
        info!(session = %launch.owner.session, process = %name, port, "started a process");
        let (status_sender, status) = watch::channel(Status {
            pid: Some(first.pid),
            started: Some(first.started),
            ..Status::default()
        });
        let (restarts, restart_requests) = mpsc::channel(RESTART_QUEUE);
        let (stop, stop_requested) = oneshot::channel();
        let supervisor = tokio::spawn(supervise(
            launch,
            first,
            status_sender,
            restart_requests,
            stop_requested,
        ));
        Ok(Self {
            name,
            port,
            logs,
            status,
            restarts,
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

    /// The id of the process while it runs.
    pub(crate) fn pid(&self) -> Option<u32> {
        self.status.borrow().pid
    }

    pub(crate) fn is_running(&self) -> bool {
        self.pid().is_some()
    }

    /// The process's last crash, while it is down after it or hasn't run for
    /// [`STABLE_RUN`] since; `None` once it has, or once it was restarted.
    pub(crate) fn crash(&self) -> Option<Crash> {
        let status = self.status.borrow();
        let recovered = status
            .started
            .is_some_and(|started| started.elapsed() >= STABLE_RUN);
        if recovered {
            None
        } else {
            status.crash.clone()
        }
    }

    /// Waits until the process has exited for the first time, and says how.
    pub(crate) async fn exited(&self) -> String {
        let mut status = self.status.clone();
        match status.wait_for(|status| status.exits > 0).await {
            Ok(status) => status.last_exit.clone().unwrap_or_default(),
            Err(_) => "its supervisor stopped".to_owned(),
        }
    }

    /// The last `count` lines the process wrote.
    pub(crate) fn output_tail(&self, count: usize) -> Vec<String> {
        self.logs.output_tail(&self.name, count)
    }

    /// What restarts the process, which can be held without holding the process.
    pub(crate) fn restarter(&self) -> Restarter {
        Restarter {
            name: self.name.clone(),
            requests: self.restarts.clone(),
        }
    }

    /// Stops the process and everything in its group, and waits until they have exited.
    pub(crate) async fn stop(mut self) {
        if let Some(stop) = self.stop.take() {
            // Fails only when the supervisor already ended; nothing is left to stop then.
            let _ = stop.send(());
        }
        if let Err(error) = (&mut self.supervisor).await {
            warn!(process = %self.name, %error, "a process supervisor failed");
        }
    }
}

/// Restarts one process: stops the run in progress, or skips the wait after a crash, and
/// starts it again at once.
#[derive(Debug, Clone)]
pub(crate) struct Restarter {
    name: ProcessName,
    requests: mpsc::Sender<RestartReply>,
}

impl Restarter {
    /// Restarts the process and returns the new run's pid.
    pub(crate) async fn restart(self) -> Result<u32, RestartError> {
        let (reply, answer) = oneshot::channel();
        let gone = || RestartError::Stopped(self.name.clone());
        self.requests.send(reply).await.map_err(|_| gone())?;
        answer
            .await
            .map_err(|_| gone())?
            .map_err(|source| RestartError::Start {
                process: self.name.clone(),
                source,
            })
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub(crate) enum RestartError {
    #[error("the process {0} was stopped")]
    Stopped(ProcessName),
    #[error("the process {process} could not start again")]
    Start {
        process: ProcessName,
        #[source]
        source: Arc<io::Error>,
    },
}

/// How to run the process, the same every time it starts.
#[derive(Debug)]
struct Launch {
    name: ProcessName,
    command: String,
    dir: PathBuf,
    variables: BTreeMap<String, String>,
    host_env: HostEnv,
    owner: Owner,
}

/// One run of the process.
#[derive(Debug)]
struct Running {
    child: Child,
    pid: u32,
    group: Option<Pid>,
    started: Instant,
    readers: JoinSet<()>,
}

impl Launch {
    /// Starts a run, with its output going to the process's logs.
    fn start(&self) -> io::Result<Running> {
        let mut child = shell(&self.host_env, &self.command, &self.dir)
            .envs(&self.variables)
            .spawn()?;
        let pid = child.id().expect("a child that was just spawned has an id");
        let group = group_of(&child);
        let mut readers = JoinSet::new();
        if let Some(stdout) = child.stdout.take() {
            readers.spawn(read_lines(stdout, self.keep_output()));
        }
        if let Some(stderr) = child.stderr.take() {
            readers.spawn(read_lines(stderr, self.keep_output()));
        }
        self.publish(ProcessChange::Started { pid });
        Ok(Running {
            child,
            pid,
            group,
            started: Instant::now(),
            readers,
        })
    }

    fn keep_output(&self) -> impl FnMut(String) + Send + 'static {
        let (logs, name) = (self.owner.logs.clone(), self.name.clone());
        move |line| logs.push(&name, LineSource::Process, line)
    }

    /// A line in the process's logs from Dailies.
    fn note(&self, text: String) {
        self.owner.logs.push(&self.name, LineSource::Dailies, text);
    }

    fn publish(&self, change: ProcessChange) {
        self.owner.events.publish(ProcessEvent {
            session: self.owner.session.clone(),
            process: self.name.clone(),
            change,
        });
    }

    fn crashed(&self, status: &str, crashes: u32, restart_in: Duration) {
        warn!(
            session = %self.owner.session,
            process = %self.name,
            status,
            crashes,
            restart_in_ms = restart_in.as_millis(),
            "a process crashed; it starts again after a wait"
        );
        self.note(format!(
            "crashed ({status}); starting again in {}",
            wait_text(restart_in)
        ));
        self.publish(ProcessChange::Crashed {
            status: status.to_owned(),
            crashes,
            restart_in,
        });
    }

    fn gave_up(&self, status: &str) {
        warn!(
            session = %self.owner.session,
            process = %self.name,
            status,
            path = %self.host_env.path().to_string_lossy(),
            "a process's command wasn't found; it won't start again until it is restarted"
        );
        self.note(format!(
            "crashed ({status}): its command wasn't found, so it won't start again on its own; \
             once the command is on the PATH the Dailies host runs with, `dailies session \
             restart {} {}` starts it",
            self.owner.session, self.name
        ));
        self.publish(ProcessChange::GaveUp {
            status: status.to_owned(),
        });
    }

    fn stopped(&self, status: &str) {
        info!(session = %self.owner.session, process = %self.name, status, "stopped a process");
        self.note(format!("stopped ({status})"));
        self.publish(ProcessChange::Stopped {
            status: status.to_owned(),
        });
    }

    /// Notes a new run; a run that couldn't start is reported as the crash it then is.
    fn started_again(&self, run: &Result<Running, Arc<io::Error>>) {
        if let Ok(run) = run {
            self.note(format!("started again (pid {})", run.pid));
        }
    }
}

/// What ended a run, or the wait for one.
enum Woke {
    /// It exited, or couldn't start, without being asked to. `hopeless` when starting it
    /// again can't help.
    Crashed {
        status: String,
        ran: Duration,
        hopeless: bool,
    },
    /// It was asked to stop, and has.
    Stopped(String),
    /// It was asked to restart, and has stopped.
    Restart(String, RestartReply),
}

/// Owns the process's runs until it is told to stop: starts it again after each crash,
/// after [`restart_delay`], unless starting it again can't help, and at once when asked to
/// restart.
async fn supervise(
    launch: Launch,
    first: Running,
    status: watch::Sender<Status>,
    mut restarts: mpsc::Receiver<RestartReply>,
    mut stop: oneshot::Receiver<()>,
) {
    let mut crashes: u32 = 0;
    let mut run: Result<Running, Arc<io::Error>> = Ok(first);
    loop {
        let woke = match &mut run {
            Ok(running) => watch_run(running, &mut stop, &mut restarts).await,
            Err(error) => Woke::Crashed {
                status: format!("could not start: {error}"),
                ran: Duration::ZERO,
                hopeless: error.kind() == io::ErrorKind::NotFound,
            },
        };
        let exit = match &woke {
            Woke::Crashed { status, .. } | Woke::Stopped(status) | Woke::Restart(status, _) => {
                status.clone()
            }
        };
        let crash = match &woke {
            Woke::Crashed { hopeless, .. } => Some(Crash {
                status: exit.clone(),
                gave_up: *hopeless,
            }),
            Woke::Stopped(_) | Woke::Restart(..) => None,
        };
        status.send_modify(|status| {
            status.pid = None;
            status.started = None;
            status.exits += 1;
            status.last_exit = Some(exit);
            status.crash = crash;
        });
        let reply = match woke {
            Woke::Stopped(exit) => {
                launch.stopped(&exit);
                return;
            }
            Woke::Restart(exit, reply) => {
                launch.stopped(&exit);
                crashes = 0;
                Some(reply)
            }
            Woke::Crashed {
                status: exit,
                ran,
                hopeless,
            } => {
                if ran >= STABLE_RUN {
                    crashes = 0;
                }
                crashes = crashes.saturating_add(1);
                let wait = (!hopeless).then(|| restart_delay(crashes));
                match wait {
                    Some(wait) => launch.crashed(&exit, crashes, wait),
                    None => launch.gave_up(&exit),
                }
                tokio::select! {
                    () = sleep_for(wait) => None,
                    // Asked to stop, or the `Process` was dropped.
                    _ = &mut stop => return,
                    Some(reply) = restarts.recv() => {
                        crashes = 0;
                        Some(reply)
                    }
                }
            }
        };
        run = launch.start().map_err(Arc::new);
        launch.started_again(&run);
        if let Ok(running) = &run {
            status.send_modify(|status| {
                status.pid = Some(running.pid);
                status.started = Some(running.started);
                // Asked to restart: whatever crashed before is the past.
                if reply.is_some() {
                    status.crash = None;
                }
            });
        }
        if let Some(reply) = reply {
            // Fails only when whoever asked stopped waiting for the answer.
            let _ = reply.send(match &run {
                Ok(running) => Ok(running.pid),
                Err(error) => Err(Arc::clone(error)),
            });
        }
    }
}

/// Waits until `running` exits on its own, or stops it when asked to stop or restart.
async fn watch_run(
    running: &mut Running,
    stop: &mut oneshot::Receiver<()>,
    restarts: &mut mpsc::Receiver<RestartReply>,
) -> Woke {
    tokio::select! {
        exit = running.child.wait() => {
            // The leader is gone; anything it left in its group would otherwise run on
            // unowned.
            end_group(&mut running.group);
            finish_reading(&mut running.readers).await;
            let hopeless = exit
                .as_ref()
                .is_ok_and(|exit| !is_worth_restarting(exit.code()));
            Woke::Crashed { status: describe(exit), ran: running.started.elapsed(), hopeless }
        }
        // Asked to stop, or the `Process` was dropped.
        _ = stop => Woke::Stopped(stop_run(running).await),
        Some(reply) = restarts.recv() => Woke::Restart(stop_run(running).await, reply),
    }
}

async fn stop_run(running: &mut Running) -> String {
    let exit = terminate(&mut running.child, running.group).await;
    end_group(&mut running.group);
    finish_reading(&mut running.readers).await;
    describe(exit)
}

/// Waits for a run's output readers to reach the end of its output, so the logs hold
/// everything it wrote before its exit is reported. Gives up after [`OUTPUT_GRACE`]: only
/// something that left the run's group can still hold the pipes open by then.
async fn finish_reading(readers: &mut JoinSet<()>) {
    let all_read = async { while readers.join_next().await.is_some() {} };
    if tokio::time::timeout(OUTPUT_GRACE, all_read).await.is_err() {
        debug!("stopped reading a process's output, which something outside its group holds");
        readers.abort_all();
    }
}

/// Sleeps for `wait`, or forever when there is none.
async fn sleep_for(wait: Option<Duration>) {
    match wait {
        Some(wait) => tokio::time::sleep(wait).await,
        None => std::future::pending().await,
    }
}

/// Kills every process left in the group, once.
fn end_group(group: &mut Option<Pid>) {
    if let Some(group) = group.take() {
        signal_group(group, Signal::SIGKILL);
    }
}

fn describe(exit: io::Result<ExitStatus>) -> String {
    match exit {
        Ok(status) => status.to_string(),
        Err(error) => format!("could not wait for it: {error}"),
    }
}

/// A restart wait as people read it: `250ms`, `2s`.
fn wait_text(wait: Duration) -> String {
    let millis = wait.as_millis();
    if millis.is_multiple_of(1_000) {
        format!("{}s", millis / 1_000)
    } else {
        format!("{millis}ms")
    }
}

/// `sh -c command` in `dir` with the host's variables, in a process group of its own, with
/// no input and its output piped. Killed when dropped: a backstop for when the host's
/// runtime goes away without stopping it.
pub(super) fn shell(host_env: &HostEnv, command: &str, dir: &Path) -> Command {
    let mut shell = host_env.command("/bin/sh");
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
pub(super) fn keep_in(logs: Arc<Mutex<LogBuffer<String>>>) -> impl FnMut(String) {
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
