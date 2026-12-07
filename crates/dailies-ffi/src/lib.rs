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
mod relay;
mod terminal_stream;

use std::future::Future;
use std::io;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use dailies_core::DailiesHome;
use dailies_core::clean_urls::CleanUrlsOptions;
use dailies_core::host::{DEFAULT_HTTP_PORT, Host, HostOptions, LoginShell};
use nix::sys::signal::{SigSet, SigmaskHow, pthread_sigmask};
use tokio::runtime::Runtime;
use tokio::sync::RwLock;
use tokio::task::AbortHandle;

pub use listener::{EventListener, Subscription};
pub use log_stream::{LogListener, LogStream};
pub use records::{
    ActiveSingleView, AddedProjectView, AgentEdit, AgentStateView, AgentView, BaseBranchView,
    BeforeDelete, BranchCheckView, BranchCommitView, BranchOutcome, BrowserOpenedView, BrowserView,
    CertificateAuthorityView, ChangedFileView, ChangesKind, ChangesView, CleanUrlsView,
    CleanupItemView, ColourFamily, CommitListingView, CommitView, CommittedView, ConfigFileView,
    CoreError, CutView, DatabaseEngine, DatabaseMode, DatabasePreviewView, DatabaseView,
    DiffLineKind, DiffLineView, DiffView, EditorOpenedView, EditorView, EndedView, EnvValueView,
    EnvValuesView, EnvironmentView, ErrorKind, EventView, FileKind, FileListingView, FindingView,
    HostError, HunkView, KeepCheckView, KeepChoices, KeepConflictView, KeepOutcomeView, KeptView,
    KnownAppView, LandingMode, LeftView, LogLineView, LogSource, LossView, LossesView,
    MainCheckoutView, MergePlace, NeedsInputView, NewAgent, NewPullRequest, OfferedOutcome,
    OverviewView, OwnedView, Port443View, PreconditionKind, PreconditionView, ProcessState,
    ProcessView, ProjectChoices, ProjectOverviewView, ProjectPreviewView, ProjectView,
    PromptArgumentView, PullRequestProposalView, PullRequestState, PullRequestStatusView,
    PullRequestView, PushView, PushedView, QuitView, RebaseRequestView, ReminderCommandView,
    ReminderView, ResumeArgumentView, RowStateView, SessionAgentView, SessionChoices,
    SessionOutcome, SessionPreviewView, SessionRowView, SessionStatus, SessionView, SettingsView,
    SetupStepOutcome, SetupStepView, SourcedStateView, SplitRowView, StagingState, StateSourceView,
    TerminalRunView, TrustOutcome,
};
pub use relay::run_clean_url_relay;
pub use terminal_stream::{TerminalKind, TerminalListener, TerminalStream};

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
    /// proxy on `proxy_port` (the session URL port setting when `None`, a free port when 0)
    /// and its HTTP redirect on `http_port` (the default when `None`, a free port when 0). With `login_shell`, the host runs every program with the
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
            proxy_port,
            http_port: http_port.unwrap_or(DEFAULT_HTTP_PORT),
            login_shell: login_shell.then(LoginShell::user),
            clean_urls: CleanUrlsOptions::system(),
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

    /// Every agent definition, built in first then custom in the order they were added,
    /// each with where its command was found: on the host's `PATH`, or in the folders
    /// agent installers use. Detection runs on every call, so listing again is a rescan.
    pub async fn agents(&self) -> Result<Vec<AgentView>, CoreError> {
        core_call!(self, |core| Ok(core
            .agents()
            .await?
            .into_iter()
            .map(AgentView::from)
            .collect()))
    }

    /// Adds a custom agent. The core checks it: its name must not be empty or another
    /// agent's, ignoring case, and the key it slugs to must be free. A command that isn't
    /// found is saved all the same.
    pub async fn add_agent(&self, agent: NewAgent) -> Result<AgentView, CoreError> {
        core_call!(self, |core| Ok(core.add_agent(agent.into()).await?.into()))
    }

    /// Changes the custom agent `key` names; its key stays. Built-in agents can't be
    /// edited.
    pub async fn edit_agent(&self, key: String, edit: AgentEdit) -> Result<AgentView, CoreError> {
        core_call!(self, |core| Ok(core
            .edit_agent(&key, edit.into())
            .await?
            .into()))
    }

    /// Removes the custom agent `key` names, and returns it. Built-in agents can't be
    /// removed.
    pub async fn remove_agent(&self, key: String) -> Result<AgentView, CoreError> {
        core_call!(self, |core| Ok(core.remove_agent(&key).await?.into()))
    }

    /// The settings: the browser, the editor, the session URL port and clean URLs.
    pub async fn settings(&self) -> Result<SettingsView, CoreError> {
        core_call!(self, |core| Ok(core.settings().await?.into()))
    }

    /// Every known browser in list order, with whether it is detected and chosen.
    /// Detection runs on every call.
    pub async fn browsers(&self) -> Result<Vec<BrowserView>, CoreError> {
        core_call!(self, |core| Ok(core
            .browsers()
            .await?
            .into_iter()
            .map(BrowserView::from)
            .collect()))
    }

    /// Every known editor in list order, with whether it is detected and chosen.
    /// Detection runs on every call.
    pub async fn editors(&self) -> Result<Vec<EditorView>, CoreError> {
        core_call!(self, |core| Ok(core
            .editors()
            .await?
            .into_iter()
            .map(EditorView::from)
            .collect()))
    }

    /// Sets the browser to the known browser `key` names, or to System default when it is
    /// `None`.
    pub async fn set_browser(&self, key: Option<String>) -> Result<SettingsView, CoreError> {
        core_call!(self, |core| Ok(core
            .set_browser(key.as_deref())
            .await?
            .into()))
    }

    /// Sets the editor to the known editor `key` names, or to First detected when it is
    /// `None`.
    pub async fn set_editor(&self, key: Option<String>) -> Result<SettingsView, CoreError> {
        core_call!(self, |core| Ok(core
            .set_editor(key.as_deref())
            .await?
            .into()))
    }

    /// Opens the session `session` (`<project>/<slug>`) names in the browser: a worktree
    /// session's session URL, or a single session's main checkout URL.
    pub async fn open_session(&self, session: String) -> Result<BrowserOpenedView, CoreError> {
        core_call!(self, |core| Ok(core.open_session(&session).await?.into()))
    }

    /// Opens the main checkout URL of `project` in the browser.
    pub async fn open_main_checkout(
        &self,
        project: String,
    ) -> Result<BrowserOpenedView, CoreError> {
        core_call!(self, |core| Ok(core
            .open_main_checkout(&project)
            .await?
            .into()))
    }

    /// Opens a checkout in the editor: the main checkout of the project `target` names
    /// (`<project>`), or the session's own checkout (`<project>/<slug>`); with `path`, a
    /// file or folder inside it, relative to its top folder.
    pub async fn open_in_editor(
        &self,
        target: String,
        path: Option<String>,
    ) -> Result<EditorOpenedView, CoreError> {
        core_call!(self, |core| Ok(core
            .open_in_editor(&target, path.as_deref())
            .await?
            .into()))
    }

    /// Sets the session URL port, which the proxy listens on from the next host start.
    pub async fn set_session_url_port(&self, port: u16) -> Result<SettingsView, CoreError> {
        core_call!(self, |core| Ok(core
            .set_session_url_port(port)
            .await?
            .into()))
    }

    /// Sets the port the clean URLs resolver answers on; refused while clean URLs are on.
    pub async fn set_resolver_port(&self, port: u16) -> Result<SettingsView, CoreError> {
        core_call!(self, |core| Ok(core.set_resolver_port(port).await?.into()))
    }

    /// Clean URLs as the setting says and the system is now.
    pub async fn clean_urls(&self) -> Result<CleanUrlsView, CoreError> {
        core_call!(self, |core| Ok(core.clean_urls().await?.into()))
    }

    /// The first part of turning clean URLs on: checks port 443, starts the resolver.
    pub async fn prepare_clean_urls(&self) -> Result<CleanUrlsView, CoreError> {
        core_call!(self, |core| Ok(core.prepare_clean_urls().await?.into()))
    }

    /// The last part of turning clean URLs on, once the app has done its part.
    pub async fn finish_clean_urls(&self) -> Result<CleanUrlsView, CoreError> {
        core_call!(self, |core| Ok(core.finish_clean_urls().await?.into()))
    }

    /// Gives up on turning clean URLs on, after the app's part failed or was cancelled.
    pub async fn cancel_clean_urls(&self) -> Result<CleanUrlsView, CoreError> {
        core_call!(self, |core| Ok(core.cancel_clean_urls().await?.into()))
    }

    /// The last part of turning clean URLs off, once the app has removed what it installed.
    pub async fn turn_off_clean_urls(&self) -> Result<CleanUrlsView, CoreError> {
        core_call!(self, |core| Ok(core.turn_off_clean_urls().await?.into()))
    }

    /// The certificate authority, and whether the system trusts it.
    pub async fn certificate_authority(&self) -> Result<CertificateAuthorityView, CoreError> {
        core_call!(self, |core| Ok(core.certificate_authority().await?.into()))
    }

    /// Makes the system trust the certificate authority, unless it already does.
    pub async fn trust(&self) -> Result<TrustOutcome, CoreError> {
        core_call!(self, |core| Ok(core.trust().await?.into()))
    }

    /// Stops the system trusting the certificate authority.
    pub async fn untrust(&self) -> Result<TrustOutcome, CoreError> {
        core_call!(self, |core| Ok(core.untrust().await?.into()))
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

    /// Removes `project` from Dailies, leaving its main checkout untouched. Refused while it
    /// has any session.
    pub async fn remove_project(&self, project: String) -> Result<ProjectView, CoreError> {
        core_call!(self, |core| Ok(core.remove_project(&project).await?.into()))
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

    /// Starts the agent of `session` (`<project>/<slug>`), resuming its conversation once
    /// it has launched before.
    pub async fn start_agent(&self, session: String) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core.start_agent(&session).await?.into()))
    }

    /// Starts the agent of `session` in a new conversation, which becomes its current one.
    /// Refused while the agent runs.
    pub async fn start_new_conversation(&self, session: String) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core
            .start_new_conversation(&session)
            .await?
            .into()))
    }

    /// Stops the agent of `session`, leaving its environment running.
    pub async fn stop_agent(&self, session: String) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core.stop_agent(&session).await?.into()))
    }

    /// Starts the session shell of `session` in its checkout, unless it runs already.
    pub async fn start_shell(&self, session: String) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core.start_shell(&session).await?.into()))
    }

    /// Ends the session shell of `session`, if it runs, and starts a fresh one.
    pub async fn new_shell(&self, session: String) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core.new_shell(&session).await?.into()))
    }

    /// Ends the session shell of `session`, if it runs; its output stays.
    pub async fn end_shell(&self, session: String) -> Result<SessionView, CoreError> {
        core_call!(self, |core| Ok(core.end_shell(&session).await?.into()))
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

    /// Commits as `commit` does, then pushes as `push` does. A push that fails after the
    /// commit went in is the view's `push_failure`, not an error.
    pub async fn commit_and_push(
        &self,
        session: String,
        message: String,
    ) -> Result<CommittedView, CoreError> {
        core_call!(self, |core| Ok(core
            .commit_and_push(&session, &message)
            .await?
            .into()))
    }

    /// Pushes the branch of `session` (RV-8): to its upstream remote, else the only remote,
    /// else `origin`, setting an upstream when it has none. A push the remote rejects fails
    /// with git's own output; Dailies never forces and never fetches.
    pub async fn push(&self, session: String) -> Result<PushedView, CoreError> {
        core_call!(self, |core| Ok(core.push(&session).await?.into()))
    }

    /// The pull request of the worktree session `session` (RV-5), read from the code host
    /// of its branch's remote now, through `gh` or `glab`. In a merge project no code host
    /// is asked.
    pub async fn pull_request(&self, session: String) -> Result<PullRequestStatusView, CoreError> {
        core_call!(self, |core| Ok(core.pull_request(&session).await?.into()))
    }

    /// Creates the pull request of the worktree session `session` (RV-5) against its base
    /// branch, pushing its branch first when it needs to.
    pub async fn create_pull_request(
        &self,
        session: String,
        new: NewPullRequest,
    ) -> Result<PullRequestStatusView, CoreError> {
        core_call!(self, |core| Ok(core
            .create_pull_request(&session, &new.into())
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

    /// Attaches `listener` to the terminal `kind` of `session`, its agent's or its session
    /// shell's: it gets the output kept so far, then the live output, then its program's
    /// exit.
    pub async fn attach_terminal(
        &self,
        session: String,
        kind: TerminalKind,
        listener: Arc<dyn TerminalListener>,
    ) -> Result<Arc<TerminalStream>, CoreError> {
        let shared = Arc::clone(&self.shared);
        let stream = core_call!(self, |core| {
            let stream = terminal_stream::forward(
                core.attach_terminal(&session, kind.into()).await?,
                listener,
            );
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
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::ExitStatusExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::mpsc;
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

    /// Writes an executable script `name` holding `body` to `folder`, and returns its path.
    fn script(folder: &Path, name: &str, body: &str) -> PathBuf {
        let path = folder.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// Runs git in `repo` without the user's or system's config.
    fn git(repo: &Path, args: &[&str]) {
        let status = Command::new("git")
            .current_dir(repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", "user.name=Dailies Tests"])
            .args(["-c", "user.email=tests@dailies.invalid"])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    }

    /// Sends what a terminal listener receives down a channel: output, or `Err` with the
    /// exit code.
    struct ForwardTerminal(mpsc::Sender<Result<Vec<u8>, Option<i32>>>);

    impl TerminalListener for ForwardTerminal {
        fn on_output(&self, bytes: Vec<u8>) {
            let _ = self.0.send(Ok(bytes));
        }

        fn on_exit(&self, code: Option<i32>) {
            let _ = self.0.send(Err(code));
        }
    }

    /// The output `received` holds once it has `wanted`, for up to ten seconds.
    fn receive_until(
        received: &mpsc::Receiver<Result<Vec<u8>, Option<i32>>>,
        wanted: &str,
    ) -> String {
        let mut output = Vec::new();
        while !String::from_utf8_lossy(&output).contains(wanted) {
            match received.recv_timeout(Duration::from_secs(10)).unwrap() {
                Ok(bytes) => output.extend(bytes),
                Err(code) => panic!("exited ({code:?}) before {wanted:?}"),
            }
        }
        String::from_utf8_lossy(&output).into_owned()
    }

    /// The exit code `received` gets, after any output, within ten seconds.
    fn receive_exit(received: &mpsc::Receiver<Result<Vec<u8>, Option<i32>>>) -> Option<i32> {
        loop {
            if let Err(code) = received.recv_timeout(Duration::from_secs(10)).unwrap() {
                return code;
            }
        }
    }

    /// The host is started here rather than through [`DailiesHost::start`], whose login
    /// shell is the user's: this one's sets `$SHELL` to a fake shell.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_terminal_listener_receives_the_session_shells_output_and_its_exit() {
        let dir = TempDir::new().unwrap();
        let shell = script(
            dir.path(),
            "fake-shell",
            "printf 'hello from %s\\n' \"$1\"\nread line\nexit 5\n",
        );
        let login = script(
            dir.path(),
            "login-shell",
            &format!(
                "export SHELL='{}'\nshift\nexec /bin/sh \"$@\"\n",
                shell.display()
            ),
        );
        let repo = dir.path().join("worker");
        fs::create_dir_all(&repo).unwrap();
        fs::write(
            repo.join(".dailies.toml"),
            "[processes]\nworker = \"exec sleep 60\"\n",
        )
        .unwrap();
        git(&repo, &["init", "--quiet", "--initial-branch=main"]);
        git(&repo, &["add", "--all"]);
        git(&repo, &["commit", "--quiet", "--message", "initial commit"]);
        let options = HostOptions {
            home: Some(DailiesHome::new(dir.path().join("home"))),
            proxy_port: Some(0),
            http_port: 0,
            login_shell: Some(LoginShell::new(login)),
            clean_urls: CleanUrlsOptions {
                https_port: 0,
                resolver_port: Some(0),
                home_pointer: std::env::temp_dir().join("dailies-test-clean-urls-home"),
                ..CleanUrlsOptions::system()
            },
        };
        let started = on_runtime(Host::start(options)).await.unwrap().unwrap();
        let host = DailiesHost {
            shared: Arc::new(Shared {
                host: RwLock::new(Some(started)),
                listeners: Mutex::default(),
            }),
        };
        let core = host.core();
        core.add_project(repo.display().to_string(), ProjectChoices::default())
            .await
            .unwrap();
        core.create_session(
            "worker".to_owned(),
            "feat-x".to_owned(),
            SessionChoices::default(),
        )
        .await
        .unwrap();
        core.start_shell("worker/feat-x".to_owned()).await.unwrap();
        let (sender, received) = mpsc::channel();

        let terminal = core
            .attach_terminal(
                "worker/feat-x".to_owned(),
                TerminalKind::Shell,
                Arc::new(ForwardTerminal(sender)),
            )
            .await
            .unwrap();

        let (received, output) = tokio::task::spawn_blocking(move || {
            let output = receive_until(&received, "hello from -l");
            (received, output)
        })
        .await
        .unwrap();
        assert!(output.contains("hello from -l"), "{output}");
        terminal.resize(100, 30).unwrap();
        terminal.write(b"bye\r".to_vec()).await.unwrap();
        let exit = tokio::task::spawn_blocking(move || receive_exit(&received))
            .await
            .unwrap();
        assert_eq!(exit, Some(5));
        terminal.detach();
        host.shutdown().await.unwrap();
    }
}
