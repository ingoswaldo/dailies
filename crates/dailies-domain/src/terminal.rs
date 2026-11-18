//! What a session's terminals share (AG-2, TN-1): the agent terminal and the session shell
//! each run one program in a pseudo-terminal, which tells it it is an xterm, and end the
//! same ways.

use std::fmt;

/// What a program in a terminal is told about the terminal, on top of the host's variables.
pub const TERMINAL_VARIABLES: [(&str, &str); 2] =
    [("TERM", "xterm-256color"), ("COLORTERM", "truecolor")];

/// How a terminal's program ended: a session's agent, or its session shell.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TerminalExit {
    /// Its exit code; `None` when a signal killed it.
    pub code: Option<i32>,
    /// The signal that killed it, by name.
    pub signal: Option<String>,
}

impl fmt::Display for TerminalExit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.signal, self.code) {
            (Some(signal), _) => write!(f, "killed by {signal}"),
            (None, Some(code)) => write!(f, "exit code {code}"),
            (None, None) => f.write_str("unknown exit"),
        }
    }
}
