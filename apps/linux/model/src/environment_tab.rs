//! The selected worktree session's Environment tab (EN-9): its processes, each with its
//! process state, command and port and Restart, Stop or Start, worded as the macOS app's,
//! the logs of one of them, and its Database, Env values and Setup cards. While an action
//! runs, its process shows where it is going: Starting or Stopping.

use std::collections::HashMap;

use dailies_core::view_models::{
    EnvironmentView, EventView, ProcessStateView, ProcessView, SessionStatus,
};

use crate::database_card::DatabaseCard;
use crate::env_values_card::EnvValuesCard;
use crate::logs::LogsId;
use crate::setup_card::SetupCard;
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

/// What the Environment tab's status bar offers for the whole environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EnvironmentAction {
    /// Restarts every process on its port, even one stopped by hand.
    RestartAll,
    /// Stops its processes and its route; its agent keeps running.
    Stop,
    /// Starts it again, as starting the session does, but never its agent.
    Start,
}

impl EnvironmentAction {
    /// Its button's name.
    pub fn title(self) -> &'static str {
        match self {
            Self::RestartAll => "Restart all",
            Self::Stop => "Stop environment",
            Self::Start => "Start environment",
        }
    }

    /// What it does to each of the environment's processes, which their rows show while
    /// it runs.
    fn for_process(self) -> ProcessAction {
        match self {
            Self::RestartAll => ProcessAction::Restart,
            Self::Stop => ProcessAction::Stop,
            Self::Start => ProcessAction::Start,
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
    /// What its status bar says of the whole environment.
    pub status: EnvironmentStatus,
    /// Its session database, beside its processes.
    pub database: DatabaseCard,
    /// The env values Dailies wrote for it, under its database.
    pub env_values: EnvValuesCard,
    /// Its setup steps, under its env values.
    pub setup: SetupCard,
}

/// The Environment tab's status bar, as the macOS app's: how the environment runs and where
/// its config and processes come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentStatus {
    /// `Environment running · ready in 21 s · 2 of 3 processes running`.
    pub headline: String,
    /// The colour of its dot.
    pub colour: StateColour,
    /// `laravel preset · .dailies.toml · processes from php artisan dev`; empty when the
    /// core names none of them.
    pub origin: String,
    /// Why a crashing, broken or failed environment is so.
    pub problem: Option<String>,
    /// Its buttons, the ones the core says the environment's status allows: Restart all
    /// and Stop environment while it is up, Start environment while it is stopped.
    pub actions: Vec<EnvironmentAction>,
    /// Its actions can be chosen now: none of the tab's actions is running.
    pub can_act: bool,
}

/// One process, as its row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessRow {
    pub name: String,
    /// What it runs; `—` while its environment is down.
    pub command: String,
    pub port: u16,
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
    /// The action chosen for each process that the core hasn't done yet, by name.
    pub pending: HashMap<String, ProcessAction>,
    /// The action chosen for the whole environment that the core hasn't done yet.
    pub pending_environment: Option<EnvironmentAction>,
    /// Why the core refused the action last chosen, until another is.
    pub problem: Option<String>,
    /// The process whose logs the user chose to see.
    pub chosen_process: Option<String>,
    /// How many times the core reported the environment stopped.
    pub stops: u32,
    /// Why the core gave no connection URL when last asked, until it is asked again.
    pub database_problem: Option<String>,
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
                    let pending = memory.pending.get(&process.name).copied().or(memory
                        .pending_environment
                        .map(EnvironmentAction::for_process));
                    ProcessRow::of(process, is_up, pending)
                })
                .collect(),
            empty_notice,
            is_up,
            logs_notice: (!is_up)
                .then(|| "Logs are kept only while the environment runs.".to_owned()),
            shown_process,
            logs,
            problem: memory.problem.clone(),
            status: EnvironmentStatus::of(
                view,
                memory.pending.is_empty() && memory.pending_environment.is_none(),
            ),
            database: DatabaseCard::of(
                view.database.as_ref(),
                memory.database_problem.as_deref(),
                &glib::home_dir(),
            ),
            env_values: EnvValuesCard::of(view.env.as_ref()),
            setup: SetupCard::of(&view.setup_steps, view.ready_in_ms),
        })
    }

    /// Its row of the process `name`, if it lists it.
    pub fn process(&self, name: &str) -> Option<&ProcessRow> {
        self.processes.iter().find(|row| row.name == name)
    }
}

impl EnvironmentStatus {
    /// The status bar of `view`, whose actions `can_act` or not.
    fn of(view: &EnvironmentView, can_act: bool) -> Self {
        let (headline, colour) = match view.status {
            SessionStatus::Creating => ("Setting up the environment", StateColour::Blue),
            SessionStatus::Running => ("Environment running", StateColour::Green),
            SessionStatus::Crashing => ("Environment crashing", StateColour::Red),
            SessionStatus::NoProcesses => ("Environment up, with no processes", StateColour::Green),
            SessionStatus::Stopped => ("Environment stopped", StateColour::Grey),
            SessionStatus::Broken => ("Environment broken", StateColour::Red),
            SessionStatus::Failed => ("Setup failed", StateColour::Red),
        };
        let mut parts = vec![headline.to_owned()];
        if matches!(
            view.status,
            SessionStatus::Running | SessionStatus::Crashing
        ) && let Some(ready) = view.ready_in_ms
        {
            parts.push(format!("ready in {}", duration(ready)));
        }
        let all = view.processes.len();
        let running = usize::try_from(view.running_processes).unwrap_or(usize::MAX);
        if view.can_stop && running < all {
            parts.push(format!("{running} of {all} processes running"));
        }
        let mut origin: Vec<String> = view
            .preset
            .iter()
            .map(|preset| format!("{preset} preset"))
            .collect();
        origin.extend(view.config_files.iter().cloned());
        origin.extend(
            view.process_source
                .iter()
                .map(|source| format!("processes from {source}")),
        );
        let problem = match view.status {
            SessionStatus::Crashing | SessionStatus::Broken | SessionStatus::Failed => {
                view.problem.clone()
            }
            SessionStatus::Creating
            | SessionStatus::Running
            | SessionStatus::NoProcesses
            | SessionStatus::Stopped => None,
        };
        let mut actions = Vec::new();
        if view.can_stop {
            actions.extend([EnvironmentAction::RestartAll, EnvironmentAction::Stop]);
        }
        if view.can_start {
            actions.push(EnvironmentAction::Start);
        }
        Self {
            headline: parts.join(" \u{b7} "),
            colour,
            origin: origin.join(" \u{b7} "),
            problem,
            actions,
            can_act,
        }
    }
}

/// `milliseconds` as the macOS app words a duration: `850 ms`, `2.4 s`, `21 s`,
/// `1 min 5 s`: tenths of a second only under ten seconds.
pub(crate) fn duration(milliseconds: u64) -> String {
    match milliseconds {
        ..1_000 => format!("{milliseconds} ms"),
        1_000..10_000 => format!("{}.{} s", milliseconds / 1_000, milliseconds % 1_000 / 100),
        10_000..60_000 => format!("{} s", milliseconds / 1_000),
        _ => format!(
            "{} min {} s",
            milliseconds / 60_000,
            milliseconds % 60_000 / 1_000
        ),
    }
}

/// How a process state reads, and the colour it shows in: `Running`, `Crashed`, `Gave up`
/// or `Stopped`.
pub(crate) fn process_state(state: &ProcessStateView) -> (&'static str, StateColour) {
    match state {
        ProcessStateView::Running => ("Running", StateColour::Green),
        ProcessStateView::Crashed { .. } => ("Crashed", StateColour::Red),
        ProcessStateView::GaveUp { .. } => ("Gave up", StateColour::Red),
        ProcessStateView::Stopped => ("Stopped", StateColour::Grey),
    }
}

impl ProcessRow {
    /// What a screen reader reads for its row: its name, its state (which the row shows by
    /// colour too), its port and its note.
    pub fn label(&self) -> String {
        let port = format!("port {}", self.port);
        let mut parts = vec![self.name.as_str(), self.state.as_str(), port.as_str()];
        parts.extend(self.note.as_deref());
        parts.join(", ")
    }

    /// The row of `process`, in an environment that `is_up` or not, while `pending` runs
    /// for it.
    fn of(process: &ProcessView, is_up: bool, pending: Option<ProcessAction>) -> Self {
        // While its action runs, where it is going, rather than where the core's events
        // say it passes on the way.
        let (state, colour) = match (pending, &process.state) {
            (Some(ProcessAction::Restart | ProcessAction::Start), _) => {
                ("Starting", StateColour::Blue)
            }
            (Some(ProcessAction::Stop), _) => ("Stopping", StateColour::Blue),
            (None, state) => process_state(state),
        };
        // Not when it starts again: the wait it said is gone by the next read.
        let note = match &process.state {
            _ if pending.is_some() => None,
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
            port: process.port,
            state: state.to_owned(),
            colour,
            note,
            actions,
            can_act: is_up && pending.is_none(),
        }
    }
}
