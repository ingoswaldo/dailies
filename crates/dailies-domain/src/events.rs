//! What happens in the host as it runs, which shells show as it happens (architecture §4.1,
//! §6): for now, an environment's processes starting, crashing and stopping (EN-9).

use std::time::Duration;

use crate::environment::ProcessName;
use crate::naming::SessionRef;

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
    /// Dailies stopped it: to restart it, or because its environment stopped.
    Stopped { status: String },
}
