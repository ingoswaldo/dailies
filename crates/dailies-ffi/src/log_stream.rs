//! An environment's process logs to the shell's logs pane (EN-9): the lines kept so far,
//! then each line as it comes, handed over in batches so a chatty process can't flood the
//! shell with calls.

use std::sync::Arc;

use dailies_core::api::LogStream as CoreLogStream;
use tokio::task::AbortHandle;

use crate::records::LogLineView;

/// Receives an environment's log lines.
#[uniffi::export(with_foreign)]
pub trait LogListener: Send + Sync {
    /// Lines, oldest first. The first batch is the lines kept so far.
    fn on_lines(&self, lines: Vec<LogLineView>);
    /// The environment stopped; nothing follows.
    fn on_end(&self);
}

/// A viewer attached to an environment's logs. Lines stop once it is detached or dropped,
/// or the host shuts down.
#[derive(Debug, uniffi::Object)]
pub struct LogStream {
    pub(crate) task: AbortHandle,
}

#[uniffi::export]
impl LogStream {
    pub fn detach(&self) {
        self.task.abort();
    }
}

impl Drop for LogStream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Spawns, on the current runtime, the task that hands `stream`'s lines to `listener`, and
/// returns the stream that holds it.
pub(crate) fn forward(mut stream: CoreLogStream, listener: Arc<dyn LogListener>) -> LogStream {
    let task = tokio::spawn(async move {
        while let Some(lines) = stream.next().await {
            listener.on_lines(lines.into_iter().map(Into::into).collect());
        }
        listener.on_end();
    })
    .abort_handle();
    LogStream { task }
}
