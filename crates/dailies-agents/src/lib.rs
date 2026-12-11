//! Agents (architecture §4.3): finding an agent's command on the host's `PATH` or in the
//! folders agent installers use (AG-1), running it in a pseudo-terminal, its agent terminal
//! (AG-2), and knowing its agent state (AG-5), from Claude Code's or Codex's hooks or
//! guessed from the terminal. The same terminal runner runs a session's session shell
//! (TN-1).

pub mod codex_hooks;
pub mod detect;
pub mod heuristics;
pub mod hooks;
pub mod pty;
pub mod runner;
mod session;
