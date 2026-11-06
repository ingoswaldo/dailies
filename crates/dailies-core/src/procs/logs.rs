//! Process output (EN-9): a ring buffer per process, the last lines it wrote with the oldest
//! dropped first, and the lines of every process of an environment numbered in the order
//! they arrived, so they can be shown together and followed.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use dailies_domain::environment::ProcessName;

/// The last `capacity` items pushed into it.
#[derive(Debug)]
pub(crate) struct LogBuffer<T> {
    lines: VecDeque<T>,
    capacity: usize,
}

impl<T> LogBuffer<T> {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            lines: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    pub(crate) fn push(&mut self, line: T) {
        if self.lines.len() == self.capacity {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.lines.iter()
    }
}

impl<T: Clone> LogBuffer<T> {
    /// The last `count` lines, oldest first.
    pub(crate) fn tail(&self, count: usize) -> Vec<T> {
        let skip = self.lines.len().saturating_sub(count);
        self.lines.iter().skip(skip).cloned().collect()
    }
}

/// Who wrote a log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineSource {
    /// The process, on its stdout or stderr.
    Process,
    /// Dailies, about the process: that it crashed, started again or was stopped.
    Dailies,
}

/// One line of an environment's logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LogLine {
    /// Counts up from 1 across all processes of the environment, in the order lines came.
    pub(crate) number: u64,
    pub(crate) process: ProcessName,
    pub(crate) source: LineSource,
    pub(crate) text: String,
}

/// What [`EnvironmentLogs::since`] read.
#[derive(Debug)]
pub(crate) struct Since {
    pub(crate) lines: Vec<LogLine>,
    /// The number of the last line any process had written; 0 before the first.
    pub(crate) last: u64,
}

/// The logs of every process of one environment, which its processes write to as they run
/// and keep across restarts.
#[derive(Debug, Clone)]
pub(crate) struct EnvironmentLogs(Arc<Mutex<Lines>>);

#[derive(Debug)]
struct Lines {
    last_number: u64,
    capacity: usize,
    by_process: BTreeMap<ProcessName, LogBuffer<LogLine>>,
}

impl EnvironmentLogs {
    /// Keeps the last `capacity` lines of each process.
    pub(crate) fn new(capacity: usize) -> Self {
        Self(Arc::new(Mutex::new(Lines {
            last_number: 0,
            capacity,
            by_process: BTreeMap::new(),
        })))
    }

    pub(crate) fn push(&self, process: &ProcessName, source: LineSource, text: String) {
        let mut lines = self.lock();
        lines.last_number += 1;
        let line = LogLine {
            number: lines.last_number,
            process: process.clone(),
            source,
            text,
        };
        let capacity = lines.capacity;
        lines
            .by_process
            .entry(process.clone())
            .or_insert_with(|| LogBuffer::new(capacity))
            .push(line);
    }

    /// The lines kept of `process`, or of every process when it is `None`, numbered after
    /// `after`, in the order they came, and the number of the last line written by then.
    /// Both are read at once, so asking again after that number gets exactly the lines
    /// written since.
    pub(crate) fn since(&self, process: Option<&ProcessName>, after: u64) -> Since {
        let lines = self.lock();
        let mut since: Vec<LogLine> = lines
            .by_process
            .iter()
            .filter(|(name, _)| process.is_none_or(|wanted| wanted == *name))
            .flat_map(|(_, buffer)| buffer.iter().filter(|line| line.number > after).cloned())
            .collect();
        since.sort_unstable_by_key(|line| line.number);
        Since {
            lines: since,
            last: lines.last_number,
        }
    }

    /// The last `count` lines `process` itself wrote, without Dailies' lines about it.
    pub(crate) fn output_tail(&self, process: &ProcessName, count: usize) -> Vec<String> {
        let lines = self.lock();
        let Some(buffer) = lines.by_process.get(process) else {
            return Vec::new();
        };
        let mut tail: Vec<String> = buffer
            .iter()
            .rev()
            .filter(|line| line.source == LineSource::Process)
            .take(count)
            .map(|line| line.text.clone())
            .collect();
        tail.reverse();
        tail
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Lines> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str) -> ProcessName {
        text.parse().unwrap()
    }

    #[test]
    fn what_comes_after_a_read_is_exactly_what_was_written_after_it() {
        let logs = EnvironmentLogs::new(10);
        let (web, queue) = (name("web"), name("queue"));
        logs.push(&web, LineSource::Process, "w1".to_owned());

        let first = logs.since(Some(&web), 0);
        logs.push(&queue, LineSource::Process, "q1".to_owned());
        logs.push(&web, LineSource::Process, "w2".to_owned());
        let second = logs.since(Some(&web), first.last);

        assert_eq!(first.last, 1);
        let texts: Vec<&str> = second.lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(texts, ["w2"]);
        assert_eq!(second.last, 3);
    }

    #[test]
    fn each_process_keeps_its_own_last_lines_numbered_across_the_environment() {
        let logs = EnvironmentLogs::new(2);
        let (web, queue) = (name("web"), name("queue"));
        for text in ["w1", "w2", "w3"] {
            logs.push(&web, LineSource::Process, text.to_owned());
        }
        logs.push(&queue, LineSource::Dailies, "q1".to_owned());

        let texts = |lines: Vec<LogLine>| -> Vec<(u64, String)> {
            lines
                .into_iter()
                .map(|line| (line.number, line.text))
                .collect()
        };
        assert_eq!(
            texts(logs.since(None, 0).lines),
            [
                (2, "w2".to_owned()),
                (3, "w3".to_owned()),
                (4, "q1".to_owned())
            ]
        );
        assert_eq!(
            texts(logs.since(Some(&web), 2).lines),
            [(3, "w3".to_owned())]
        );
        assert_eq!(logs.output_tail(&queue, 5), Vec::<String>::new());
    }
}
