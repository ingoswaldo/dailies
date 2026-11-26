//! A session's terminals, its agent's and its shell's: VTE terminals fed by the core's
//! terminal API (AG-2, TN-1).

mod session_terminal;

pub use self::session_terminal::SessionTerminal;
