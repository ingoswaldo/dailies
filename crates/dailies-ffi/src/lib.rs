//! Dailies' core for the native shells, through `UniFFI` (architecture §4.11).
//!
//! No logic lives here: each export translates one `dailies-core` call and its result. The
//! macOS app is the host (ADR-0001), so it starts one with [`DailiesHost::start`], reaches
//! its core through [`DailiesHost::core`], and stops it with [`DailiesHost::shutdown`].
//!
//! The exports are `async`, so Swift awaits them without blocking a thread. The core runs on
//! [`RUNTIME`], a tokio runtime this crate owns: every export hands its work to it and
//! awaits the result, so it doesn't matter which executor polls the export's future.

mod listener;
mod log_stream;
mod records;
mod terminal_stream;

use std::future::Future;
use std::io;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use dailies_core::DailiesHome;
use dailies_core::host::{DEFAULT_HTTP_PORT, DEFAULT_PROXY_PORT, Host, HostOptions, LoginShell};
use nix::sys::signal::{SigSet, SigmaskHow, pthread_sigmask};
use tokio::runtime::Runtime;
use tokio::sync::RwLock;
use tokio::task::AbortHandle;

pub use listener::{EventListener, Subscription};
pub use log_stream::{LogListener, LogStream};
pub use records::{
    ActiveSingleView, AddedProjectView, AgentStateView, AgentView, BaseBranchView, BeforeDelete,
    BranchCheckView, BranchCommitView, BranchOutcome, ChangedFileView, ChangesKind, ChangesView,
    CleanupItemView, ColourFamily, CommitListingView, CommitView, CommittedView, ConfigFileView,
    CoreError, CutView, DatabaseEngine, DatabaseMode, DatabasePreviewView, DatabaseView,
    DiffLineKind, DiffLineView, DiffView, EndedView, EnvValueView, EnvValuesView, EnvironmentView,
    ErrorKind, EventView, FileKind, FileListingView, FindingView, HostError, HunkView,
    KeepCheckView, KeepChoices, KeepConflictView, KeepOutcomeView, KeptView, LeftView, LogLineView,
    LogSource, LossView, LossesView, MainCheckoutView, MergePlace, NeedsInputView, OfferedOutcome,
    OverviewView, OwnedView, PreconditionKind, PreconditionView, ProcessState, ProcessView,
    ProjectChoices, ProjectOverviewView, ProjectPreviewView, ProjectView, QuitView,
    RebaseRequestView, ReminderCommandView, ReminderView, RowStateView, SessionAgentView,
    SessionChoices, SessionOutcome, SessionPreviewView, SessionRowView, SessionStatus, SessionView,
    SetupStepOutcome, SetupStepView, SourcedStateView, SplitRowView, StagingState, StateSourceView,
    TerminalRunView,
};
pub use terminal_stream::{TerminalListener, TerminalStream};

uniffi::setup_scaffolding!();

/// The runtime the core runs on, for as long as the process lives. Kept as a result so a
/// runtime that can't start fails each call instead of panicking across the FFI boundary.
static RUNTIME: LazyLock<io::Result<Runtime>> = LazyLock::new(build_runtime);

fn build_runtime() -> io::Result<Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("dailies-core")
        .on_thread_start(unblock_signals)
        .build()
}

/// Clears the calling thread's signal mask. A new thread copies the mask of the thread that
/// made it, and the runtime is made by whichever thread first calls an export: in the app,
/// a Swift concurrency thread, which blocks signals. A process the core starts copies the
/// mask too, so without this a session's processes would never get the SIGTERM that stops
/// them.
fn unblock_signals() {
    // SIG_SETMASK with a valid set can't fail.
    let _ = pthread_sigmask(SigmaskHow::SIG_SETMASK, Some(&SigSet::empty()), None);
}

/// Runs `future` on [`RUNTIME`] and waits for it. Fails, with why, if the runtime couldn't
/// start or `future` panicked.
async fn on_runtime<T: Send + 'static>(
    future: impl Future<Output = T> + Send + 'static,
) -> Result<T, String> {
    run_on(RUNTIME.as_ref(), future).await
}

/// [`on_runtime`] on `runtime`, which may have failed to start.
async fn run_on<T: Send + 'static>(
    runtime: Result<&Runtime, &io::Error>,
    future: impl Future<Output = T> + Send + 'static,
) -> Result<T, String> {
    let runtime = runtime.map_err(|error| format!("could not start the async runtime: {error}"))?;
    runtime
        .spawn(future)
        .await
        .map_err(|error| error.to_string())
}

/// What a running host shares with its core and its listeners.
#[derive(Debug, Default)]
struct Shared {
    /// `None` once shut down.
    host: RwLock<Option<Host>>,
    /// The tasks forwarding events and agent terminals to listeners, stopped on shutdown.
    /// Added to only while the host is read-locked, so shutdown, which write-locks it, sees
    /// every one.
    listeners: Mutex<Vec<AbortHandle>>,
}

/// A running Dailies host.
#[derive(Debug, uniffi::Object)]
pub struct DailiesHost {
    shared: Arc<Shared>,
}

#[uniffi::export]
impl DailiesHost {
    /// Becomes the host for `home` (`$DAILIES_HOME` or `~/.dailies` when `None`), with the
    /// proxy on `proxy_port` and its HTTP redirect on `http_port` (the defaults when `None`,
    /// a free port when 0). With `login_shell`, the host runs every program with the
    /// variables the user's login shell sets, and reads `DAILIES_HOME` from them: an app
    /// opened from Finder inherits launchd's minimal `PATH`. Fails with
    /// [`HostError::AlreadyRunning`] while another host, such as `dailies serve`, is
    /// running.
    #[uniffi::constructor]
    pub async fn start(
        home: Option<String>,
        proxy_port: Option<u16>,
        http_port: Option<u16>,
        login_shell: bool,
    ) -> Result<Arc<Self>, HostError> {
        let options = HostOptions {
            home: home.map(DailiesHome::new),
            proxy_port: proxy_port.unwrap_or(DEFAULT_PROXY_PORT),
            http_port: http_port.unwrap_or(DEFAULT_HTTP_PORT),
            login_shell: login_shell.then(LoginShell::user),
        };
        let host = on_runtime(Host::start(options))
            .await
            .map_err(|error| HostError::failed(&error))??;
        let shared = Shared {
            host: RwLock::new(Some(host)),
            listeners: Mutex::default(),
        };
        Ok(Arc::new(Self {
            shared: Arc::new(shared),
        }))
    }

    /// The host's core.
    pub fn core(&self) -> Arc<DailiesCore> {
        Arc::new(DailiesCore {
            shared: Arc::clone(&self.shared),
        })
    }

    /// Stops every listener, every session's processes and the host, then releases the
    /// host lock. Calling it again does nothing. Fails only if the shutdown couldn't run.
    pub async fn shutdown(&self) -> Result<(), HostError> {
        let shared = Arc::clone(&self.shared);
        on_runtime(async move {
            // Write-locked first: a subscribe still registering its listener finishes first.
            let mut host = shared.host.write().await;
            for listener in shared
                .listeners
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .drain(..)
            {
                listener.abort();
            }
            if let Some(host) = host.take() {
                host.shutdown().await;
            }
        })
        .await
        .map_err(|error| HostError::failed(&error))
    }
}

/// The core's API (architecture §4.10), as the shells call it.
#[derive(Debug, uniffi::Object)]
pub struct DailiesCore {
    shared: Arc<Shared>,
}

/// Runs `$body` on [`RUNTIME`] with `$core`, the running host's core, or fails if the host
/// has shut down. The host stays read-locked while `$body` runs, so shutdown waits for it.
macro_rules! core_call {
    ($self:ident, |$core:ident| $body:expr) => {{
        let shared = Arc::clone(&$self.shared);
        on_runtime(async move {
            let host = shared.host.read().await;
            let $core = host.as_ref().ok_or_else(CoreError::stopped)?.core();
            $body
        })
        .await
        .map_err(|error| CoreError::failed(&error))?
    }};
}

#[uniffi::export]
impl DailiesCore {
    /// Every session.
    pub async fn sessions(&self) -> Result<Vec<SessionView>, CoreError> {
        core_call!(self, |core| Ok(core
            .sessions()
            .await?
            .into_iter()
            .map(SessionView::from)
            .collect()))
    }

    /// What quitting the host stops, for the user to confirm: each session whose
    /// environment has processes up, with its processes, and each session whose setup is
    /// running. Empty when nothing runs.
    pub async fn quit_stops(&self) -> Result<QuitView, CoreError> {
        core_call!(self, |core| Ok(core.quit_stops().await?.into()))
    }

    /// Everything the sidebar and Home show: every project with its main checkout and
    /// sessions, each with its row state, and the sessions needing input.
    pub async fn overview(&self) -> Result<OverviewView, CoreError> {
        core_call!(self, |core| Ok(core.overview().await?.into()))
    }

    /// Adds the git repository at `path` as a project with `choices`. Writes a draft
    /// `.dailies.toml` only when the repository has none and the draft isn't empty.
    pub async fn add_project(
        &self,
        path: String,
        choices: ProjectChoices,
    ) -> Result<AddedProjectView, CoreError> {
        core_call!(self, |core| Ok(core
            .add_project(path.as_ref(), choices.into())
            .await?
            .into()))
    }

    /// A project preview of the folder at `path` with `choices`: the name, the
    /// `.dailies.toml` and the effective config adding it would give. Stores and writes
    /// nothing; a folder, name or config problem is in the preview, not an error.
    pub async fn preview_project(
        &self,
        path: String,
        choices: ProjectChoices,
    ) -> Result<ProjectPreviewView, CoreError> {
        core_call!(self, |core| Ok(core
            .preview_project(path.as_ref(), &choices.into())
            .await?
            .into()))
    }

    /// Sets `project`'s main checkout URL to `url`, or clears it when `url` is `None`.
    pub async fn set_main_checkout_url(
        &self,
        project: String,
        url: Option<String>,
    ) -> Result<ProjectView, CoreError> {
        core_call!(self, |core| Ok(core
            .set_main_checkout_url(&project, url.as_deref())
            .await?
            .into()))
    }

    /// Creates a worktree session of `project` on `branch`, new or existing, with
    /// `choices`, then starts its agent, if it has one. Returns once setup has ended.
    pub async fn create_session(
        &self,
        project: String,
        branch: String,
        choices: SessionChoices,
    ) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core
            .create_session(&project, &branch, &choices.into())
            .await?
            .into()))
    }

    /// Creates a worktree session as `create_session` does, but returns as soon as it is
    /// recorded, `creating`; a setup that fails after shows on the session.
    pub async fn create_session_without_waiting(
        &self,
        project: String,
        branch: String,
        choices: SessionChoices,
    ) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core
            .create_session_without_waiting(&project, &branch, &choices.into())
            .await?
            .into()))
    }

    /// A session preview of `project` for `mode` (`worktree` or `single`; the project's
    /// default when `None`), `branch` and `choices`: what the New session dialog shows.
    /// Creates, stores and writes nothing; a choice the user can fix is a problem in it.
    pub async fn preview_session(
        &self,
        project: String,
        mode: Option<String>,
        branch: String,
        choices: SessionChoices,
    ) -> Result<SessionPreviewView, CoreError> {
        core_call!(self, |core| Ok(core
            .preview_session(&project, mode.as_deref(), &branch, &choices.into())
            .await?
            .into()))
    }

    /// Creates a single session of `project`, whose agent `agent` names starts in the main
    /// checkout with `first_prompt`. Refused with `ErrorKind::SingleSessionActive` while
    /// another single session of the project is active, unless `acknowledge_active`.
    pub async fn create_single_session(
        &self,
        project: String,
        agent: String,
        first_prompt: Option<String>,
        acknowledge_active: bool,
    ) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core
            .create_single_session(
                &project,
                &agent,
                first_prompt.as_deref(),
                acknowledge_active
            )
            .await?
            .into()))
    }

    /// Starts the agent of `session` (`<project>/<slug>`).
    pub async fn start_agent(&self, session: String) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core.start_agent(&session).await?.into()))
    }

    /// Stops the agent of `session`, leaving its environment running.
    pub async fn stop_agent(&self, session: String) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core.stop_agent(&session).await?.into()))
    }

    /// Everything the Environment tab shows of `session`. It can hold credentials: never
    /// log it.
    pub async fn environment(&self, session: String) -> Result<EnvironmentView, CoreError> {
        core_call!(self, |core| Ok(core.environment(&session).await?.into()))
    }

    /// Stops `process` of `session`, which stays down until it is started, or the whole
    /// environment when `process` is `None`. The agent keeps running.
    pub async fn stop_environment(
        &self,
        session: String,
        process: Option<String>,
    ) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core
            .stop_environment(&session, process.as_deref())
            .await?
            .into()))
    }

    /// Starts `process` of `session`, or the whole environment when `process` is `None`,
    /// as starting the session does but never its agent.
    pub async fn start_environment(
        &self,
        session: String,
        process: Option<String>,
    ) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core
            .start_environment(&session, process.as_deref())
            .await?
            .into()))
    }

    /// Restarts `process` of `session`, or every process when `process` is `None`, even
    /// one stopped by hand.
    pub async fn restart(
        &self,
        session: String,
        process: Option<String>,
    ) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core
            .restart(&session, process.as_deref())
            .await?
            .into()))
    }

    /// The connection URL of `session`'s session database. It holds a password: never log
    /// it.
    pub async fn database_url(&self, session: String) -> Result<String, CoreError> {
        core_call!(self, |core| Ok(core.database_url(&session).await?))
    }

    /// The `view` of the changes of `session`: its files, totals and, for branch changes,
    /// the commits on its branch. A missing checkout or base branch is the view's problem.
    pub async fn changes(
        &self,
        session: String,
        view: ChangesKind,
    ) -> Result<ChangesView, CoreError> {
        core_call!(self, |core| Ok(core
            .changes(&session, view.into())
            .await?
            .into()))
    }

    /// The diff of `path`, a file the `view` of the changes of `session` lists.
    pub async fn file_diff(
        &self,
        session: String,
        view: ChangesKind,
        path: String,
    ) -> Result<DiffView, CoreError> {
        core_call!(self, |core| Ok(core
            .file_diff(&session, view.into(), &path)
            .await?
            .into()))
    }

    /// Stages `paths` of the uncommitted changes of `session`, or all of them when `None`.
    pub async fn stage(
        &self,
        session: String,
        paths: Option<Vec<String>>,
    ) -> Result<(), CoreError> {
        core_call!(self, |core| Ok(core
            .stage(&session, paths.as_deref())
            .await?))
    }

    /// Takes `paths` of the uncommitted changes of `session`, or all of them when `None`,
    /// out of the index.
    pub async fn unstage(
        &self,
        session: String,
        paths: Option<Vec<String>>,
    ) -> Result<(), CoreError> {
        core_call!(self, |core| Ok(core
            .unstage(&session, paths.as_deref())
            .await?))
    }

    /// Returns `paths` of the uncommitted changes of `session` to `HEAD`, which can't be
    /// undone.
    pub async fn discard(&self, session: String, paths: Vec<String>) -> Result<(), CoreError> {
        core_call!(self, |core| Ok(core.discard(&session, &paths).await?))
    }

    /// Commits what is staged in the checkout of `session` with `message`. A failing hook's
    /// output is in the error.
    pub async fn commit(
        &self,
        session: String,
        message: String,
    ) -> Result<CommittedView, CoreError> {
        core_call!(self, |core| Ok(core
            .commit(&session, &message)
            .await?
            .into()))
    }

    /// Stops the worktree session `session` (SE-8): its agent, its processes and its session
    /// URL, keeping its worktree, branch and session database. It stays stopped when the
    /// host starts again.
    pub async fn stop_session(&self, session: String) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core.stop_session(&session).await?.into()))
    }

    /// Starts the stopped worktree session `session` again (SE-8): its `before_start` hooks,
    /// its processes on the ports they had, and its session URL. Its agent stays stopped.
    pub async fn start_session(&self, session: String) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core.start_session(&session).await?.into()))
    }

    /// The exact list of what cutting the worktree session `session` loses (NF-6), read
    /// without changing anything, in the order the cut removes it.
    pub async fn cut_losses(&self, session: String) -> Result<LossesView, CoreError> {
        core_call!(self, |core| Ok(core.cut_losses(&session).await?.into()))
    }

    /// Cuts the worktree session `session` (SE-8): runs its `before_delete` hooks unless
    /// `before_delete` skips them, stops its agent and processes, then removes everything
    /// Dailies created for it, without merging. A failing hook is `HookFailed`, before
    /// anything changes. What can't be removed is listed as left, and the session stays,
    /// broken.
    pub async fn cut_session(
        &self,
        session: String,
        before_delete: BeforeDelete,
    ) -> Result<CutView, CoreError> {
        core_call!(self, |core| Ok(core
            .cut_session(&session, before_delete.into())
            .await?
            .into()))
    }

    /// Ends the single session `session` (SE-8): its agent stops and the session leaves
    /// Dailies; the main checkout stays as the agent left it.
    pub async fn end_session(&self, session: String) -> Result<EndedView, CoreError> {
        core_call!(self, |core| Ok(core.end_session(&session).await?.into()))
    }

    /// The Keep check of the worktree session `session` (RV-6), read without changing
    /// anything.
    pub async fn keep_check(&self, session: String) -> Result<KeepCheckView, CoreError> {
        core_call!(self, |core| Ok(core.keep_check(&session).await?.into()))
    }

    /// Keeps the worktree session `session` with `choices` (RV-6): merged and cleaned up,
    /// or a conflict that changed nothing. A refusal lists every reason; a failing
    /// `before_delete` hook is `HookFailed`, after the merge.
    pub async fn keep_session(
        &self,
        session: String,
        choices: KeepChoices,
    ) -> Result<KeepOutcomeView, CoreError> {
        core_call!(self, |core| Ok(core
            .keep_session(&session, &choices.into())
            .await?
            .into()))
    }

    /// Asks the running agent of `session` to rebase onto its base branch and resolve the
    /// conflicts merging it has.
    pub async fn ask_agent_to_rebase(
        &self,
        session: String,
    ) -> Result<RebaseRequestView, CoreError> {
        core_call!(self, |core| Ok(core
            .ask_agent_to_rebase(&session)
            .await?
            .into()))
    }

    /// Attaches `listener` to the logs of `process` of `session`, or of every process when
    /// `process` is `None`: it gets the lines kept so far, then each line as it comes, in
    /// batches, then the end once the environment stops.
    pub async fn attach_logs(
        &self,
        session: String,
        process: Option<String>,
        listener: Arc<dyn LogListener>,
    ) -> Result<Arc<LogStream>, CoreError> {
        let shared = Arc::clone(&self.shared);
        let stream = core_call!(self, |core| {
            let stream = log_stream::forward(
                core.attach_logs(&session, process.as_deref()).await?,
                listener,
            );
            track(&shared, stream.task.clone());
            Ok::<_, CoreError>(stream)
        })?;
        Ok(Arc::new(stream))
    }

    /// Attaches `listener` to the agent terminal of `session`: it gets the output kept so
    /// far, then the live output, then the agent's exit.
    pub async fn attach_terminal(
        &self,
        session: String,
        listener: Arc<dyn TerminalListener>,
    ) -> Result<Arc<TerminalStream>, CoreError> {
        let shared = Arc::clone(&self.shared);
        let stream = core_call!(self, |core| {
            let stream = terminal_stream::forward(core.attach_terminal(&session).await?, listener);
            track(&shared, stream.task.clone());
            Ok::<_, CoreError>(stream)
        })?;
        Ok(Arc::new(stream))
    }

    /// Forwards every event from now on to `listener`, until the subscription is cancelled
    /// or dropped, or the host shuts down.
    pub async fn subscribe(
        &self,
        listener: Arc<dyn EventListener>,
    ) -> Result<Arc<Subscription>, CoreError> {
        let shared = Arc::clone(&self.shared);
        let task = core_call!(self, |core| {
            let task = listener::forward(core.subscribe(), listener);
            track(&shared, task.clone());
            Ok::<_, CoreError>(task)
        })?;
        Ok(Arc::new(Subscription { task }))
    }
}

/// Registers `task`, which forwards to a listener, so shutdown stops it. Call it while the
/// host is read-locked.
fn track(shared: &Shared, task: AbortHandle) {
    let mut listeners = shared
        .listeners
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    // Drop the finished ones, so attaching and detaching doesn't grow the list.
    listeners.retain(|forwarding| !forwarding.is_finished());
    listeners.push(task);
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;
    use std::time::Duration;

    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;
    use tempfile::TempDir;

    use super::*;

    /// Ignores every event.
    struct Ignore;

    impl EventListener for Ignore {
        fn on_event(&self, _event: EventView) {}
    }

    async fn start(dir: &TempDir) -> Arc<DailiesHost> {
        let home = dir.path().join("home").display().to_string();
        DailiesHost::start(Some(home), Some(0), Some(0), false)
            .await
            .unwrap()
    }

    /// Waits up to five seconds for `task` to end.
    async fn ended(task: &AbortHandle) -> bool {
        for _ in 0..500 {
            if task.is_finished() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }

    fn listeners(host: &DailiesHost) -> usize {
        host.shared.listeners.lock().unwrap().len()
    }

    /// Built from a thread that blocks every signal, as Swift's threads block them, the
    /// runtime still starts processes that SIGTERM stops.
    #[test]
    fn processes_the_runtime_starts_get_sigterm_whichever_thread_made_it() {
        std::thread::spawn(|| {
            pthread_sigmask(SigmaskHow::SIG_BLOCK, Some(&SigSet::all()), None).unwrap();
            let runtime = build_runtime().unwrap();
            let stopped = runtime.block_on(async {
                // Spawned, so it runs on one of the runtime's threads, not this one.
                tokio::spawn(async {
                    let mut child = tokio::process::Command::new("sleep")
                        .arg("30")
                        .kill_on_drop(true)
                        .spawn()
                        .unwrap();
                    let pid = Pid::from_raw(i32::try_from(child.id().unwrap()).unwrap());
                    kill(pid, Signal::SIGTERM).unwrap();
                    tokio::time::timeout(Duration::from_secs(5), child.wait()).await
                })
                .await
                .unwrap()
            });
            let status = stopped.expect("SIGTERM didn't stop the process").unwrap();
            assert_eq!(status.signal(), Some(Signal::SIGTERM as i32));
        })
        .join()
        .unwrap();
    }

    #[tokio::test]
    async fn a_runtime_that_could_not_start_fails_the_call_instead_of_panicking() {
        let failed = io::Error::other("no threads left");

        let result = run_on(Err(&failed), async {}).await;

        assert_eq!(
            result,
            Err("could not start the async runtime: no threads left".to_owned())
        );
    }

    #[tokio::test]
    async fn subscribing_again_forgets_the_cancelled_listeners() {
        let dir = TempDir::new().unwrap();
        let host = start(&dir).await;
        let core = host.core();
        let cancelled = core.subscribe(Arc::new(Ignore)).await.unwrap();
        cancelled.cancel();
        assert!(ended(&cancelled.task).await);

        let _subscription = core.subscribe(Arc::new(Ignore)).await.unwrap();

        assert_eq!(listeners(&host), 1);
        host.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn dropping_a_subscription_stops_its_listener() {
        let dir = TempDir::new().unwrap();
        let host = start(&dir).await;
        let subscription = host.core().subscribe(Arc::new(Ignore)).await.unwrap();
        let task = subscription.task.clone();

        drop(subscription);

        assert!(ended(&task).await);
        host.shutdown().await.unwrap();
    }

    /// A subscribe racing the shutdown either fails or registers its listener before the
    /// shutdown stops them all; none is left registered after it.
    #[tokio::test(flavor = "multi_thread")]
    async fn shutdown_stops_the_listeners_subscribed_while_it_runs() {
        let dir = TempDir::new().unwrap();
        let host = start(&dir).await;
        let core = host.core();
        let subscribing: Vec<_> = (0..50)
            .map(|_| {
                let core = Arc::clone(&core);
                tokio::spawn(async move { core.subscribe(Arc::new(Ignore)).await })
            })
            .collect();

        host.shutdown().await.unwrap();

        let mut subscriptions = Vec::new();
        for subscribe in subscribing {
            subscriptions.push(subscribe.await.unwrap());
        }
        assert_eq!(listeners(&host), 0);
        for subscription in subscriptions.iter().flatten() {
            assert!(ended(&subscription.task).await);
        }
    }
}
