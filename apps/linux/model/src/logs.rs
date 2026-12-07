//! A process's logs as the Environment tab follows them (EN-9). The model says whose logs
//! the tab shows ([`LogsId`]); the widget attaches through the model and gets a
//! [`LogStream`].

use dailies_core::view_models::{LogLineView, LogSource};

/// Whose logs the Environment tab shows: the process `process` of `session`, while its
/// environment runs for the `run`th time since the app read it first. The core's logs end
/// once the environment stops, so a widget showing an earlier run attaches again.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LogsId {
    /// `<project>/<slug>`.
    pub session: String,
    pub process: String,
    /// How many times the core reported the environment stopped since the app read it
    /// first.
    pub run: u32,
}

/// One line of a process's logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub text: String,
    /// Dailies wrote it, about the process: that it crashed, started again or stopped.
    pub is_dailies: bool,
}

impl From<LogLineView> for LogLine {
    fn from(line: LogLineView) -> Self {
        Self {
            text: line.text,
            is_dailies: line.source == LogSource::Dailies,
        }
    }
}

/// One viewer of a process's logs: the lines kept so far, then each line as it comes,
/// until its environment stops and the lines close. Dropping it detaches.
pub struct LogStream {
    lines: async_channel::Receiver<Vec<LogLine>>,
    detach: Option<Box<dyn FnOnce()>>,
}

impl LogStream {
    /// A viewer reading `lines`, which calls `detach` once dropped. Fakes of
    /// [`CoreApi`](crate::CoreApi) make one too.
    pub fn new(
        lines: async_channel::Receiver<Vec<LogLine>>,
        detach: impl FnOnce() + 'static,
    ) -> Self {
        Self {
            lines,
            detach: Some(Box::new(detach)),
        }
    }

    /// The lines, in the order they came, a batch at a time; it closes once the
    /// environment has stopped or the viewer detached.
    pub fn lines(&self) -> async_channel::Receiver<Vec<LogLine>> {
        self.lines.clone()
    }
}

impl std::fmt::Debug for LogStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LogStream").finish_non_exhaustive()
    }
}

impl Drop for LogStream {
    fn drop(&mut self) {
        if let Some(detach) = self.detach.take() {
            detach();
        }
    }
}
