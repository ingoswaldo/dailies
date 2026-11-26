//! The selected worktree session's Environment tab (EN-9): its processes, each with its
//! process state, command and port and Restart, Stop or Start, worded as the macOS app's,
//! and the logs of one of them. While an action runs, its process shows where it is going:
//! Starting or Stopping.

use std::collections::HashMap;

use dailies_core::view_models::{
    EnvironmentView, EventView, ProcessStateView, ProcessView, SessionStatus,
};

use crate::logs::LogsId;
use crate::state::StateColour;

/// What a process's row offers for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProcessAction {
    /// Stops it and starts it again on the same port, even one stopped by hand.
    Restart,
    /// Stops it; it stays down until it is started, restarted, or its environment starts
    /// again.
    Stop,
    /// Starts it on its own port.
    Start,
}

impl ProcessAction {
    /// Its button's name for `process`: `Restart web`.
    pub fn title(self, process: &str) -> String {
        let verb = match self {
            Self::Restart => "Restart",
            Self::Stop => "Stop",
            Self::Start => "Start",
        };
        format!("{verb} {process}")
    }

    /// Its button's symbolic icon.
    pub fn icon_name(self) -> &'static str {
        match self {
            Self::Restart => "view-refresh-symbolic",
            Self::Stop => "media-playback-stop-symbolic",
            Self::Start => "media-playback-start-symbolic",
        }
    }
}

/// What the selected worktree session's Environment tab shows.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesEnvironmentTabModel", nullable)]
pub struct EnvironmentTab {
    /// `<project>/<slug>`.
    pub session: String,
    /// In the order the config lists them.
    pub processes: Vec<ProcessRow>,
    /// When it lists none: why.
    pub empty_notice: Option<String>,
    /// Its environment is up, so its processes can be acted on and have logs.
    pub is_up: bool,
    /// Instead of the logs, while its environment is down.
    pub logs_notice: Option<String>,
    /// The process whose logs show: the one chosen, else the one the session URL routes
    /// to, else the first.
    pub shown_process: Option<String>,
    /// The logs the tab follows; `None` while its environment is down.
    pub logs: Option<LogsId>,
    /// Why the core refused the action last chosen, until another is.
    pub problem: Option<String>,
}

/// One process, as its row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessRow {
    pub name: String,
    /// What it runs; `—` while its environment is down.
    pub command: String,
    /// `:41000`.
    pub port: String,
    /// `Running`, `Crashed`, `Gave up` or `Stopped`.
    pub state: String,
    /// The colour its state shows in.
    pub colour: StateColour,
    /// While it is down on its own: why, and what comes next.
    pub note: Option<String>,
    /// Its buttons, in the order they show: Restart, then Stop or Start.
    pub actions: Vec<ProcessAction>,
    /// Its actions can be chosen now: its environment is up and none of them is running.
    pub can_act: bool,
}

/// What the model keeps of a worktree session's Environment tab between reads of the core.
#[derive(Debug, Clone, Default)]
pub(crate) struct EnvironmentMemory {
    /// What the core said last; `None` until it was read.
    pub view: Option<EnvironmentView>,
    /// The action running for each process, by name.
    pub running: HashMap<String, ProcessAction>,
    /// Why the core refused the action last chosen, until another is.
    pub problem: Option<String>,
    /// The process whose logs the user chose to see.
    pub chosen_process: Option<String>,
    /// How many times the core reported the environment stopped.
    pub stops: u32,
}

/// The session whose environment `event` changed: its processes, its status or its setup
/// steps, as the macOS app reads them.
pub(crate) fn changed_environment(event: &EventView) -> Option<&str> {
    match event {
        EventView::SessionCreated { session }
        | EventView::SessionStatusChanged { session, .. }
        | EventView::ProcessStarted { session, .. }
        | EventView::ProcessCrashed { session, .. }
        | EventView::ProcessGaveUp { session, .. }
        | EventView::ProcessStopped { session, .. }
        | EventView::SetupStepStarted { session, .. }
        | EventView::SetupStepFinished { session, .. }
        | EventView::SetupStepFailed { session, .. } => Some(session),
        EventView::ProjectAdded { .. }
        | EventView::MainCheckoutUrlChanged { .. }
        | EventView::ProjectRemoved { .. }
        | EventView::SessionCut { .. }
        | EventView::SessionKept { .. }
        | EventView::SessionEnded { .. }
        | EventView::AgentStarted { .. }
        | EventView::AgentExited { .. }
        | EventView::AgentStateChanged { .. }
        | EventView::ShellStarted { .. }
        | EventView::ShellExited { .. }
        | EventView::ChangesUpdated { .. } => None,
    }
}

impl EnvironmentTab {
    /// The tab of the session `session` names, with what the model kept of it; `None` until
    /// the core was read.
    pub(crate) fn of(session: &str, memory: &EnvironmentMemory) -> Option<Self> {
        let view = memory.view.as_ref()?;
        let is_up = view.can_stop;
        let empty_notice = view.processes.is_empty().then(|| {
            if view.status == SessionStatus::Creating {
                "No processes yet."
            } else {
                "No processes: the config names none."
            }
            .to_owned()
        });
        let has = |name: &&String| view.processes.iter().any(|process| process.name == **name);
        let shown_process = memory
            .chosen_process
            .as_ref()
            .filter(has)
            .or_else(|| view.routed_process.as_ref().filter(has))
            .or_else(|| view.processes.first().map(|process| &process.name))
            .cloned();
        let logs = shown_process
            .as_ref()
            .filter(|_| is_up)
            .map(|process| LogsId {
                session: session.to_owned(),
                process: process.clone(),
                run: memory.stops,
            });
        Some(Self {
            session: session.to_owned(),
            processes: view
                .processes
                .iter()
                .map(|process| {
                    let running = memory.running.get(&process.name).copied();
                    ProcessRow::of(process, is_up, running)
                })
                .collect(),
            empty_notice,
            is_up,
            logs_notice: (!is_up)
                .then(|| "Logs are kept only while the environment runs.".to_owned()),
            shown_process,
            logs,
            problem: memory.problem.clone(),
        })
    }

    /// Its row of the process `name`, if it lists it.
    pub fn process(&self, name: &str) -> Option<&ProcessRow> {
        self.processes.iter().find(|row| row.name == name)
    }
}

impl ProcessRow {
    /// What a screen reader reads for its row: its name, its state (which the row shows by
    /// colour too), its port and its note.
    pub fn label(&self) -> String {
        let port = format!("port {}", self.port.trim_start_matches(':'));
        let mut parts = vec![self.name.as_str(), self.state.as_str(), port.as_str()];
        parts.extend(self.note.as_deref());
        parts.join(", ")
    }

    /// The row of `process`, in an environment that `is_up` or not, while `running` runs
    /// for it.
    fn of(process: &ProcessView, is_up: bool, running: Option<ProcessAction>) -> Self {
        // While its action runs, where it is going, rather than where the core's events
        // say it passes on the way.
        let (state, colour) = match (running, &process.state) {
            (Some(ProcessAction::Restart | ProcessAction::Start), _) => {
                ("Starting", StateColour::Blue)
            }
            (Some(ProcessAction::Stop), _) => ("Stopping", StateColour::Blue),
            (None, ProcessStateView::Running) => ("Running", StateColour::Green),
            (None, ProcessStateView::Crashed { .. }) => ("Crashed", StateColour::Red),
            (None, ProcessStateView::GaveUp { .. }) => ("Gave up", StateColour::Red),
            (None, ProcessStateView::Stopped) => ("Stopped", StateColour::Grey),
        };
        // Not when it starts again: the wait it said is gone by the next read.
        let note = match &process.state {
            _ if running.is_some() => None,
            ProcessStateView::Crashed {
                status, crashes, ..
            } if *crashes > 1 => Some(format!(
                "Crashed {crashes} times in a row ({status}) \u{b7} starts again on its own"
            )),
            ProcessStateView::Crashed { status, .. } => {
                Some(format!("Crashed ({status}) \u{b7} starts again on its own"))
            }
            ProcessStateView::GaveUp { status, .. } => {
                Some(format!("Gave up ({status}) \u{b7} Start to try again"))
            }
            ProcessStateView::Running | ProcessStateView::Stopped => None,
        };
        // A crashed process starts again on its own: Stop keeps it down.
        let actions = match &process.state {
            ProcessStateView::Running | ProcessStateView::Crashed { .. } => {
                vec![ProcessAction::Restart, ProcessAction::Stop]
            }
            ProcessStateView::GaveUp { .. } | ProcessStateView::Stopped => {
                vec![ProcessAction::Restart, ProcessAction::Start]
            }
        };
        Self {
            name: process.name.clone(),
            command: process
                .command
                .clone()
                .unwrap_or_else(|| "\u{2014}".to_owned()),
            port: format!(":{}", process.port),
            state: state.to_owned(),
            colour,
            note,
            actions,
            can_act: is_up && running.is_none(),
        }
    }
}
