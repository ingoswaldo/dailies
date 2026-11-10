//! Agents (architecture §4.3): finding an agent's command on the host's `PATH` (AG-1), and
//! running it in a pseudo-terminal, its agent terminal (AG-2).

pub mod detect;
pub mod pty;
pub mod runner;
