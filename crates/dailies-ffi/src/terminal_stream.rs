//! A session terminal's bytes, its agent's or its session shell's, to and from the shell's
//! terminal view (architecture §4.11): `SwiftTerm` on macOS.

use std::sync::Arc;

use dailies_core::api::{self, Terminal, TerminalInput};
use dailies_core::view_models::TerminalOutputView;
use tokio::task::AbortHandle;

use crate::on_runtime;
use crate::records::CoreError;

/// One of a session's terminals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TerminalKind {
    /// The agent terminal, where its agent runs.
    Agent,
    /// The session shell.
    Shell,
}

impl From<TerminalKind> for api::TerminalKind {
    fn from(kind: TerminalKind) -> Self {
        match kind {
            TerminalKind::Agent => Self::Agent,
            TerminalKind::Shell => Self::Shell,
        }
    }
}

/// Receives a session terminal's output, then its program's exit.
#[uniffi::export(with_foreign)]
pub trait TerminalListener: Send + Sync {
    /// Output, as the program wrote it. The first is the output kept so far.
    fn on_output(&self, bytes: Vec<u8>);
    /// The program exited; `code` is `None` when a signal killed it. Nothing follows.
    fn on_exit(&self, code: Option<i32>);
}

/// A viewer attached to a session terminal. Output stops once it is detached or dropped,
/// or the host shuts down.
#[derive(Debug, uniffi::Object)]
pub struct TerminalStream {
    input: TerminalInput,
    pub(crate) task: AbortHandle,
}

#[uniffi::export]
impl TerminalStream {
    /// Sends `bytes` to the terminal's program as typed input.
    pub async fn write(&self, bytes: Vec<u8>) -> Result<(), CoreError> {
        let input = self.input.clone();
        on_runtime(async move { input.write(&bytes).await })
            .await
            .map_err(|error| CoreError::failed(&error))?
            .map_err(Into::into)
    }

    /// Resizes the terminal to `cols` × `rows` cells.
    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), CoreError> {
        Ok(self.input.resize(cols, rows)?)
    }

    pub fn detach(&self) {
        self.task.abort();
    }
}

impl Drop for TerminalStream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Spawns, on the current runtime, the task that hands `terminal`'s output to `listener`,
/// and returns the stream that holds it.
pub(crate) fn forward(
    mut terminal: Terminal,
    listener: Arc<dyn TerminalListener>,
) -> TerminalStream {
    let input = terminal.input();
    let task = tokio::spawn(async move {
        while let Some(output) = terminal.next().await {
            match output {
                TerminalOutputView::Bytes(bytes) => listener.on_output(bytes),
                TerminalOutputView::Exited { code, .. } => listener.on_exit(code),
            }
        }
    })
    .abort_handle();
    TerminalStream { input, task }
}
