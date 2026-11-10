//! All processes of one environment (EN-9): started together, each restarted on its own or
//! all at once, their logs kept together, and stopped together.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use dailies_domain::environment::ProcessName;
use dailies_domain::naming::SessionRef;
use tokio::task::JoinSet;

use super::logs::EnvironmentLogs;
use super::process::{Crash, Owner, Process, Restarter};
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

    /// Whether the process named `name` is running.
    pub(crate) fn is_running(&self, name: &str) -> bool {
        self.get(name).is_some_and(Process::is_running)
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

    /// The id of the process named `name` while it runs.
    pub(crate) fn pid(&self, name: &str) -> Option<u32> {
        self.get(name).and_then(Process::pid)
    }

    /// What restarts the process `process`, or every process when it is `None`. `None` when
    /// the environment has no such process.
    pub(crate) fn restarters(&self, process: Option<&ProcessName>) -> Option<Vec<Restarter>> {
        match process {
            Some(name) => self
                .get(name.as_str())
                .map(|process| vec![process.restarter()]),
            None => Some(self.processes.iter().map(Process::restarter).collect()),
        }
    }

    /// The logs of every process of the environment, kept across their restarts.
    pub(crate) fn logs(&self) -> &EnvironmentLogs {
        &self.owner.logs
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
