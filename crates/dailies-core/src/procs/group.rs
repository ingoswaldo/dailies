//! All processes of one environment (EN-9).

use tokio::task::JoinSet;

use super::Process;

/// The running processes of one worktree session's environment.
#[derive(Debug, Default)]
pub(crate) struct ProcessGroup {
    processes: Vec<Process>,
}

impl ProcessGroup {
    pub(crate) fn push(&mut self, process: Process) {
        self.processes.push(process);
    }

    /// The process named `name`, if the environment has one.
    pub(crate) fn get(&self, name: &str) -> Option<&Process> {
        self.processes
            .iter()
            .find(|process| process.name().as_str() == name)
    }

    /// Whether the process named `name` is running.
    pub(crate) fn is_running(&self, name: &str) -> bool {
        self.get(name).is_some_and(Process::is_running)
    }

    /// Stops every process at once and waits until all have exited.
    pub(crate) async fn stop(self) {
        let mut stopping = JoinSet::new();
        for process in self.processes {
            stopping.spawn(process.stop());
        }
        stopping.join_all().await;
    }
}
