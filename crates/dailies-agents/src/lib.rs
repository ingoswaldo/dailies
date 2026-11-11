//! Agents (architecture §4.3): finding an agent's command on the host's `PATH` (AG-1),
//! running it in a pseudo-terminal, its agent terminal (AG-2), and knowing its agent state
//! (AG-5), from Claude Code's hooks or guessed from the terminal.

pub mod detect;
pub mod heuristics;
pub mod hooks;
pub mod pty;
pub mod runner;
