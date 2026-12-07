//! What happens in the host as it runs, which shells show as it happens (architecture §4.1,
//! §6): a project being added or its main checkout URL changing (PR-1), a session being
//! created, a worktree session changing status or being cut and a single session being
//! ended (SE-1, SE-2, SE-8), a worktree session's setup steps starting and finishing, an
//! environment's processes starting, crashing and stopping (EN-9), and a session's agent
//! starting and exiting (AG-2) and its agent state changing (AG-5), a session's session
//! shell starting and exiting (TN-1), and a session's changes updating as files in its
//! checkout change (RV-1). A terminal's output is never an event, nor are process log
//! lines, nor are file contents or diffs, nor is the main checkout's branch, which changes
//! outside Dailies.

use std::time::Duration;

use crate::agent::SourcedState;
use crate::environment::ProcessName;
use crate::naming::{ProjectName, SessionRef};
use crate::project::MainCheckoutUrl;
use crate::session::SessionStatus;
use crate::terminal::TerminalExit;

/// Something that happened in the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Project(ProjectEvent),
    Session(SessionEvent),
    Process(ProcessEvent),
    Agent(AgentEvent),
    Shell(ShellEvent),
    SetupStep(SetupStepEvent),
    Changes(ChangesEvent),
}

impl From<ChangesEvent> for Event {
    fn from(event: ChangesEvent) -> Self {
        Self::Changes(event)
    }
}

impl From<SetupStepEvent> for Event {
    fn from(event: SetupStepEvent) -> Self {
        Self::SetupStep(event)
    }
}

impl From<ProjectEvent> for Event {
    fn from(event: ProjectEvent) -> Self {
        Self::Project(event)
    }
}

impl From<SessionEvent> for Event {
    fn from(event: SessionEvent) -> Self {
        Self::Session(event)
    }
}

impl From<ProcessEvent> for Event {
    fn from(event: ProcessEvent) -> Self {
        Self::Process(event)
    }
}

impl From<AgentEvent> for Event {
    fn from(event: AgentEvent) -> Self {
        Self::Agent(event)
    }
}

/// Something that happened to a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectEvent {
    pub project: ProjectName,
    pub change: ProjectChange,
}

/// What happened to the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectChange {
    /// It was added.
    Added,
    /// Its main checkout URL was set, or cleared.
    MainCheckoutUrlChanged(Option<MainCheckoutUrl>),
    /// It was removed from Dailies; its main checkout stays on disk.
    Removed,
}

/// Something that happened to a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionEvent {
    pub session: SessionRef,
    pub change: SessionChange,
}

/// What happened to the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionChange {
    /// It was created: a worktree session's setup starts, a single session's agent starts.
    Created,
    /// A worktree session's status changed to this one.
    StatusChanged(SessionStatus),
    /// A worktree session was cut, and is gone.
    Cut,
    /// A worktree session was kept: merged into its base branch and cleaned up, and is
    /// gone.
    Kept,
    /// A single session was ended, and is gone.
    Ended,
}

/// Something that happened to a session's agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentEvent {
    pub session: SessionRef,
    pub change: AgentChange,
}

/// What happened to the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentChange {
    /// It started in its agent terminal.
    Started { pid: u32 },
    /// It exited: on its own, or because Dailies stopped it.
    Exited(TerminalExit),
    /// Its agent state changed: to a new state, a new source, or none, once Dailies
    /// stopped it.
    StateChanged(Option<SourcedState>),
}

impl From<ShellEvent> for Event {
    fn from(event: ShellEvent) -> Self {
        Self::Shell(event)
    }
}

/// Something that happened to a session's session shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellEvent {
    pub session: SessionRef,
    pub change: ShellChange,
}

/// What happened to the session shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellChange {
    /// It started in its own terminal.
    Started { pid: u32 },
    /// It exited: on its own, or because Dailies ended it.
    Exited(TerminalExit),
}

/// Something that happened to one of a session's processes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessEvent {
    pub session: SessionRef,
    pub process: ProcessName,
    pub change: ProcessChange,
}

/// What happened to the process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessChange {
    /// It started, or started again after it exited.
    Started { pid: u32 },
    /// It exited, or couldn't start, without Dailies asking it to stop. It starts again
    /// after `restart_in`; `crashes` counts how many times in a row it crashed.
    Crashed {
        status: String,
        crashes: u32,
        restart_in: Duration,
    },
    /// It exited in a way starting it again can't help, such as a command that wasn't
    /// found, so it stays down until it is restarted or its environment starts again.
    GaveUp { status: String },
    /// Dailies stopped it: to restart it, or because its environment stopped.
    Stopped { status: String },
}

/// Something that happened to one setup step of a worktree session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupStepEvent {
    pub session: SessionRef,
    /// Where the step is among the session's setup steps, from 0.
    pub position: u32,
    /// The step's short label, as it is now: it can change once the step finishes.
    pub label: String,
    pub change: SetupStepChange,
}

/// What happened to the setup step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupStepChange {
    /// It started; `detail` says what it does.
    Started { detail: String },
    /// It finished after `took`; `detail` says what it did.
    Finished { detail: String, took: Duration },
    /// It failed, and setup with it.
    Failed { error: String },
}

/// A session's changes updated: files in its checkout, or its index, `HEAD` or branches,
/// changed and settled (RV-1). Says only how many files each view lists now; a shell reads
/// the views again for the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangesEvent {
    pub session: SessionRef,
    /// Files in the session's uncommitted changes.
    pub uncommitted: u32,
    /// Files in its branch changes; `None` for a single session, or when they can't be
    /// read, such as when the base branch is gone.
    pub branch: Option<u32>,
}
