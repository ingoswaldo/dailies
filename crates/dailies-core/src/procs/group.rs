//! All processes of one environment (EN-9): started together, each restarted on its own or
//! all at once, their logs kept together, and stopped together.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use dailies_domain::environment::ProcessName;
use dailies_domain::naming::SessionRef;
use tokio::task::JoinSet;

use super::logs::EnvironmentLogs;
use super::process::{Control, Crash, Owner, Process};
use crate::events::EventBus;
use crate::host::env::HostEnv;

/// Lines kept per process.
const LOG_LINES: usize = 2_000;

/// The processes of one worktree session's environment.
#[derive(Debug)]
pub(crate) struct ProcessGroup {
    owner: Owner,
    /// The variables its processes run with, before their own.
    host_env: HostEnv,
    processes: Vec<Process>,
}

impl ProcessGroup {
    /// An environment of `session` with no processes yet, whose processes run with
    /// `host_env` and publish to `events`.
    pub(crate) fn new(session: SessionRef, events: EventBus, host_env: HostEnv) -> Self {
        Self {
            owner: Owner {
                session,
                events,
                logs: EnvironmentLogs::new(LOG_LINES),
            },
            host_env,
            processes: Vec::new(),
        }
    }

    /// Starts the process `name`, which runs `command` in `dir` with `variables` (see
    /// [`Process::spawn`]).
    pub(crate) fn spawn(
        &mut self,
        name: ProcessName,
        command: &str,
        dir: &Path,
        port: u16,
        variables: &BTreeMap<String, String>,
    ) -> io::Result<()> {
        let process = Process::spawn(
            name,
            command,
            dir,
            port,
            variables,
            &self.host_env,
            self.owner.clone(),
        )?;
        self.processes.push(process);
        Ok(())
    }

    /// Whether the environment has no processes.
    pub(crate) fn is_empty(&self) -> bool {
        self.processes.is_empty()
    }

    /// The process named `name`, if the environment has one.
    pub(crate) fn get(&self, name: &str) -> Option<&Process> {
        self.processes
            .iter()
            .find(|process| process.name().as_str() == name)
    }

    /// Each process that hasn't got over its last crash, with that crash and the last line
    /// it wrote, in the order they started.
    pub(crate) fn crashes(&self) -> Vec<(&ProcessName, Crash, Option<String>)> {
        self.processes
            .iter()
            .filter_map(|process| {
                let crash = process.crash()?;
                let last_line = process.output_tail(1).pop();
                Some((process.name(), crash, last_line))
            })
            .collect()
    }

    /// What restarts, starts and stops the process `process`, or every process when it is
    /// `None`. `None` when the environment has no such process.
    pub(crate) fn controls(&self, process: Option<&ProcessName>) -> Option<Vec<Control>> {
        match process {
            Some(name) => self
                .get(name.as_str())
                .map(|process| vec![process.control()]),
            None => Some(self.processes.iter().map(Process::control).collect()),
        }
    }

    /// Sets `variables` for the next runs of every process, keeping the others each has.
    pub(crate) fn set_variables(&self, variables: &BTreeMap<String, String>) {
        for process in &self.processes {
            process.set_variables(variables);
        }
    }

    /// Each process in the order it started, which is the order they were listed in.
    pub(crate) fn processes(&self) -> impl Iterator<Item = &Process> {
        self.processes.iter()
    }

    /// The logs of every process of the environment, kept across their restarts.
    pub(crate) fn logs(&self) -> &EnvironmentLogs {
        &self.owner.logs
    }

    /// Stops every process at once and waits until all have exited. Followers of its logs
    /// end once they have read them.
    pub(crate) async fn stop(mut self) {
        let mut stopping = JoinSet::new();
        for process in std::mem::take(&mut self.processes) {
            stopping.spawn(process.stop());
        }
        stopping.join_all().await;
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        self.owner.logs.close();
    }
}
