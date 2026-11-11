//! What happens in the host as it runs, which shells show as it happens (architecture §4.1,
//! §6): an environment's processes starting, crashing and stopping (EN-9), and a session's
//! agent starting and exiting (AG-2) and its agent state changing (AG-5). An agent
//! terminal's output is never an event.

use std::time::Duration;

use crate::agent::{AgentExit, SourcedState};
use crate::environment::ProcessName;
use crate::naming::SessionRef;

/// Something that happened in the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Process(ProcessEvent),
    Agent(AgentEvent),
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
    Exited(AgentExit),
    /// Its agent state changed: to a new state, a new source, or none, once Dailies
    /// stopped it.
    StateChanged(Option<SourcedState>),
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
