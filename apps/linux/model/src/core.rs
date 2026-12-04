//! The core as the model reaches it: [`CoreApi`], which [`HostedCore`] implements for the
//! host this app runs and tests fake. Its calls run on the core's tokio runtime, so the
//! model awaits them on the GTK main loop without blocking it.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use dailies_core::api::{
    self, AgentEdit, ApiError, BeforeDelete, Chain, KeepChoices, NewAgent, NewPullRequest,
    ProjectChoices, SessionChoices,
};
use dailies_core::host::{Host, HostError, HostOptions};
use dailies_core::view_models::{
    AddedProjectView, AgentView, BrowserOpenedView, BrowserView, ChangesKindView, ChangesView,
    CommittedView, CutView, DiffView, EditorOpenedView, EditorView, EndedView, EnvironmentView,
    EventView, KeepCheckView, KeepOutcomeView, LossesView, OverviewView, ProjectPreviewView,
    ProjectView, PullRequestStatusView, PushedView, QuitView, RebaseRequestView,
    SessionPreviewView, SessionView, SettingsView, TerminalOutputView, TrustView,
};
use tokio::runtime::Handle;
use tokio::sync::RwLock;
use tokio::task::AbortHandle;
use tracing::{debug, warn};

use crate::logs::{LogLine, LogStream};
use crate::terminal::{TerminalInput, TerminalKind, TerminalStream};

/// How many events wait for the main loop before the host's forwarder waits too. A burst
/// longer than that makes the core's own buffer drop the oldest, which a refresh covers.
const EVENT_BUFFER: usize = 256;

/// How many chunks of a terminal's output, or batches of log lines, wait for the main loop
/// before their viewer waits too; the core sends a terminal viewer that fell far behind
/// its kept output again, and holds up no process for a log viewer.
const OUTPUT_BUFFER: usize = 64;

/// How many keystrokes, pastes and resizes wait for a terminal's program to read them; the
/// widget drops what comes once its program stops reading.
const INPUT_BUFFER: usize = 1024;

/// A call to the core, awaited on the main loop.
pub type CoreCall<T> = Pin<Box<dyn Future<Output = Result<T, CoreError>>>>;

/// The calls the model makes to the core (architecture §4.10).
pub trait CoreApi {
    /// Everything the sidebar and Home show.
    fn overview(&self) -> CoreCall<OverviewView>;

    /// Every session, as its screen shows it.
    fn sessions(&self) -> CoreCall<Vec<SessionView>>;

    /// What quitting the host stops, for the user to confirm.
    fn quit_stops(&self) -> CoreCall<QuitView>;

    /// The project preview of the folder at `path` with `choices`. Stores and writes
    /// nothing.
    fn preview_project(&self, path: &Path, choices: ProjectChoices)
    -> CoreCall<ProjectPreviewView>;

    /// Adds the folder at `path` as a project with `choices`, or refuses it and writes
    /// nothing.
    fn add_project(&self, path: &Path, choices: ProjectChoices) -> CoreCall<AddedProjectView>;

    /// Removes `project` from Dailies, leaving its main checkout as it is; refused while it
    /// has sessions, naming them.
    fn remove_project(&self, project: &str) -> CoreCall<ProjectView>;

    /// The session preview of `project` for `mode` (`worktree` or `single`, the project's
    /// default mode when `None`), `branch` and `choices`. Creates, stores and writes
    /// nothing.
    fn preview_session(
        &self,
        project: &str,
        mode: Option<&str>,
        branch: &str,
        choices: SessionChoices,
    ) -> CoreCall<SessionPreviewView>;

    /// Creates a worktree session of `project` on `branch` with `choices`, and returns as
    /// soon as it is recorded, `creating`, while its setup goes on in the core.
    fn create_session(
        &self,
        project: &str,
        branch: &str,
        choices: SessionChoices,
    ) -> CoreCall<SessionView>;

    /// Creates a single session of `project`, whose agent `agent` starts in the main
    /// checkout with `first_prompt`. `acknowledge_active` says the user knows another single
    /// session of the project is active.
    fn create_single_session(
        &self,
        project: &str,
        agent: &str,
        first_prompt: Option<&str>,
        acknowledge_active: bool,
    ) -> CoreCall<SessionView>;

    /// Stops the worktree session `reference` (`<project>/<slug>`) names: its agent, its
    /// session shell, its processes and its session URL.
    fn stop_session(&self, reference: &str) -> CoreCall<SessionView>;

    /// Starts the stopped worktree session `reference` names again, but not its agent.
    fn start_session(&self, reference: &str) -> CoreCall<SessionView>;

    /// Ends the single session `reference` names: its agent stops and it leaves Dailies.
    fn end_session(&self, reference: &str) -> CoreCall<EndedView>;

    /// Starts the agent of the session `reference` names: its first launch with the
    /// session's first prompt, later ones in its current conversation (AG-7).
    fn start_agent(&self, reference: &str) -> CoreCall<SessionView>;

    /// Starts the agent of the session `reference` names in a new conversation, which
    /// becomes its current one.
    fn start_new_conversation(&self, reference: &str) -> CoreCall<SessionView>;

    /// Stops the agent of the session `reference` names; its environment keeps running and
    /// its terminal keeps its output.
    fn stop_agent(&self, reference: &str) -> CoreCall<SessionView>;

    /// A new viewer of the terminal `kind` of the session `reference` names. Refused when
    /// its program hasn't started in this host run.
    fn attach_terminal(&self, reference: &str, kind: TerminalKind) -> CoreCall<TerminalStream>;

    /// Starts the session shell of the session `reference` names in its checkout, unless
    /// it runs; one that exited is replaced by a fresh one.
    fn start_shell(&self, reference: &str) -> CoreCall<SessionView>;

    /// Ends the session shell of the session `reference` names, if it runs, and starts a
    /// fresh one.
    fn new_shell(&self, reference: &str) -> CoreCall<SessionView>;

    /// What the Environment tab shows of the worktree session `reference` names: its
    /// processes and their process states, whether its environment is up, and the process
    /// its session URL routes to.
    fn environment(&self, reference: &str) -> CoreCall<EnvironmentView>;

    /// The connection URL of the session database of the worktree session `reference`
    /// names: a `mysql://` URL with its login, or a SQLite file's path. Refused for a
    /// session sharing the main checkout's database, or with none. It holds a password:
    /// never log it.
    fn database_url(&self, reference: &str) -> CoreCall<String>;

    /// Restarts every process of the worktree session `reference` names on its port, even
    /// one stopped by hand, and returns once each has started again.
    fn restart_environment(&self, reference: &str) -> CoreCall<SessionView>;

    /// Stops the environment of the worktree session `reference` names: its processes and
    /// its route. Its agent and its session shell keep running.
    fn stop_environment(&self, reference: &str) -> CoreCall<SessionView>;

    /// Starts the stopped environment of the worktree session `reference` names: its
    /// `before_start` hooks, its processes and its route, but never its agent.
    fn start_environment(&self, reference: &str) -> CoreCall<SessionView>;

    /// Restarts `process` of the session `reference` names on the same port, even one
    /// stopped by hand, and returns once it has started again.
    fn restart_process(&self, reference: &str, process: &str) -> CoreCall<SessionView>;

    /// Stops `process` of the session `reference` names; it stays down until it is
    /// started, restarted, or its environment starts again.
    fn stop_process(&self, reference: &str, process: &str) -> CoreCall<SessionView>;

    /// Starts `process` of the session `reference` names on its own port, when it is down.
    fn start_process(&self, reference: &str, process: &str) -> CoreCall<SessionView>;

    /// A viewer of the logs of `process` of the session `reference` names. Refused while
    /// its environment isn't running.
    fn attach_logs(&self, reference: &str, process: &str) -> CoreCall<LogStream>;

    /// The `view` of the changes of the session `reference` names: its files, their totals
    /// and both views' file counts, or the view's problem. Starts watching its checkout, so
    /// a changes-updated event follows each change.
    fn changes(&self, reference: &str, view: ChangesKindView) -> CoreCall<ChangesView>;

    /// The diff of `path`, a file the `view` of the changes of the session `reference`
    /// names lists.
    fn file_diff(&self, reference: &str, view: ChangesKindView, path: &str) -> CoreCall<DiffView>;

    /// Opens the checkout of the session `reference` names in the editor setting's editor
    /// (RV-3): with `path`, that file in it.
    fn open_in_editor(&self, reference: &str, path: Option<&str>) -> CoreCall<EditorOpenedView>;

    /// Opens the session `reference` names in the browser setting's browser (EN-7): a
    /// worktree session's session URL, which needs it running, or a single session's
    /// project's main checkout URL.
    fn open_session(&self, reference: &str) -> CoreCall<BrowserOpenedView>;

    /// Opens the main checkout URL of `project` in the browser setting's browser (EN-7).
    /// Refused when the project has none.
    fn open_main_checkout(&self, project: &str) -> CoreCall<BrowserOpenedView>;

    /// The browser and editor settings, and the editor First detected opens in now.
    fn settings(&self) -> CoreCall<SettingsView>;

    /// Every known browser this system has, in list order, with whether it is detected and
    /// chosen; detected again on every call.
    fn browsers(&self) -> CoreCall<Vec<BrowserView>>;

    /// Every known editor this system has, in list order, with whether it is detected and
    /// chosen; detected again on every call.
    fn editors(&self) -> CoreCall<Vec<EditorView>>;

    /// Sets the browser setting to the known browser `key` names, or to System default.
    fn set_browser(&self, key: Option<&str>) -> CoreCall<SettingsView>;

    /// Sets the editor setting to the known editor `key` names, or to First detected.
    fn set_editor(&self, key: Option<&str>) -> CoreCall<SettingsView>;

    /// Sets the session URL port, the port the proxy listens on from the next time the host
    /// starts. Refused for a port only an admin can listen on, or one another program
    /// listens on now.
    fn set_session_url_port(&self, port: u16) -> CoreCall<SettingsView>;

    /// Makes the user's browsers trust the certificate authority, as `dailies trust` does
    /// (EN-6): on Linux in the user's NSS databases, with the command that would trust it
    /// system-wide.
    fn trust(&self) -> CoreCall<TrustView>;

    /// Every agent definition, built in first then custom in the order they were added,
    /// each with where its command was found (AG-1, AG-3). Detection runs on every call,
    /// so listing again is a rescan.
    fn agents(&self) -> CoreCall<Vec<AgentView>>;

    /// Adds the custom agent `agent` describes, or refuses it and changes nothing.
    fn add_agent(&self, agent: NewAgent) -> CoreCall<AgentView>;

    /// Changes the custom agent `key` names as `edit` says; its key stays. Built-in agents
    /// are refused.
    fn edit_agent(&self, key: &str, edit: AgentEdit) -> CoreCall<AgentView>;

    /// Removes the custom agent `key` names. Built-in agents are refused; agents already
    /// running keep running.
    fn remove_agent(&self, key: &str) -> CoreCall<AgentView>;

    /// Stages `paths`, files the uncommitted changes of the session `reference` names
    /// list, or every one of them when `None`.
    fn stage(&self, reference: &str, paths: Option<&[String]>) -> CoreCall<()>;

    /// Takes `paths`, or every uncommitted file when `None`, out of the index of the
    /// session `reference` names, leaving the files as they are.
    fn unstage(&self, reference: &str, paths: Option<&[String]>) -> CoreCall<()>;

    /// Returns `paths`, uncommitted files of the session `reference` names, to how they
    /// were last committed, which can't be undone.
    fn discard(&self, reference: &str, paths: &[String]) -> CoreCall<()>;

    /// Commits what is staged in the checkout of the session `reference` names with
    /// `message`. Refused with an empty message or nothing staged, or by a failing hook.
    fn commit(&self, reference: &str, message: &str) -> CoreCall<CommittedView>;

    /// Commits as [`commit`](Self::commit) does, then pushes the session's branch; a push
    /// that fails after the commit went in is the view's `push_failure`.
    fn commit_and_push(&self, reference: &str, message: &str) -> CoreCall<CommittedView>;

    /// Pushes the branch of the session `reference` names to the code host (RV-8).
    fn push(&self, reference: &str) -> CoreCall<PushedView>;

    /// The Keep check of the worktree session `reference` names (RV-6), read without
    /// changing anything: what keeping it merges, where, what blocks it, and what it
    /// cleans up.
    fn keep_check(&self, reference: &str) -> CoreCall<KeepCheckView>;

    /// Keeps the worktree session `reference` names with `choices`: merges it, or finds a
    /// conflict and changes nothing. Refused, with every reason, when the Keep check
    /// fails; a failing `before_delete` hook refuses after the merge.
    fn keep_session(&self, reference: &str, choices: KeepChoices) -> CoreCall<KeepOutcomeView>;

    /// The exact list of what cutting the worktree session `reference` names loses (NF-6),
    /// read without changing anything.
    fn cut_losses(&self, reference: &str) -> CoreCall<LossesView>;

    /// Cuts the worktree session `reference` names (SE-8), running its `before_delete`
    /// hooks unless `before_delete` skips them. A failing hook refuses and changes nothing;
    /// a resource it can't remove is left, and the session stays, broken.
    fn cut_session(&self, reference: &str, before_delete: BeforeDelete) -> CoreCall<CutView>;

    /// Asks the agent of the worktree session `reference` names to rebase onto its base
    /// branch and resolve the conflicts merging it has.
    fn ask_agent_to_rebase(&self, reference: &str) -> CoreCall<RebaseRequestView>;

    /// The pull request of the worktree session `reference` names (RV-5), read from its
    /// code host now and recorded on the session. A merge project asks no code host.
    fn pull_request(&self, reference: &str) -> CoreCall<PullRequestStatusView>;

    /// Creates the pull request of the worktree session `reference` names (RV-5) as `new`
    /// says, against its base branch, pushing its branch first when it needs to; then reads
    /// it from the code host again. Refused in a merge project, when the branch already has
    /// one that isn't closed, or when the remote lacks the base branch.
    fn create_pull_request(
        &self,
        reference: &str,
        new: NewPullRequest,
    ) -> CoreCall<PullRequestStatusView>;

    /// The host's events from now on. The channel closes once the host stops.
    fn subscribe(&self) -> async_channel::Receiver<EventView>;

    /// Stops every session's processes and agents and the host, then releases the host
    /// lock. Calling it again does nothing.
    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()>>>;
}

/// Why a call to the core failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    /// The core refused or failed the call, and says why.
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error("the Dailies host has stopped")]
    Stopped,
    /// The call couldn't run on the core's runtime, such as when it panicked.
    #[error("the call to the Dailies host failed: {0}")]
    Failed(String),
}

/// Why the app couldn't become the host.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StartError {
    /// Another host holds the host lock, such as `dailies serve`.
    #[error("{0}")]
    AnotherHostRunning(String),
    #[error("{0}")]
    Failed(String),
}

/// How to become the host, kept until the app's primary instance starts: a second instance
/// hands over to the first without ever starting one.
#[derive(Debug)]
pub struct HostStart {
    runtime: Handle,
    options: HostOptions,
}

impl HostStart {
    /// Becomes the host on `runtime`, the core's, with `options`.
    pub fn new(runtime: Handle, options: HostOptions) -> Self {
        Self { runtime, options }
    }

    /// Starts the host, which restores the sessions that were running in the background.
    pub(crate) async fn run(self) -> Result<HostedCore, StartError> {
        let Self { runtime, options } = self;
        let started = runtime
            .spawn(Host::start(options))
            .await
            .map_err(|error| StartError::Failed(error.to_string()))?;
        match started {
            Ok(host) => Ok(HostedCore::new(runtime, host)),
            Err(error @ HostError::AlreadyRunning { .. }) => {
                Err(StartError::AnotherHostRunning(error.to_string()))
            }
            Err(error) => Err(StartError::Failed(Chain(&error).to_string())),
        }
    }
}

/// What the host's core shares with the tasks that call it.
#[derive(Debug, Default)]
struct Shared {
    /// `None` once shut down.
    host: RwLock<Option<Host>>,
    /// The tasks forwarding events, stopped on shutdown.
    forwarders: Mutex<Vec<AbortHandle>>,
}

/// The core of the host this app runs.
#[derive(Debug, Clone)]
pub struct HostedCore {
    shared: Arc<Shared>,
    runtime: Handle,
}

impl HostedCore {
    fn new(runtime: Handle, host: Host) -> Self {
        let shared = Shared {
            host: RwLock::new(Some(host)),
            forwarders: Mutex::default(),
        };
        Self {
            shared: Arc::new(shared),
            runtime,
        }
    }
}

/// Runs `$body` on the runtime with `$core`, the running host's core, or fails if the host
/// has shut down. The host stays read-locked while `$body` runs, so shutdown waits for it.
macro_rules! on_core {
    ($self:ident, |$core:ident| $body:expr) => {{
        let shared = Arc::clone(&$self.shared);
        let task = $self.runtime.spawn(async move {
            let host = shared.host.read().await;
            let $core = host.as_ref().ok_or(CoreError::Stopped)?.core();
            $body.await.map_err(CoreError::from)
        });
        Box::pin(async move {
            task.await
                .map_err(|error| CoreError::Failed(error.to_string()))?
        })
    }};
}

impl CoreApi for HostedCore {
    fn overview(&self) -> CoreCall<OverviewView> {
        on_core!(self, |core| core.overview())
    }

    fn sessions(&self) -> CoreCall<Vec<SessionView>> {
        on_core!(self, |core| core.sessions())
    }

    fn quit_stops(&self) -> CoreCall<QuitView> {
        on_core!(self, |core| core.quit_stops())
    }

    fn preview_project(
        &self,
        path: &Path,
        choices: ProjectChoices,
    ) -> CoreCall<ProjectPreviewView> {
        let path = path.to_owned();
        on_core!(self, |core| core.preview_project(&path, &choices))
    }

    fn add_project(&self, path: &Path, choices: ProjectChoices) -> CoreCall<AddedProjectView> {
        let path = path.to_owned();
        on_core!(self, |core| core.add_project(&path, choices))
    }

    fn remove_project(&self, project: &str) -> CoreCall<ProjectView> {
        let project = project.to_owned();
        on_core!(self, |core| core.remove_project(&project))
    }

    fn preview_session(
        &self,
        project: &str,
        mode: Option<&str>,
        branch: &str,
        choices: SessionChoices,
    ) -> CoreCall<SessionPreviewView> {
        let (project, mode, branch) = (
            project.to_owned(),
            mode.map(str::to_owned),
            branch.to_owned(),
        );
        on_core!(self, |core| core.preview_session(
            &project,
            mode.as_deref(),
            &branch,
            &choices
        ))
    }

    fn create_session(
        &self,
        project: &str,
        branch: &str,
        choices: SessionChoices,
    ) -> CoreCall<SessionView> {
        let (project, branch) = (project.to_owned(), branch.to_owned());
        on_core!(self, |core| core
            .create_session_without_waiting(&project, &branch, &choices))
    }

    fn create_single_session(
        &self,
        project: &str,
        agent: &str,
        first_prompt: Option<&str>,
        acknowledge_active: bool,
    ) -> CoreCall<SessionView> {
        let (project, agent) = (project.to_owned(), agent.to_owned());
        let first_prompt = first_prompt.map(str::to_owned);
        on_core!(self, |core| core.create_single_session(
            &project,
            &agent,
            first_prompt.as_deref(),
            acknowledge_active
        ))
    }

    fn stop_session(&self, reference: &str) -> CoreCall<SessionView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.stop_session(&reference))
    }

    fn start_session(&self, reference: &str) -> CoreCall<SessionView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.start_session(&reference))
    }

    fn end_session(&self, reference: &str) -> CoreCall<EndedView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.end_session(&reference))
    }

    fn start_agent(&self, reference: &str) -> CoreCall<SessionView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.start_agent(&reference))
    }

    fn start_new_conversation(&self, reference: &str) -> CoreCall<SessionView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.start_new_conversation(&reference))
    }

    fn stop_agent(&self, reference: &str) -> CoreCall<SessionView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.stop_agent(&reference))
    }

    fn attach_terminal(&self, reference: &str, kind: TerminalKind) -> CoreCall<TerminalStream> {
        let reference = reference.to_owned();
        let runtime = self.runtime.clone();
        let attached: CoreCall<api::Terminal> =
            on_core!(self, |core| core.attach_terminal(&reference, kind.into()));
        Box::pin(async move { Ok(stream_of(&runtime, attached.await?)) })
    }

    fn start_shell(&self, reference: &str) -> CoreCall<SessionView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.start_shell(&reference))
    }

    fn new_shell(&self, reference: &str) -> CoreCall<SessionView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.new_shell(&reference))
    }

    fn environment(&self, reference: &str) -> CoreCall<EnvironmentView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.environment(&reference))
    }

    fn database_url(&self, reference: &str) -> CoreCall<String> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.database_url(&reference))
    }

    fn restart_environment(&self, reference: &str) -> CoreCall<SessionView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.restart(&reference, None))
    }

    fn stop_environment(&self, reference: &str) -> CoreCall<SessionView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.stop_environment(&reference, None))
    }

    fn start_environment(&self, reference: &str) -> CoreCall<SessionView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.start_environment(&reference, None))
    }

    fn restart_process(&self, reference: &str, process: &str) -> CoreCall<SessionView> {
        let (reference, process) = (reference.to_owned(), process.to_owned());
        on_core!(self, |core| core.restart(&reference, Some(&process)))
    }

    fn stop_process(&self, reference: &str, process: &str) -> CoreCall<SessionView> {
        let (reference, process) = (reference.to_owned(), process.to_owned());
        on_core!(self, |core| core
            .stop_environment(&reference, Some(&process)))
    }

    fn start_process(&self, reference: &str, process: &str) -> CoreCall<SessionView> {
        let (reference, process) = (reference.to_owned(), process.to_owned());
        on_core!(self, |core| core
            .start_environment(&reference, Some(&process)))
    }

    fn attach_logs(&self, reference: &str, process: &str) -> CoreCall<LogStream> {
        let (reference, process) = (reference.to_owned(), process.to_owned());
        let runtime = self.runtime.clone();
        let attached: CoreCall<api::LogStream> =
            on_core!(self, |core| core.attach_logs(&reference, Some(&process)));
        Box::pin(async move { Ok(log_stream_of(&runtime, attached.await?)) })
    }

    fn changes(&self, reference: &str, view: ChangesKindView) -> CoreCall<ChangesView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.changes(&reference, view))
    }

    fn file_diff(&self, reference: &str, view: ChangesKindView, path: &str) -> CoreCall<DiffView> {
        let (reference, path) = (reference.to_owned(), path.to_owned());
        on_core!(self, |core| core.file_diff(&reference, view, &path))
    }

    fn open_in_editor(&self, reference: &str, path: Option<&str>) -> CoreCall<EditorOpenedView> {
        let (reference, path) = (reference.to_owned(), path.map(str::to_owned));
        on_core!(self, |core| core
            .open_in_editor(&reference, path.as_deref()))
    }

    fn open_session(&self, reference: &str) -> CoreCall<BrowserOpenedView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.open_session(&reference))
    }

    fn open_main_checkout(&self, project: &str) -> CoreCall<BrowserOpenedView> {
        let project = project.to_owned();
        on_core!(self, |core| core.open_main_checkout(&project))
    }

    fn settings(&self) -> CoreCall<SettingsView> {
        on_core!(self, |core| core.settings())
    }

    fn browsers(&self) -> CoreCall<Vec<BrowserView>> {
        on_core!(self, |core| core.browsers())
    }

    fn editors(&self) -> CoreCall<Vec<EditorView>> {
        on_core!(self, |core| core.editors())
    }

    fn set_browser(&self, key: Option<&str>) -> CoreCall<SettingsView> {
        let key = key.map(str::to_owned);
        on_core!(self, |core| core.set_browser(key.as_deref()))
    }

    fn set_editor(&self, key: Option<&str>) -> CoreCall<SettingsView> {
        let key = key.map(str::to_owned);
        on_core!(self, |core| core.set_editor(key.as_deref()))
    }

    fn set_session_url_port(&self, port: u16) -> CoreCall<SettingsView> {
        on_core!(self, |core| core.set_session_url_port(port))
    }

    fn trust(&self) -> CoreCall<TrustView> {
        on_core!(self, |core| core.trust())
    }

    fn agents(&self) -> CoreCall<Vec<AgentView>> {
        on_core!(self, |core| core.agents())
    }

    fn add_agent(&self, agent: NewAgent) -> CoreCall<AgentView> {
        on_core!(self, |core| core.add_agent(agent))
    }

    fn edit_agent(&self, key: &str, edit: AgentEdit) -> CoreCall<AgentView> {
        let key = key.to_owned();
        on_core!(self, |core| core.edit_agent(&key, edit))
    }

    fn remove_agent(&self, key: &str) -> CoreCall<AgentView> {
        let key = key.to_owned();
        on_core!(self, |core| core.remove_agent(&key))
    }

    fn stage(&self, reference: &str, paths: Option<&[String]>) -> CoreCall<()> {
        let (reference, paths) = (reference.to_owned(), paths.map(<[String]>::to_vec));
        on_core!(self, |core| core.stage(&reference, paths.as_deref()))
    }

    fn unstage(&self, reference: &str, paths: Option<&[String]>) -> CoreCall<()> {
        let (reference, paths) = (reference.to_owned(), paths.map(<[String]>::to_vec));
        on_core!(self, |core| core.unstage(&reference, paths.as_deref()))
    }

    fn discard(&self, reference: &str, paths: &[String]) -> CoreCall<()> {
        let (reference, paths) = (reference.to_owned(), paths.to_vec());
        on_core!(self, |core| core.discard(&reference, &paths))
    }

    fn commit(&self, reference: &str, message: &str) -> CoreCall<CommittedView> {
        let (reference, message) = (reference.to_owned(), message.to_owned());
        on_core!(self, |core| core.commit(&reference, &message))
    }

    fn commit_and_push(&self, reference: &str, message: &str) -> CoreCall<CommittedView> {
        let (reference, message) = (reference.to_owned(), message.to_owned());
        on_core!(self, |core| core.commit_and_push(&reference, &message))
    }

    fn push(&self, reference: &str) -> CoreCall<PushedView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.push(&reference))
    }

    fn keep_check(&self, reference: &str) -> CoreCall<KeepCheckView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.keep_check(&reference))
    }

    fn keep_session(&self, reference: &str, choices: KeepChoices) -> CoreCall<KeepOutcomeView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.keep_session(&reference, &choices))
    }

    fn cut_losses(&self, reference: &str) -> CoreCall<LossesView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.cut_losses(&reference))
    }

    fn cut_session(&self, reference: &str, before_delete: BeforeDelete) -> CoreCall<CutView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.cut_session(&reference, before_delete))
    }

    fn ask_agent_to_rebase(&self, reference: &str) -> CoreCall<RebaseRequestView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.ask_agent_to_rebase(&reference))
    }

    fn pull_request(&self, reference: &str) -> CoreCall<PullRequestStatusView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.pull_request(&reference))
    }

    fn create_pull_request(
        &self,
        reference: &str,
        new: NewPullRequest,
    ) -> CoreCall<PullRequestStatusView> {
        let reference = reference.to_owned();
        on_core!(self, |core| core.create_pull_request(&reference, &new))
    }

    fn subscribe(&self) -> async_channel::Receiver<EventView> {
        let (sender, receiver) = async_channel::bounded(EVENT_BUFFER);
        let shared = Arc::clone(&self.shared);
        let forwarder = self.runtime.spawn(async move {
            let events = shared
                .host
                .read()
                .await
                .as_ref()
                .map(|host| host.core().subscribe());
            let Some(mut events) = events else { return };
            while let Some(event) = events.next().await {
                if sender.send(event).await.is_err() {
                    return;
                }
            }
        });
        self.shared
            .forwarders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(forwarder.abort_handle());
        receiver
    }

    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()>>> {
        let shared = Arc::clone(&self.shared);
        let task = self.runtime.spawn(async move {
            // Write-locked first, so the calls still running finish first.
            let mut host = shared.host.write().await;
            for forwarder in shared
                .forwarders
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .drain(..)
            {
                forwarder.abort();
            }
            if let Some(host) = host.take() {
                host.shutdown().await;
            }
        });
        Box::pin(async move {
            if let Err(error) = task.await {
                warn!(%error, "the Dailies host failed to shut down");
            }
        })
    }
}

/// The viewer `logs` as the main loop reads it: one task on the core's runtime forwards its
/// lines. Dropping the stream stops it, which drops `logs` and detaches.
fn log_stream_of(runtime: &Handle, mut logs: api::LogStream) -> LogStream {
    let (sender, lines) = async_channel::bounded(OUTPUT_BUFFER);
    let reader = runtime.spawn(async move {
        // The environment stopping ends it.
        while let Some(batch) = logs.next().await {
            let batch: Vec<LogLine> = batch.into_iter().map(LogLine::from).collect();
            if sender.send(batch).await.is_err() {
                return;
            }
        }
    });
    let reader = reader.abort_handle();
    LogStream::new(lines, move || reader.abort())
}

/// The viewer `terminal` as the main loop reads it: one task on the core's runtime forwards
/// its output, another writes what is typed and resizes it, in order. Dropping the stream
/// stops both, which drops `terminal` and detaches.
fn stream_of(runtime: &Handle, mut terminal: api::Terminal) -> TerminalStream {
    let (output, read) = async_channel::bounded(OUTPUT_BUFFER);
    let (typed, typing) = async_channel::bounded::<TerminalInput>(INPUT_BUFFER);
    let input = terminal.input();
    let reader = runtime.spawn(async move {
        // The exit ends it; the session's view says how the program exited.
        while let Some(TerminalOutputView::Bytes(bytes)) = terminal.next().await {
            if output.send(bytes).await.is_err() {
                return;
            }
        }
    });
    let writer = runtime.spawn(async move {
        while let Ok(next) = typing.recv().await {
            let written = match next {
                TerminalInput::Typed(bytes) => input.write(&bytes).await,
                TerminalInput::Resize { cols, rows } => input.resize(cols, rows),
            };
            // Once the program has exited, what is typed goes nowhere.
            if let Err(error) = written {
                debug!(%error, "could not write to a terminal");
            }
        }
    });
    let (reader, writer) = (reader.abort_handle(), writer.abort_handle());
    TerminalStream::new(read, typed, move || {
        reader.abort();
        writer.abort();
    })
}
