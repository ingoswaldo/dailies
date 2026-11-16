//! An environment's processes (EN-5, EN-9): their ports, running them, and their output.
//! And the commands setup runs to their end, such as install commands (EN-2).

mod command;
mod group;
pub(crate) mod laravel_router;
mod logs;
mod ports;
mod process;
mod source;

pub(crate) use command::{CommandError, run_to_end};
pub(crate) use group::ProcessGroup;
pub(crate) use logs::{Follower, LineSource, LogLine};
pub(crate) use ports::allocate_port;
pub(crate) use process::{Control, Crash, Process, ProcessState, RestartError};
pub(crate) use source::{Listed, SourceError, list};
