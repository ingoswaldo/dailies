//! The view models and errors the exports return, as `UniFFI` records, enums and errors.
//! They mirror `dailies-core`'s field for field; paths cross as strings.

mod cut;
mod keep;
mod pull_request;
mod review;
mod settings;

use std::fmt::Display;

use dailies_core::api::Chain;
use dailies_core::{api, host, view_models};

pub use cut::*;
pub use keep::*;
pub use pull_request::*;
pub use review::*;
pub use settings::*;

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
    /// The session shell (TN-1): not started in this host run, running, or exited.
    pub shell: TerminalRunView,
    /// Keep merged it, but couldn't remove all it chose to: keeping it again only cleans up.
    pub is_merged: bool,
    /// The session outcomes it offers now, in the order its screen shows them.
    pub outcomes: Vec<OfferedOutcome>,
    /// A worktree session's pull request, as its code host last said.
    pub pull_request: Option<PullRequestView>,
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
            shell: view.shell.into(),
            is_merged: view.is_merged,
            outcomes: view.outcomes.into_iter().map(Into::into).collect(),
            pull_request: view.pull_request.map(Into::into),
        }
    }
}

/// A session outcome a session offers, and whether it can be chosen now.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OfferedOutcome {
    pub outcome: SessionOutcome,
    /// Why it is offered but can't be chosen yet; `None` when it can.
    pub disabled: Option<String>,
}

impl From<view_models::OfferedOutcomeView> for OfferedOutcome {
    fn from(view: view_models::OfferedOutcomeView) -> Self {
        Self {
            outcome: view.outcome.into(),
            disabled: view.disabled,
        }
    }
}

/// What the user can choose for a session: a session outcome, or Start, which brings a
/// stopped worktree session's environment back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SessionOutcome {
    Keep,
    Stop,
    Start,
    Cut,
    End,
}

impl From<view_models::SessionOutcomeView> for SessionOutcome {
    fn from(view: view_models::SessionOutcomeView) -> Self {
        use view_models::SessionOutcomeView as Core;
        match view {
            Core::Keep => Self::Keep,
            Core::Stop => Self::Stop,
            Core::Start => Self::Start,
            Core::Cut => Self::Cut,
            Core::End => Self::End,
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
    pub run: TerminalRunView,
    pub state: Option<SourcedStateView>,
    /// Starting it resumes its conversation: it has launched before, and its agent
    /// definition says how.
    pub resumes: bool,
    /// Start new conversation can be chosen: it has launched before and isn't running.
    pub can_start_new_conversation: bool,
}

impl From<view_models::SessionAgentView> for SessionAgentView {
    fn from(view: view_models::SessionAgentView) -> Self {
        Self {
            key: view.key,
            name: view.name,
            run: view.run.into(),
            state: view.state.map(Into::into),
            resumes: view.resumes,
            can_start_new_conversation: view.can_start_new_conversation,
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

/// Whether the program in one of a session's terminals runs: its agent, or its session
/// shell.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum TerminalRunView {
    NotStarted,
    Running { pid: u32 },
    Exited { code: Option<i32>, status: String },
}

impl From<view_models::TerminalRunView> for TerminalRunView {
    fn from(view: view_models::TerminalRunView) -> Self {
        use view_models::TerminalRunView as Core;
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
    /// What it runs, with its placeholders filled in; `None` while its environment is down.
    pub command: Option<String>,
    pub state: ProcessState,
    pub pid: Option<u32>,
}

impl From<view_models::ProcessView> for ProcessView {
    fn from(view: view_models::ProcessView) -> Self {
        Self {
            name: view.name,
            port: view.port,
            command: view.command,
            state: view.state.into(),
            pid: view.pid,
        }
    }
}

/// Where one process of an environment is.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ProcessState {
    Running,
    /// It crashed, and starts again on its own in `restart_in_ms`.
    Crashed {
        status: String,
        crashes: u32,
        restart_in_ms: u64,
        last_line: Option<String>,
    },
    /// Its command wasn't found, so it stays down until it is started.
    GaveUp {
        status: String,
        last_line: Option<String>,
    },
    /// Stopped by the user, or because its environment is down.
    Stopped,
}

impl From<view_models::ProcessStateView> for ProcessState {
    fn from(state: view_models::ProcessStateView) -> Self {
        use view_models::ProcessStateView as Core;
        match state {
            Core::Running => Self::Running,
            Core::Crashed {
                status,
                crashes,
                restart_in_ms,
                last_line,
            } => Self::Crashed {
                status,
                crashes,
                restart_in_ms,
                last_line,
            },
            Core::GaveUp { status, last_line } => Self::GaveUp { status, last_line },
            Core::Stopped => Self::Stopped,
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
    /// What the folder showed, in order: stack, database, processes, dependencies; only
    /// what was found. Empty with a folder or config problem.
    pub findings: Vec<FindingView>,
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
            findings: view.findings.into_iter().map(Into::into).collect(),
        }
    }
}

/// One thing a project preview found in the folder, and the evidence for it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FindingView {
    /// Such as `Laravel 13` or `MySQL on Sail`.
    pub label: String,
    /// One line naming what showed it, such as `.env DB_HOST=mysql → 127.0.0.1:3306`.
    pub evidence: String,
}

impl From<view_models::FindingView> for FindingView {
    fn from(view: view_models::FindingView) -> Self {
        Self {
            label: view.label,
            evidence: view.evidence,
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
    /// The database chip, such as `MySQL on Sail`; `None` when it can't be read.
    pub database: Option<String>,
    /// The process source chip, such as `php artisan dev`; `None` without one.
    pub process_source: Option<String>,
    pub main_checkout: MainCheckoutView,
    pub sessions: Vec<SessionRowView>,
}

impl From<view_models::ProjectOverviewView> for ProjectOverviewView {
    fn from(view: view_models::ProjectOverviewView) -> Self {
        Self {
            name: view.name,
            preset: view.preset,
            database: view.database,
            process_source: view.process_source,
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
    /// Its pull request is merged, as the code host last said: ready to Keep.
    pub is_pull_request_merged: bool,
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
            is_pull_request_merged: view.is_pull_request_merged,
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
    ProjectRemoved {
        project: String,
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
    SessionKept {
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
    ShellStarted {
        session: String,
        pid: u32,
    },
    ShellExited {
        session: String,
        code: Option<i32>,
        status: String,
    },
    SetupStepStarted {
        session: String,
        position: u32,
        label: String,
        detail: String,
    },
    SetupStepFinished {
        session: String,
        position: u32,
        label: String,
        detail: String,
        took_ms: u64,
    },
    SetupStepFailed {
        session: String,
        position: u32,
        label: String,
        error: String,
    },
    /// Files in the checkout of `session` changed and settled; its views now list this
    /// many files.
    ChangesUpdated {
        session: String,
        uncommitted: u32,
        branch: Option<u32>,
    },
}

impl From<view_models::EventView> for EventView {
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per event, each a field-for-field copy"
    )]
    fn from(event: view_models::EventView) -> Self {
        use view_models::EventView as Core;
        match event {
            Core::ProjectAdded { project } => Self::ProjectAdded { project },
            Core::MainCheckoutUrlChanged { project, url } => {
                Self::MainCheckoutUrlChanged { project, url }
            }
            Core::ProjectRemoved { project } => Self::ProjectRemoved { project },
            Core::SessionCreated { session } => Self::SessionCreated { session },
            Core::SessionStatusChanged { session, status } => Self::SessionStatusChanged {
                session,
                status: status.into(),
            },
            Core::SessionCut { session } => Self::SessionCut { session },
            Core::SessionKept { session } => Self::SessionKept { session },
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
            Core::ShellStarted { session, pid } => Self::ShellStarted { session, pid },
            Core::ShellExited {
                session,
                code,
                status,
            } => Self::ShellExited {
                session,
                code,
                status,
            },
            Core::SetupStepStarted {
                session,
                position,
                label,
                detail,
            } => Self::SetupStepStarted {
                session,
                position,
                label,
                detail,
            },
            Core::SetupStepFinished {
                session,
                position,
                label,
                detail,
                took_ms,
            } => Self::SetupStepFinished {
                session,
                position,
                label,
                detail,
                took_ms,
            },
            Core::SetupStepFailed {
                session,
                position,
                label,
                error,
            } => Self::SetupStepFailed {
                session,
                position,
                label,
                error,
            },
            Core::ChangesUpdated {
                session,
                uncommitted,
                branch,
            } => Self::ChangesUpdated {
                session,
                uncommitted,
                branch,
            },
        }
    }
}

/// What the user chose for a new worktree session; each is optional.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct SessionChoices {
    /// The key of the session's agent.
    pub agent: Option<String>,
    /// The agent's first prompt; needs an agent.
    pub first_prompt: Option<String>,
    /// An existing local branch; the default base branch when `None`.
    pub base_branch: Option<String>,
    /// `shared`, `clone` or `empty`; the config's `[database] mode` when `None`.
    pub database: Option<String>,
    /// The user lets the branch's own `.dailies.toml` run.
    pub accepts_branch_config: bool,
}

impl From<SessionChoices> for api::SessionChoices {
    fn from(choices: SessionChoices) -> Self {
        Self {
            agent: choices.agent,
            first_prompt: choices.first_prompt,
            base_branch: choices.base_branch,
            database: choices.database,
            accepts_branch_config: choices.accepts_branch_config,
        }
    }
}

/// A session preview: what the New session dialog shows for the choices made so far.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SessionPreviewView {
    pub project: String,
    pub default_mode: SessionMode,
    pub mode: SessionMode,
    pub base_branches: Vec<BaseBranchView>,
    pub base_branch: Option<String>,
    pub base_branch_problem: Option<String>,
    pub branch: Option<BranchCheckView>,
    pub database: Option<DatabasePreviewView>,
    pub database_problem: Option<String>,
    pub agents: Vec<AgentView>,
    pub agent_problem: Option<String>,
    pub main_checkout: String,
    pub main_checkout_branch: String,
    pub active_single_sessions: Vec<ActiveSingleView>,
    pub single_warning: Option<String>,
    pub config_problem: Option<String>,
    /// The branch's own `.dailies.toml` needs the user's consent, and why.
    pub config_warning: Option<String>,
    pub can_create: bool,
}

impl From<view_models::SessionPreviewView> for SessionPreviewView {
    fn from(view: view_models::SessionPreviewView) -> Self {
        Self {
            project: view.project,
            default_mode: view.default_mode.into(),
            mode: view.mode.into(),
            base_branches: view.base_branches.into_iter().map(Into::into).collect(),
            base_branch: view.base_branch,
            base_branch_problem: view.base_branch_problem,
            branch: view.branch.map(Into::into),
            database: view.database.map(Into::into),
            database_problem: view.database_problem,
            agents: view.agents.into_iter().map(Into::into).collect(),
            agent_problem: view.agent_problem,
            main_checkout: view.main_checkout.display().to_string(),
            main_checkout_branch: view.main_checkout_branch,
            active_single_sessions: view
                .active_single_sessions
                .into_iter()
                .map(Into::into)
                .collect(),
            single_warning: view.single_warning,
            config_problem: view.config_problem,
            config_warning: view.config_warning,
            can_create: view.can_create,
        }
    }
}

/// A local branch a worktree session can start from.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BaseBranchView {
    pub name: String,
    pub is_default: bool,
}

impl From<view_models::BaseBranchView> for BaseBranchView {
    fn from(view: view_models::BaseBranchView) -> Self {
        Self {
            name: view.name,
            is_default: view.is_default,
        }
    }
}

/// How a new worktree session gets its branch.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BranchCheckView {
    pub outcome: BranchOutcome,
    pub remote: Option<String>,
    pub message: String,
    pub session_url: Option<String>,
    pub is_slug_suffixed: bool,
}

impl From<view_models::BranchCheckView> for BranchCheckView {
    fn from(view: view_models::BranchCheckView) -> Self {
        Self {
            outcome: view.outcome.into(),
            remote: view.remote,
            message: view.message,
            session_url: view.session_url,
            is_slug_suffixed: view.is_slug_suffixed,
        }
    }
}

/// What creating does with a worktree session's branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum BranchOutcome {
    New,
    Local,
    Remote,
    Problem,
}

impl From<view_models::BranchOutcomeView> for BranchOutcome {
    fn from(outcome: view_models::BranchOutcomeView) -> Self {
        match outcome {
            view_models::BranchOutcomeView::New => Self::New,
            view_models::BranchOutcomeView::Local => Self::Local,
            view_models::BranchOutcomeView::Remote => Self::Remote,
            view_models::BranchOutcomeView::Problem => Self::Problem,
        }
    }
}

/// A worktree session's database.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DatabasePreviewView {
    pub default_mode: String,
    pub default_origin: String,
    pub mode: String,
    pub description: String,
}

impl From<view_models::DatabasePreviewView> for DatabasePreviewView {
    fn from(view: view_models::DatabasePreviewView) -> Self {
        Self {
            default_mode: view.default_mode,
            default_origin: view.default_origin,
            mode: view.mode,
            description: view.description,
        }
    }
}

/// An agent definition, with where its command was found; `found` is `None` when it isn't
/// detected.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AgentView {
    pub key: String,
    pub name: String,
    pub command: String,
    pub arguments: Vec<String>,
    pub prompt: PromptArgumentView,
    pub resume: ResumeArgumentView,
    pub built_in: bool,
    pub found: Option<String>,
}

impl From<view_models::AgentView> for AgentView {
    fn from(view: view_models::AgentView) -> Self {
        Self {
            key: view.key,
            name: view.name,
            command: view.command,
            arguments: view.arguments,
            prompt: view.prompt.into(),
            resume: view.resume.into(),
            built_in: view.built_in,
            found: view.found.map(|path| path.display().to_string()),
        }
    }
}

/// A new custom agent, as the user describes it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NewAgent {
    pub name: String,
    /// One program: a bare name looked up on `PATH`, or an absolute path.
    pub command: String,
    pub arguments: Vec<String>,
    pub prompt: PromptArgumentView,
    pub resume: ResumeArgumentView,
}

impl From<NewAgent> for api::NewAgent {
    fn from(agent: NewAgent) -> Self {
        Self {
            name: agent.name,
            command: agent.command,
            arguments: agent.arguments,
            prompt: agent.prompt.into(),
            resume: agent.resume.into(),
        }
    }
}

/// What an edit of a custom agent changes; a field left `None` stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct AgentEdit {
    pub name: Option<String>,
    pub command: Option<String>,
    pub arguments: Option<Vec<String>>,
    /// [`PromptArgumentView::None`] removes the prompt argument.
    pub prompt: Option<PromptArgumentView>,
    /// [`ResumeArgumentView::None`] removes the resume argument.
    pub resume: Option<ResumeArgumentView>,
}

impl From<AgentEdit> for api::AgentEdit {
    fn from(edit: AgentEdit) -> Self {
        Self {
            name: edit.name,
            command: edit.command,
            arguments: edit.arguments,
            prompt: edit.prompt.map(Into::into),
            resume: edit.resume.map(Into::into),
        }
    }
}

/// How an agent resumes its conversation.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ResumeArgumentView {
    /// It can't: the agent starts fresh every time.
    None,
    /// These arguments resume the latest conversation in the checkout.
    Latest { arguments: Vec<String> },
    /// Dailies picks the conversation's id, passed after `start_flag` when a conversation
    /// starts and after `resume_flag` when it resumes.
    Exact {
        start_flag: String,
        resume_flag: String,
    },
    /// The agent's hooks report its conversation's id, passed after `resume_flag` when it
    /// resumes; `without_id` resumes when none was reported. Only a built-in agent has it.
    Reported {
        resume_flag: String,
        without_id: Vec<String>,
    },
}

impl From<view_models::ResumeArgumentView> for ResumeArgumentView {
    fn from(view: view_models::ResumeArgumentView) -> Self {
        use view_models::ResumeArgumentView as Core;
        match view {
            Core::None => Self::None,
            Core::Latest { arguments } => Self::Latest { arguments },
            Core::Exact {
                start_flag,
                resume_flag,
            } => Self::Exact {
                start_flag,
                resume_flag,
            },
            Core::Reported {
                resume_flag,
                without_id,
            } => Self::Reported {
                resume_flag,
                without_id,
            },
        }
    }
}

impl From<ResumeArgumentView> for view_models::ResumeArgumentView {
    fn from(view: ResumeArgumentView) -> Self {
        match view {
            ResumeArgumentView::None => Self::None,
            ResumeArgumentView::Latest { arguments } => Self::Latest { arguments },
            ResumeArgumentView::Exact {
                start_flag,
                resume_flag,
            } => Self::Exact {
                start_flag,
                resume_flag,
            },
            ResumeArgumentView::Reported {
                resume_flag,
                without_id,
            } => Self::Reported {
                resume_flag,
                without_id,
            },
        }
    }
}

/// How an agent takes its first prompt on the command line.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PromptArgumentView {
    /// It takes none: the agent starts without one.
    None,
    /// As its last argument.
    Positional,
    /// After `flag`.
    Flag { flag: String },
}

impl From<view_models::PromptArgumentView> for PromptArgumentView {
    fn from(view: view_models::PromptArgumentView) -> Self {
        use view_models::PromptArgumentView as Core;
        match view {
            Core::None => Self::None,
            Core::Positional => Self::Positional,
            Core::Flag { flag } => Self::Flag { flag },
        }
    }
}

impl From<PromptArgumentView> for view_models::PromptArgumentView {
    fn from(view: PromptArgumentView) -> Self {
        match view {
            PromptArgumentView::None => Self::None,
            PromptArgumentView::Positional => Self::Positional,
            PromptArgumentView::Flag { flag } => Self::Flag { flag },
        }
    }
}

/// A single session that is active in its project's main checkout.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ActiveSingleView {
    pub session: String,
    pub name: String,
    pub agent: String,
    pub is_agent_running: bool,
}

impl From<view_models::ActiveSingleView> for ActiveSingleView {
    fn from(view: view_models::ActiveSingleView) -> Self {
        Self {
            session: view.session,
            name: view.name,
            agent: view.agent,
            is_agent_running: view.is_agent_running,
        }
    }
}

/// Everything the Environment tab shows of one worktree session. It can hold credentials:
/// never log it.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct EnvironmentView {
    pub session: String,
    pub status: SessionStatus,
    pub problem: Option<String>,
    pub preset: Option<String>,
    pub config_files: Vec<String>,
    pub process_source: Option<String>,
    pub ready_in_ms: Option<u64>,
    pub processes: Vec<ProcessView>,
    pub running_processes: u32,
    pub can_stop: bool,
    pub can_start: bool,
    pub routed_process: Option<String>,
    pub database: Option<DatabaseView>,
    pub env: Option<EnvValuesView>,
    pub setup_steps: Vec<SetupStepView>,
}

impl std::fmt::Debug for EnvironmentView {
    /// Leaves out the env values and setup details, which can hold credentials.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvironmentView")
            .field("session", &self.session)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl From<view_models::EnvironmentView> for EnvironmentView {
    fn from(view: view_models::EnvironmentView) -> Self {
        Self {
            session: view.session,
            status: view.status.into(),
            problem: view.problem,
            preset: view.preset,
            config_files: view.config_files,
            process_source: view.process_source,
            ready_in_ms: view.ready_in_ms,
            processes: view.processes.into_iter().map(Into::into).collect(),
            running_processes: view.running_processes,
            can_stop: view.can_stop,
            can_start: view.can_start,
            routed_process: view.routed_process,
            database: view.database.map(Into::into),
            env: view.env.map(Into::into),
            setup_steps: view.setup_steps.into_iter().map(Into::into).collect(),
        }
    }
}

/// The engine of a session database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DatabaseEngine {
    Sqlite,
    Mysql,
}

impl From<view_models::DatabaseEngine> for DatabaseEngine {
    fn from(engine: view_models::DatabaseEngine) -> Self {
        match engine {
            view_models::DatabaseEngine::Sqlite => Self::Sqlite,
            view_models::DatabaseEngine::Mysql => Self::Mysql,
        }
    }
}

/// A worktree session's database, as setup recorded it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DatabaseView {
    pub engine: Option<DatabaseEngine>,
    pub name: Option<String>,
    pub server: Option<String>,
    pub mode: Option<DatabaseMode>,
    pub source: Option<String>,
    pub after: Option<String>,
    pub is_owned: bool,
    pub has_connection_url: bool,
}

impl From<view_models::DatabaseView> for DatabaseView {
    fn from(view: view_models::DatabaseView) -> Self {
        Self {
            engine: view.engine.map(Into::into),
            name: view.name,
            server: view.server,
            mode: view.mode.map(|mode| match mode {
                view_models::DatabaseModeView::Shared => DatabaseMode::Shared,
                view_models::DatabaseModeView::Clone => DatabaseMode::Clone,
                view_models::DatabaseModeView::Empty => DatabaseMode::Empty,
            }),
            source: view.source,
            after: view.after,
            is_owned: view.is_owned,
            has_connection_url: view.has_connection_url,
        }
    }
}

/// How a worktree session got its database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DatabaseMode {
    /// It uses the main checkout's database.
    Shared,
    /// Its session database started as a copy of the main checkout's.
    Clone,
    /// Its session database started empty.
    Empty,
}

/// The env values Dailies wrote to a session's env file.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EnvValuesView {
    pub file: String,
    pub values: Vec<EnvValueView>,
}

impl From<view_models::EnvValuesView> for EnvValuesView {
    fn from(view: view_models::EnvValuesView) -> Self {
        Self {
            file: view.file,
            values: view.values.into_iter().map(Into::into).collect(),
        }
    }
}

/// One env value Dailies wrote, next to the main checkout's.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EnvValueView {
    pub key: String,
    pub session: Option<String>,
    pub main_checkout: Option<String>,
}

impl From<view_models::EnvValueView> for EnvValueView {
    fn from(view: view_models::EnvValueView) -> Self {
        Self {
            key: view.key,
            session: view.session,
            main_checkout: view.main_checkout,
        }
    }
}

/// One step of a worktree session's setup.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SetupStepView {
    pub position: u32,
    pub label: String,
    pub detail: String,
    pub duration_ms: Option<u64>,
    pub outcome: SetupStepOutcome,
}

impl From<view_models::SetupStepView> for SetupStepView {
    fn from(view: view_models::SetupStepView) -> Self {
        Self {
            position: view.position,
            label: view.label,
            detail: view.detail,
            duration_ms: view.duration_ms,
            outcome: match view.outcome {
                view_models::SetupStepOutcome::Running => SetupStepOutcome::Running,
                view_models::SetupStepOutcome::Done => SetupStepOutcome::Done,
                view_models::SetupStepOutcome::Failed { error } => {
                    SetupStepOutcome::Failed { error }
                }
            },
        }
    }
}

/// How a setup step ended, or that it is running.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SetupStepOutcome {
    Running,
    Done,
    Failed { error: String },
}

/// One line of a process's logs.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LogLineView {
    /// Counts up across the session's processes, in the order lines came.
    pub number: u64,
    pub process: String,
    pub source: LogSource,
    pub text: String,
}

impl From<view_models::LogLineView> for LogLineView {
    fn from(view: view_models::LogLineView) -> Self {
        Self {
            number: view.number,
            process: view.process,
            source: match view.source {
                view_models::LogSource::Process => LogSource::Process,
                view_models::LogSource::Dailies => LogSource::Dailies,
            },
            text: view.text,
        }
    }
}

/// Who wrote a log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LogSource {
    /// The process, on its stdout or stderr.
    Process,
    /// Dailies, about the process: that it crashed, started again or stopped.
    Dailies,
}
