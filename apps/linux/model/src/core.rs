//! The core as the model reaches it: [`CoreApi`], which [`HostedCore`] implements for the
//! host this app runs and tests fake. Its calls run on the core's tokio runtime, so the
//! model awaits them on the GTK main loop without blocking it.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use dailies_core::api::{ApiError, Chain, ProjectChoices, SessionChoices};
use dailies_core::host::{Host, HostError, HostOptions};
use dailies_core::view_models::{
    AddedProjectView, EndedView, EventView, OverviewView, ProjectPreviewView, QuitView,
    SessionPreviewView, SessionView,
};
use tokio::runtime::Handle;
use tokio::sync::RwLock;
use tokio::task::AbortHandle;
use tracing::warn;

/// How many events wait for the main loop before the host's forwarder waits too. A burst
/// longer than that makes the core's own buffer drop the oldest, which a refresh covers.
const EVENT_BUFFER: usize = 256;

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
