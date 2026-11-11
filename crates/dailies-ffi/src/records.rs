//! The view models and errors the exports return, as `UniFFI` records, enums and errors.
//! They mirror `dailies-core`'s field for field; paths cross as strings.

use std::fmt::Display;

use dailies_core::api::Chain;
use dailies_core::{api, host, view_models};

/// Why the host couldn't start or shut down.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum HostError {
    /// Another host, `dailies serve` or another copy of the app, holds the host lock.
    #[error("{message}")]
    AlreadyRunning { pid: Option<u32>, message: String },
    #[error("{message}")]
    Failed { message: String },
}

impl HostError {
    /// Pass a [`Chain`] for an error with sources, so they aren't lost.
    pub(crate) fn failed(error: &impl Display) -> Self {
        Self::Failed {
            message: error.to_string(),
        }
    }
}

impl From<host::HostError> for HostError {
    fn from(error: host::HostError) -> Self {
        let message = Chain(&error).to_string();
        match error {
            host::HostError::AlreadyRunning { pid } => Self::AlreadyRunning { pid, message },
            host::HostError::NoHome(_)
            | host::HostError::Home { .. }
            | host::HostError::Store(_)
            | host::HostError::CertificateAuthority(_)
            | host::HostError::Prepare(_)
            | host::HostError::Bind { .. }
            | host::HostError::Runtime(_)
            | host::HostError::Signal(_) => Self::Failed { message },
        }
    }
}

/// Why a core call failed: the core's `ApiError`.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreError {
    #[error("{message}")]
    Api { kind: ErrorKind, message: String },
}

impl CoreError {
    /// The host was shut down, so its core can't answer.
    pub(crate) fn stopped() -> Self {
        Self::Api {
            kind: ErrorKind::Failed,
            message: "the Dailies host has stopped".to_owned(),
        }
    }

    /// Pass a [`Chain`] for an error with sources, so they aren't lost.
    pub(crate) fn failed(error: &impl Display) -> Self {
        Self::Api {
            kind: ErrorKind::Failed,
            message: error.to_string(),
        }
    }
}

impl From<api::ApiError> for CoreError {
    fn from(error: api::ApiError) -> Self {
        Self::Api {
            kind: error.kind.into(),
            message: error.message,
        }
    }
}

/// What kind of failure a [`CoreError`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ErrorKind {
    NotFound,
    Conflict,
    Invalid,
    Unauthorized,
    Failed,
    HookFailed,
}

impl From<api::ErrorKind> for ErrorKind {
    fn from(kind: api::ErrorKind) -> Self {
        match kind {
            api::ErrorKind::NotFound => Self::NotFound,
            api::ErrorKind::Conflict => Self::Conflict,
            api::ErrorKind::Invalid => Self::Invalid,
            api::ErrorKind::Unauthorized => Self::Unauthorized,
            api::ErrorKind::Failed => Self::Failed,
            api::ErrorKind::HookFailed => Self::HookFailed,
        }
    }
}

/// A worktree session.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SessionView {
    pub project: String,
    pub slug: String,
    pub branch: String,
    pub base_branch: String,
    pub worktree: String,
    pub status: SessionStatus,
    pub problem: Option<String>,
    pub url: Option<String>,
    pub processes: Vec<ProcessView>,
    pub owned: Vec<OwnedView>,
    pub agent: Option<SessionAgentView>,
}

impl From<view_models::SessionView> for SessionView {
    fn from(view: view_models::SessionView) -> Self {
        Self {
            project: view.project,
            slug: view.slug,
            branch: view.branch,
            base_branch: view.base_branch,
            worktree: view.worktree.display().to_string(),
            status: view.status.into(),
            problem: view.problem,
            url: view.url,
            processes: view.processes.into_iter().map(Into::into).collect(),
            owned: view.owned.into_iter().map(Into::into).collect(),
            agent: view.agent.map(Into::into),
        }
    }
}

/// A session's agent.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SessionAgentView {
    pub key: String,
    pub name: String,
    pub run: AgentRunView,
    pub state: Option<SourcedStateView>,
}

impl From<view_models::SessionAgentView> for SessionAgentView {
    fn from(view: view_models::SessionAgentView) -> Self {
        Self {
            key: view.key,
            name: view.name,
            run: view.run.into(),
            state: view.state.map(Into::into),
        }
    }
}

/// An agent state with how it is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct SourcedStateView {
    pub state: AgentStateView,
    pub source: StateSourceView,
}

impl From<view_models::SourcedStateView> for SourcedStateView {
    fn from(view: view_models::SourcedStateView) -> Self {
        Self {
            state: view.state.into(),
            source: view.source.into(),
        }
    }
}

/// What a session's agent is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AgentStateView {
    Working,
    NeedsInput,
    Done,
    Error,
}

impl From<view_models::AgentStateView> for AgentStateView {
    fn from(view: view_models::AgentStateView) -> Self {
        use view_models::AgentStateView as Core;
        match view {
            Core::Working => Self::Working,
            Core::NeedsInput => Self::NeedsInput,
            Core::Done => Self::Done,
            Core::Error => Self::Error,
        }
    }
}

/// How an agent state is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum StateSourceView {
    Hooks,
    Guess,
}

impl From<view_models::StateSourceView> for StateSourceView {
    fn from(view: view_models::StateSourceView) -> Self {
        use view_models::StateSourceView as Core;
        match view {
            Core::Hooks => Self::Hooks,
            Core::Guess => Self::Guess,
        }
    }
}

/// Whether a session's agent runs.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AgentRunView {
    NotStarted,
    Running { pid: u32 },
    Exited { code: Option<i32>, status: String },
}

impl From<view_models::AgentRunView> for AgentRunView {
    fn from(view: view_models::AgentRunView) -> Self {
        use view_models::AgentRunView as Core;
        match view {
            Core::NotStarted => Self::NotStarted,
            Core::Running { pid } => Self::Running { pid },
            Core::Exited { code, status } => Self::Exited { code, status },
        }
    }
}

/// What quitting the host stops.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QuitView {
    pub sessions: Vec<SessionView>,
}

impl From<view_models::QuitView> for QuitView {
    fn from(view: view_models::QuitView) -> Self {
        Self {
            sessions: view.sessions.into_iter().map(Into::into).collect(),
        }
    }
}

/// Where a session is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SessionStatus {
    Creating,
    Running,
    Crashing,
    NoProcesses,
    Stopped,
    Broken,
    Failed,
}

impl From<view_models::SessionStatus> for SessionStatus {
    fn from(status: view_models::SessionStatus) -> Self {
        use view_models::SessionStatus as Core;
        match status {
            Core::Creating => Self::Creating,
            Core::Running => Self::Running,
            Core::Crashing => Self::Crashing,
            Core::NoProcesses => Self::NoProcesses,
            Core::Stopped => Self::Stopped,
            Core::Broken => Self::Broken,
            Core::Failed => Self::Failed,
        }
    }
}

/// One of a session's processes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProcessView {
    pub name: String,
    pub port: u16,
    pub running: bool,
    pub pid: Option<u32>,
}

impl From<view_models::ProcessView> for ProcessView {
    fn from(view: view_models::ProcessView) -> Self {
        Self {
            name: view.name,
            port: view.port,
            running: view.running,
            pid: view.pid,
        }
    }
}

/// Something Dailies created for a session.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OwnedView {
    pub kind: String,
    pub name: String,
}

impl From<view_models::OwnedView> for OwnedView {
    fn from(view: view_models::OwnedView) -> Self {
        Self {
            kind: view.kind,
            name: view.name,
        }
    }
}

/// A project.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProjectView {
    pub name: String,
    pub path: String,
}

impl From<view_models::ProjectView> for ProjectView {
    fn from(view: view_models::ProjectView) -> Self {
        Self {
            name: view.name,
            path: view.path.display().to_string(),
        }
    }
}

/// Something that happened in the host.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum EventView {
    ProjectAdded {
        project: String,
    },
    MainCheckoutUrlChanged {
        project: String,
        url: Option<String>,
    },
    SessionCreated {
        session: String,
    },
    SessionStatusChanged {
        session: String,
        status: SessionStatus,
    },
    SessionCut {
        session: String,
    },
    ProcessStarted {
        session: String,
        process: String,
        pid: u32,
    },
    ProcessCrashed {
        session: String,
        process: String,
        status: String,
        crashes: u32,
        restart_in_ms: u64,
    },
    ProcessGaveUp {
        session: String,
        process: String,
        status: String,
    },
    ProcessStopped {
        session: String,
        process: String,
        status: String,
    },
    AgentStarted {
        session: String,
        pid: u32,
    },
    AgentExited {
        session: String,
        code: Option<i32>,
        status: String,
    },
    AgentStateChanged {
        session: String,
        state: Option<SourcedStateView>,
    },
}

impl From<view_models::EventView> for EventView {
    fn from(event: view_models::EventView) -> Self {
        use view_models::EventView as Core;
        match event {
            Core::ProjectAdded { project } => Self::ProjectAdded { project },
            Core::MainCheckoutUrlChanged { project, url } => {
                Self::MainCheckoutUrlChanged { project, url }
            }
            Core::SessionCreated { session } => Self::SessionCreated { session },
            Core::SessionStatusChanged { session, status } => Self::SessionStatusChanged {
                session,
                status: status.into(),
            },
            Core::SessionCut { session } => Self::SessionCut { session },
            Core::ProcessStarted {
                session,
                process,
                pid,
            } => Self::ProcessStarted {
                session,
                process,
                pid,
            },
            Core::ProcessCrashed {
                session,
                process,
                status,
                crashes,
                restart_in_ms,
            } => Self::ProcessCrashed {
                session,
                process,
                status,
                crashes,
                restart_in_ms,
            },
            Core::ProcessGaveUp {
                session,
                process,
                status,
            } => Self::ProcessGaveUp {
                session,
                process,
                status,
            },
            Core::ProcessStopped {
                session,
                process,
                status,
            } => Self::ProcessStopped {
                session,
                process,
                status,
            },
            Core::AgentStarted { session, pid } => Self::AgentStarted { session, pid },
            Core::AgentExited {
                session,
                code,
                status,
            } => Self::AgentExited {
                session,
                code,
                status,
            },
            Core::AgentStateChanged { session, state } => Self::AgentStateChanged {
                session,
                state: state.map(Into::into),
            },
        }
    }
}
