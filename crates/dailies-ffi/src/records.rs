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
    SingleSessionActive,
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
            api::ErrorKind::SingleSessionActive => Self::SingleSessionActive,
        }
    }
}

/// A session: a worktree session, or a single session whose agent works in the main
/// checkout, which has no base branch, worktree, status, URL, processes or owned resources.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SessionView {
    pub project: String,
    pub slug: String,
    /// A worktree session's branch, or a single session's `<agent> on <branch>`.
    pub name: String,
    pub mode: SessionMode,
    pub branch: String,
    pub base_branch: Option<String>,
    pub worktree: Option<String>,
    /// A single session's main checkout.
    pub main_checkout: Option<String>,
    pub status: Option<SessionStatus>,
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
            name: view.name,
            mode: view.mode.into(),
            branch: view.branch,
            base_branch: view.base_branch,
            worktree: view.worktree.map(|path| path.display().to_string()),
            main_checkout: view.main_checkout.map(|path| path.display().to_string()),
            status: view.status.map(Into::into),
            problem: view.problem,
            url: view.url,
            processes: view.processes.into_iter().map(Into::into).collect(),
            owned: view.owned.into_iter().map(Into::into).collect(),
            agent: view.agent.map(Into::into),
        }
    }
}

/// The two kinds of session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SessionMode {
    Worktree,
    Single,
}

impl From<view_models::SessionModeView> for SessionMode {
    fn from(mode: view_models::SessionModeView) -> Self {
        match mode {
            view_models::SessionModeView::Worktree => Self::Worktree,
            view_models::SessionModeView::Single => Self::Single,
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
    pub main_checkout_url: Option<String>,
}

impl From<view_models::ProjectView> for ProjectView {
    fn from(view: view_models::ProjectView) -> Self {
        Self {
            name: view.name,
            path: view.path.display().to_string(),
            main_checkout_url: view.main_checkout_url,
        }
    }
}

/// What the user chose when adding a project; each is optional.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct ProjectChoices {
    /// The project's name; a taken name is refused, never suffixed.
    pub name: Option<String>,
    /// `laravel`, or none.
    pub stack: Option<String>,
    /// `worktree` (the default) or `single`.
    pub default_mode: Option<String>,
    /// The main checkout URL.
    pub url: Option<String>,
}

impl From<ProjectChoices> for api::ProjectChoices {
    fn from(choices: ProjectChoices) -> Self {
        Self {
            name: choices.name,
            stack: choices.stack,
            default_mode: choices.default_mode,
            url: choices.url,
        }
    }
}

/// A project just added.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AddedProjectView {
    pub project: ProjectView,
    /// The `.dailies.toml` Dailies wrote, if it wrote one.
    pub written_file: Option<String>,
    /// Why new worktree sessions won't read the config: it isn't committed.
    pub note: Option<String>,
}

impl From<view_models::AddedProjectView> for AddedProjectView {
    fn from(view: view_models::AddedProjectView) -> Self {
        Self {
            project: view.project.into(),
            written_file: view.written_file.map(|file| file.display().to_string()),
            note: view.note,
        }
    }
}

/// A project preview: what adding a folder as a project would do.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProjectPreviewView {
    pub path: String,
    pub folder_problem: Option<String>,
    pub suggested_name: Option<String>,
    pub name_problem: Option<String>,
    pub suggested_stack: Option<String>,
    pub config_file: Option<ConfigFileView>,
    pub effective_config: Option<String>,
    pub config_problem: Option<String>,
}

impl From<view_models::ProjectPreviewView> for ProjectPreviewView {
    fn from(view: view_models::ProjectPreviewView) -> Self {
        Self {
            path: view.path.display().to_string(),
            folder_problem: view.folder_problem,
            suggested_name: view.suggested_name,
            name_problem: view.name_problem,
            suggested_stack: view.suggested_stack,
            config_file: view.config_file.map(ConfigFileView::from),
            effective_config: view.effective_config,
            config_problem: view.config_problem,
        }
    }
}

/// A project preview's `.dailies.toml`: the repository's own, or the draft.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ConfigFileView {
    pub text: String,
    /// The repository has it, so the preset and mode choices are ignored.
    pub is_existing: bool,
    /// Adding the project writes it.
    pub is_written: bool,
}

impl From<view_models::ConfigFileView> for ConfigFileView {
    fn from(view: view_models::ConfigFileView) -> Self {
        Self {
            is_written: view.is_written(),
            text: view.text,
            is_existing: view.is_existing,
        }
    }
}

/// Every project with its main checkout and sessions, and the sessions needing input.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OverviewView {
    pub projects: Vec<ProjectOverviewView>,
    pub needing_input: Vec<NeedsInputView>,
}

impl From<view_models::OverviewView> for OverviewView {
    fn from(view: view_models::OverviewView) -> Self {
        Self {
            projects: view.projects.into_iter().map(Into::into).collect(),
            needing_input: view.needing_input.into_iter().map(Into::into).collect(),
        }
    }
}

/// A project, with its main checkout and its sessions.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProjectOverviewView {
    pub name: String,
    pub preset: Option<String>,
    pub main_checkout: MainCheckoutView,
    pub sessions: Vec<SessionRowView>,
}

impl From<view_models::ProjectOverviewView> for ProjectOverviewView {
    fn from(view: view_models::ProjectOverviewView) -> Self {
        Self {
            name: view.name,
            preset: view.preset,
            main_checkout: view.main_checkout.into(),
            sessions: view.sessions.into_iter().map(Into::into).collect(),
        }
    }
}

/// A project's main checkout.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MainCheckoutView {
    pub path: String,
    pub branch: Option<String>,
    pub problem: Option<String>,
    pub url: Option<String>,
    pub label: String,
}

impl From<view_models::MainCheckoutView> for MainCheckoutView {
    fn from(view: view_models::MainCheckoutView) -> Self {
        Self {
            path: view.path.display().to_string(),
            branch: view.branch,
            problem: view.problem,
            url: view.url,
            label: view.label,
        }
    }
}

/// One session, as a row.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SessionRowView {
    pub session: String,
    pub name: String,
    pub mode: String,
    pub agent: String,
    /// What the row says under its name: the agent, and `· in the main checkout` for a
    /// single session.
    pub detail: String,
    pub url: Option<String>,
    pub state: RowStateView,
}

impl From<view_models::SessionRowView> for SessionRowView {
    fn from(view: view_models::SessionRowView) -> Self {
        Self {
            session: view.session,
            name: view.name,
            mode: view.mode,
            agent: view.agent,
            detail: view.detail,
            url: view.url,
            state: view.state.into(),
        }
    }
}

/// What a session row says about where the session is, and in which colour.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RowStateView {
    pub label: String,
    pub colour: ColourFamily,
    pub guess: bool,
}

impl From<view_models::RowStateView> for RowStateView {
    fn from(view: view_models::RowStateView) -> Self {
        Self {
            label: view.label,
            colour: view.colour.into(),
            guess: view.guess,
        }
    }
}

/// The colour a row state shows in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ColourFamily {
    Red,
    Amber,
    Green,
    Blue,
    Grey,
}

impl From<view_models::ColourFamily> for ColourFamily {
    fn from(colour: view_models::ColourFamily) -> Self {
        use view_models::ColourFamily as Core;
        match colour {
            Core::Red => Self::Red,
            Core::Amber => Self::Amber,
            Core::Green => Self::Green,
            Core::Blue => Self::Blue,
            Core::Grey => Self::Grey,
        }
    }
}

/// A session whose agent waits for the user.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NeedsInputView {
    pub session: String,
    pub project: String,
    pub name: String,
    pub agent: String,
    pub guess: bool,
    pub message: String,
}

impl From<view_models::NeedsInputView> for NeedsInputView {
    fn from(view: view_models::NeedsInputView) -> Self {
        Self {
            session: view.session,
            project: view.project,
            name: view.name,
            agent: view.agent,
            guess: view.guess,
            message: view.message,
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
    SessionEnded {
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
            Core::SessionEnded { session } => Self::SessionEnded { session },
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
