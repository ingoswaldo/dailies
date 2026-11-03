//! An environment's processes (EN-5, EN-9): their ports, running them, and their output.

mod group;
mod logs;
mod ports;
mod process;

pub(crate) use group::ProcessGroup;
pub(crate) use ports::allocate_port;
pub(crate) use process::Process;
