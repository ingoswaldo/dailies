//! What the API returns: plain data for shells and clients, never domain types
//! (architecture §4.10).

mod keep;
mod overview;
mod pull_request;
mod review;
mod settings;

use std::collections::BTreeMap;
use std::path::PathBuf;

use dailies_agents::runner::TerminalRunner;
use dailies_domain::agent::{
    AgentDefinition, AgentOrigin, AgentState, PromptArgument, ResumeArgument, SourcedState,
    StateSource, built_ins,
};
use dailies_domain::database::DbRef;
use dailies_domain::environment::ProcessName;
use dailies_domain::events::{
    AgentChange, AgentEvent, ChangesEvent, Event, ProcessChange, ProcessEvent, ProjectChange,
    ProjectEvent, SessionChange, SessionEvent, SetupStepChange, SetupStepEvent, ShellChange,
    ShellEvent,
};
use dailies_domain::policies::destructive::{Commit, Listing, Loss};
use dailies_domain::policies::outcomes::{self, OfferedOutcome, SessionOutcome};
use dailies_domain::session::{self, OwnedResource, ResourceKind, SetupState};
use dailies_domain::session_url::SessionHost;
use dailies_domain::terminal::TerminalExit;
use serde::{Deserialize, Serialize};

use crate::procs::{Crash, LineSource, LogLine, ProcessGroup, ProcessState};
use crate::store::{ProjectRow, SessionAgent, SessionRecord, SingleRow, StepOutcome, StepRow};

pub use keep::*;
pub use overview::*;
pub use pull_request::*;
pub use review::*;
pub use settings::*;

/// A session: a worktree session, with its own branch, worktree and environment, or a
/// single session, whose agent works in the main checkout. A single session has none of
/// the worktree-only fields: no base branch, worktree, status, URL, processes or owned
/// resources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionView {
    pub project: String,
    pub slug: String,
    /// Its name: a worktree session's branch, or a single session's `<agent> on <branch>`.
    pub name: String,
    pub mode: SessionModeView,
    /// A worktree session's branch. A single session's is the main checkout's branch when
    /// it was created, or its short commit on a detached `HEAD`.
    pub branch: String,
    /// Worktree sessions only.
    pub base_branch: Option<String>,
    /// Worktree sessions only.
    pub worktree: Option<PathBuf>,
    /// Single sessions only: the main checkout their agent works in.
    pub main_checkout: Option<PathBuf>,
    /// Worktree sessions only.
    pub status: Option<SessionStatus>,
    /// Why setup failed, why the session is broken, or which of its processes crashed.
    pub problem: Option<String>,
    /// The session URL, once the session has a route.
    pub url: Option<String>,
    pub processes: Vec<ProcessView>,
    /// What Dailies created for the session, and what cutting it removes.
    pub owned: Vec<OwnedView>,
    /// The session's agent, if it has one; a single session always has one.
    #[serde(default)]
    pub agent: Option<SessionAgentView>,
    /// The session shell (TN-1): not started in this host run, running, or exited.
    #[serde(default)]
    pub shell: TerminalRunView,
    /// Keep merged the worktree session's branch, but couldn't remove all it chose to:
    /// keeping it again only retries the clean-up.
    #[serde(default)]
    pub is_merged: bool,
    /// The session outcomes it offers now (SE-8), in the order its screen shows them.
    #[serde(default)]
    pub outcomes: Vec<OfferedOutcomeView>,
    /// A worktree session's pull request, as its code host last said (RV-5); `None` until
    /// Dailies has seen one.
    #[serde(default)]
    pub pull_request: Option<PullRequestView>,
}

/// A session outcome a session offers, and whether it can be chosen now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedOutcomeView {
    pub outcome: SessionOutcomeView,
    /// Why it is offered but can't be chosen yet, such as `still being set up`; `None`
    /// when it can.
    #[serde(default)]
    pub disabled: Option<String>,
}

impl From<OfferedOutcome> for OfferedOutcomeView {
    fn from(offered: OfferedOutcome) -> Self {
        Self {
            outcome: offered.outcome.into(),
            disabled: offered.disabled.map(str::to_owned),
        }
    }
}

/// What the user can choose for a session: a session outcome, or Start, which brings a
/// stopped worktree session's environment back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionOutcomeView {
    Keep,
    Stop,
    Start,
    Cut,
    End,
}

impl From<SessionOutcome> for SessionOutcomeView {
    fn from(outcome: SessionOutcome) -> Self {
        match outcome {
            SessionOutcome::Keep => Self::Keep,
            SessionOutcome::Stop => Self::Stop,
            SessionOutcome::Start => Self::Start,
            SessionOutcome::Cut => Self::Cut,
            SessionOutcome::End => Self::End,
        }
    }
}

/// The views of the outcomes `session` offers now.
fn offered_outcomes(session: outcomes::Session) -> Vec<OfferedOutcomeView> {
    outcomes::offered(session)
        .into_iter()
        .map(OfferedOutcomeView::from)
        .collect()
}

/// The programs that ran last in a session's terminals, for its view: its agent and its
/// session shell, if they ran in this host run.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Terminals<'a> {
    pub(crate) agent: Option<&'a TerminalRunner>,
    pub(crate) shell: Option<&'a TerminalRunner>,
}

/// The two kinds of session (SE-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionModeView {
    Worktree,
    Single,
}

impl SessionModeView {
    /// `worktree` or `single`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Worktree => "worktree",
            Self::Single => "single",
        }
    }
}

impl From<session::SessionMode> for SessionModeView {
    fn from(mode: session::SessionMode) -> Self {
        match mode {
            session::SessionMode::Worktree => Self::Worktree,
            session::SessionMode::Single => Self::Single,
        }
    }
}

/// A session preview: what creating a session of a project with the choices made so far
/// would do, shown before anything is created.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionPreviewView {
    pub project: String,
    /// The effective config's `default_mode`, or a worktree session when it sets none.
    pub default_mode: SessionModeView,
    /// The mode previewed: the one chosen, or the default.
    pub mode: SessionModeView,
    /// The repository's local branches, by name, for a worktree session's base branch.
    pub base_branches: Vec<BaseBranchView>,
    /// The base branch a worktree session gets: the one chosen, or the default. `None`
    /// when there is a base branch problem.
    pub base_branch: Option<String>,
    /// Why there is no base branch: the one chosen or configured doesn't exist, or the
    /// main checkout is detached and none is chosen or configured.
    pub base_branch_problem: Option<String>,
    /// How a worktree session gets the branch typed, once one is typed and there is a
    /// base branch.
    pub branch: Option<BranchCheckView>,
    /// A worktree session's database; `None` when the config gives sessions none (no
    /// `[database] mode`), or can't be read.
    pub database: Option<DatabasePreviewView>,
    /// Why the database mode chosen can't be used: it isn't one, or the config gives
    /// sessions no database.
    pub database_problem: Option<String>,
    /// Every agent definition, built in first, each with where its command was found:
    /// one whose `found` is `None` isn't detected.
    pub agents: Vec<AgentView>,
    /// Why the agent chosen can't be the session's: unknown or not detected; or, for a
    /// single session, that it needs one.
    pub agent_problem: Option<String>,
    /// The main checkout, where a single session's agent works.
    pub main_checkout: PathBuf,
    /// The main checkout's branch, or its short commit on a detached `HEAD`: a single
    /// session's.
    pub main_checkout_branch: String,
    /// The project's single sessions that are active (SE-5), oldest first.
    pub active_single_sessions: Vec<ActiveSingleView>,
    /// The SE-5 warning, while another single session is active: creating one more needs
    /// the caller's acknowledgement.
    pub single_warning: Option<String>,
    /// Why a worktree session's setup would fail for its config, said as `dailies config
    /// show` says it: the config is invalid or unreadable, or the main checkout has a
    /// `.dailies.toml` the branch the worktree checks out doesn't.
    pub config_problem: Option<String>,
    /// What to know before the session runs the branch's own `.dailies.toml`, which differs
    /// from the main checkout's: creating it needs the caller's consent.
    #[serde(default)]
    pub config_warning: Option<String>,
    /// Whether creating the session in the mode previewed would be refused for none of
    /// the problems here. A single session while another is active still needs the
    /// caller's acknowledgement (SE-5), and a `config_warning` their consent.
    pub can_create: bool,
}

/// How a new worktree session gets its branch (SE-12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchCheckView {
    pub outcome: BranchOutcomeView,
    /// The remote a [`Remote`](BranchOutcomeView::Remote) branch comes from.
    pub remote: Option<String>,
    /// One line for the user: what creating does with the branch, or why it can't.
    pub message: String,
    /// The session URL the branch's slug gives; `None` for a problem.
    pub session_url: Option<String>,
    /// Another session of the project has the branch's slug, so a suffix is added to it.
    pub is_slug_suffixed: bool,
}

/// A worktree session's database (EN-3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabasePreviewView {
    /// The config's `[database] mode`: `shared`, `clone` or `empty`.
    pub default_mode: String,
    /// Where the default came from: the stack preset, `.dailies.toml` or
    /// `.dailies.local.toml`.
    pub default_origin: String,
    /// The mode previewed: the one chosen, or the default.
    pub mode: String,
    /// One line saying what setup does for the database in that mode, such as "Clones
    /// `shop` into `shop_feat_x` on 127.0.0.1:3306, then runs `php artisan migrate
    /// --force`." (without the backticks).
    pub description: String,
}

/// What creating does with a worktree session's branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchOutcomeView {
    /// A new branch from the base branch, which Dailies owns.
    New,
    /// An existing local branch, checked out as it is; Dailies doesn't own it.
    Local,
    /// A new local branch tracking a remote's branch, which Dailies owns.
    Remote,
    /// The session can't use the branch.
    Problem,
}

/// A local branch a worktree session can start from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseBranchView {
    pub name: String,
    /// The base branch when none is chosen: the config's `base_branch`, or else the main
    /// checkout's branch.
    pub is_default: bool,
}

impl SessionView {
    /// The view of `record`, whose processes run in `environment` when its environment is
    /// up, whose agent and session shell ran last in `terminals`, with the agent in
    /// `agent_state`, served by a proxy on `proxy_port`.
    pub(crate) fn new(
        record: &SessionRecord,
        environment: Option<&ProcessGroup>,
        terminals: Terminals<'_>,
        agent_state: Option<SourcedState>,
        proxy_port: u16,
    ) -> Self {
        let SessionRecord {
            row,
            owned,
            ports,
            order,
        } = record;
        let crashes = environment.map(ProcessGroup::crashes).unwrap_or_default();
        let domain_status = session_status(record, environment);
        let status = SessionStatus::from(domain_status);
        let url = owned
            .iter()
            .any(|resource| resource.kind == ResourceKind::Route)
            .then(|| SessionHost::new(&row.project.name, &row.slug).url(proxy_port));
        Self {
            project: row.project.name.to_string(),
            slug: row.slug.to_string(),
            name: row.branch.clone(),
            mode: SessionModeView::Worktree,
            branch: row.branch.clone(),
            base_branch: Some(row.base_branch.clone()),
            worktree: Some(row.worktree.clone()),
            main_checkout: None,
            status: Some(status),
            problem: row
                .setup_error
                .clone()
                .or_else(|| row.broken.clone())
                .or_else(|| crash_report(&crashes)),
            url,
            processes: process_views(ports, order, environment),
            owned: owned.iter().map(OwnedView::from).collect(),
            agent: row.agent.as_ref().map(|session_agent| {
                SessionAgentView::new(session_agent, terminals.agent, agent_state)
            }),
            shell: TerminalRunView::of(terminals.shell),
            is_merged: row.merged.is_some(),
            outcomes: offered_outcomes(outcomes::Session::Worktree {
                status: domain_status,
                is_merged: row.merged.is_some(),
            }),
            pull_request: row.pull_request.as_deref().map(PullRequestView::from),
        }
    }

    /// The view of the single session `row`, whose agent and session shell ran last in
    /// `terminals`, with the agent in `agent_state`.
    pub(crate) fn single(
        row: &SingleRow,
        terminals: Terminals<'_>,
        agent_state: Option<SourcedState>,
    ) -> Self {
        Self {
            project: row.project.name.to_string(),
            slug: row.slug.to_string(),
            name: row.name.clone(),
            mode: SessionModeView::Single,
            branch: row.branch.clone(),
            base_branch: None,
            worktree: None,
            main_checkout: Some(row.project.path.clone()),
            status: None,
            problem: None,
            url: None,
            processes: Vec::new(),
            owned: Vec::new(),
            agent: Some(SessionAgentView::new(
                &row.agent,
                terminals.agent,
                agent_state,
            )),
            shell: TerminalRunView::of(terminals.shell),
            is_merged: false,
            outcomes: offered_outcomes(outcomes::Session::Single),
            pull_request: None,
        }
    }

    /// `<project>/<slug>`, the way commands name the session.
    pub fn reference(&self) -> String {
        format!("{}/{}", self.project, self.slug)
    }
}

/// Each process of a session with `ports`, whose processes run in `environment` when its
/// environment is up: in the order they started, then any the environment doesn't run, in
/// `order`, the order they were last listed in.
pub(crate) fn process_views(
    ports: &BTreeMap<ProcessName, u16>,
    order: &[ProcessName],
    environment: Option<&ProcessGroup>,
) -> Vec<ProcessView> {
    let mut views: Vec<ProcessView> = environment
        .into_iter()
        .flat_map(ProcessGroup::processes)
        .map(|process| ProcessView {
            name: process.name().to_string(),
            port: process.port(),
            command: Some(process.command().to_owned()),
            state: ProcessStateView::from(process.state()),
            pid: process.pid(),
        })
        .collect();
    let listed = order.iter().filter(|name| ports.contains_key(*name));
    let unlisted = ports.keys().filter(|name| !order.contains(name));
    for name in listed.chain(unlisted) {
        if !views.iter().any(|view| view.name == name.as_str()) {
            views.push(ProcessView {
                name: name.to_string(),
                port: ports[name],
                command: None,
                state: ProcessStateView::Stopped,
                pid: None,
            });
        }
    }
    views
}

/// Where the session `record` holds is in its life, with its processes in `environment`
/// when its environment is up.
pub(crate) fn session_status(
    record: &SessionRecord,
    environment: Option<&ProcessGroup>,
) -> session::SessionStatus {
    use session::SessionStatus as Status;
    let row = &record.row;
    match (row.setup, environment) {
        (SetupState::Creating, _) => Status::Creating,
        (SetupState::Failed, _) => Status::Failed,
        (SetupState::Ready, Some(group)) if group.is_empty() => Status::NoProcesses,
        (SetupState::Ready, Some(group)) if !group.crashes().is_empty() => Status::Crashing,
        (SetupState::Ready, Some(_)) => Status::Running,
        (SetupState::Ready, None) if row.broken.is_some() => Status::Broken,
        (SetupState::Ready, None) => Status::Stopped,
    }
}

/// What `crashes` says about the processes that crashed: for each, how it ended, whether
/// it starts again on its own, and the last line it wrote. `None` when none crashed.
fn crash_report(crashes: &[(&ProcessName, Crash, Option<String>)]) -> Option<String> {
    if crashes.is_empty() {
        return None;
    }
    let mut lines = Vec::new();
    for (name, crash, last_line) in crashes {
        let next = if crash.gave_up {
            "its command wasn't found, so it stays down until it is restarted"
        } else {
            "it starts again on its own"
        };
        lines.push(format!("{name} crashed ({}); {next}", crash.status));
        if let Some(line) = last_line {
            lines.push(format!("  {line}"));
        }
    }
    Some(lines.join("\n"))
}

/// A session's agent (SE-10, AG-2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionAgentView {
    /// The key of its agent definition.
    pub key: String,
    /// The agent definition's name, or its key once the definition was removed.
    pub name: String,
    pub run: TerminalRunView,
    /// What the agent is doing (AG-5): while it runs, and after it exited on its own.
    /// `None` when it never started, or Dailies stopped it.
    #[serde(default)]
    pub state: Option<SourcedStateView>,
    /// Starting it resumes its conversation (AG-7): it has launched before, and its agent
    /// definition says how. The app's button reads Resume agent, not Start agent.
    #[serde(default)]
    pub resumes: bool,
    /// Start new conversation can be chosen: it has launched before and isn't running.
    #[serde(default)]
    pub can_start_new_conversation: bool,
}

impl SessionAgentView {
    fn new(
        agent: &SessionAgent,
        runner: Option<&TerminalRunner>,
        state: Option<SourcedState>,
    ) -> Self {
        let name = agent.custom_name.clone().unwrap_or_else(|| {
            built_ins()
                .into_iter()
                .find(|built_in| built_in.key == agent.key)
                .map_or_else(|| agent.key.to_string(), |built_in| built_in.name)
        });
        let run = TerminalRunView::of(runner);
        let is_running = matches!(run, TerminalRunView::Running { .. });
        Self {
            key: agent.key.to_string(),
            name,
            run,
            state: state.map(SourcedStateView::from),
            resumes: agent.launched && agent.resumable,
            can_start_new_conversation: agent.launched && !is_running,
        }
    }
}

/// An agent state with how it is known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcedStateView {
    pub state: AgentStateView,
    pub source: StateSourceView,
}

impl SourcedStateView {
    /// `working`, or `needs input (guess)` for a guessed state.
    pub fn describe(&self) -> String {
        match self.source {
            StateSourceView::Hooks => self.state.as_str().to_owned(),
            StateSourceView::Guess => format!("{} (guess)", self.state.as_str()),
        }
    }
}

impl From<SourcedState> for SourcedStateView {
    fn from(state: SourcedState) -> Self {
        Self {
            state: match state.state {
                AgentState::Working => AgentStateView::Working,
                AgentState::NeedsInput => AgentStateView::NeedsInput,
                AgentState::Done => AgentStateView::Done,
                AgentState::Error => AgentStateView::Error,
            },
            source: match state.source {
                StateSource::Hooks => StateSourceView::Hooks,
                StateSource::Guess => StateSourceView::Guess,
            },
        }
    }
}

/// What a session's agent is doing (AG-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStateView {
    Working,
    /// It waits for the user.
    NeedsInput,
    Done,
    Error,
}

impl AgentStateView {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::NeedsInput => "needs input",
            Self::Done => "done",
            Self::Error => "error",
        }
    }
}

/// How an agent state is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateSourceView {
    /// Reported by the agent's own hooks.
    Hooks,
    /// Guessed from the agent's output.
    Guess,
}

/// Whether the program in one of a session's terminals runs: its agent, or its session
/// shell.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TerminalRunView {
    /// It hasn't started in this host run. An agent also counts as not started again once
    /// its session's environment restarts.
    #[default]
    NotStarted,
    Running {
        pid: u32,
    },
    /// It exited, on its own or because it was stopped. `code` is `None` when a signal
    /// killed it; `status` says how it ended.
    Exited {
        code: Option<i32>,
        status: String,
    },
}

impl TerminalRunView {
    /// The view of the program that ran last in `runner`, if one did.
    fn of(runner: Option<&TerminalRunner>) -> Self {
        match runner {
            None => Self::NotStarted,
            Some(runner) => match runner.exit() {
                None => Self::Running { pid: runner.pid() },
                Some(exit) => Self::exited(&exit),
            },
        }
    }

    fn exited(exit: &TerminalExit) -> Self {
        Self::Exited {
            code: exit.code,
            status: exit.to_string(),
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running { .. })
    }

    /// `running`, `exited (exit code 0)`, `not started`.
    pub fn describe(&self) -> String {
        match self {
            Self::NotStarted => "not started".to_owned(),
            Self::Running { .. } => "running".to_owned(),
            Self::Exited { status, .. } => format!("exited ({status})"),
        }
    }
}

/// What a viewer reads from an agent terminal, as
/// [`Terminal::next`](crate::api::Terminal::next) delivers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalOutputView {
    /// Output, as the agent wrote it.
    Bytes(Vec<u8>),
    /// The agent exited; nothing follows. `code` is `None` when a signal killed it.
    Exited { code: Option<i32>, status: String },
}

/// Where a session is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    /// Setup is still running.
    Creating,
    /// Set up, with its processes started.
    Running,
    /// Set up and started, but at least one of its processes crashed and hasn't run for 10
    /// seconds since, or was given up on as starting it again can't help.
    Crashing,
    /// Set up, but its environment has no processes: its config names none.
    NoProcesses,
    /// Set up, but its environment isn't up: the user stopped it, or the host hasn't
    /// restored it yet.
    Stopped,
    /// Set up, but its environment can't start, as when its worktree was deleted by hand;
    /// cutting the session removes what is left.
    Broken,
    /// Setup failed; cutting the session removes what was created.
    Failed,
}

impl From<session::SessionStatus> for SessionStatus {
    fn from(status: session::SessionStatus) -> Self {
        use session::SessionStatus as Domain;
        match status {
            Domain::Creating => Self::Creating,
            Domain::Running => Self::Running,
            Domain::Crashing => Self::Crashing,
            Domain::NoProcesses => Self::NoProcesses,
            Domain::Stopped => Self::Stopped,
            Domain::Broken => Self::Broken,
            Domain::Failed => Self::Failed,
        }
    }
}

impl SessionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Creating => "creating",
            Self::Running => "running",
            Self::Crashing => "crashing",
            Self::NoProcesses => "no processes",
            Self::Stopped => "stopped",
            Self::Broken => "broken",
            Self::Failed => "failed",
        }
    }
}

/// What quitting the host stops (ADR-0001), for the user to confirm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuitView {
    /// Each session whose environment has processes up, with its processes, each session
    /// whose agent runs, single sessions included, and each session whose setup is running
    /// (status `creating`), which quitting makes fail. Empty when nothing runs, so quitting
    /// needn't ask.
    pub sessions: Vec<SessionView>,
}

/// One of a session's processes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessView {
    pub name: String,
    pub port: u16,
    /// What it runs, with its placeholders filled in; `None` while its environment is down.
    #[serde(default)]
    pub command: Option<String>,
    pub state: ProcessStateView,
    /// The process's id while it runs.
    pub pid: Option<u32>,
}

impl ProcessView {
    pub fn is_running(&self) -> bool {
        self.state == ProcessStateView::Running
    }
}

/// Where one process of an environment is (the glossary's process state).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ProcessStateView {
    Running,
    /// It crashed, and starts again on its own in `restart_in_ms`. `crashes` counts its
    /// crashes in a row; `last_line` is the last line it wrote.
    Crashed {
        status: String,
        crashes: u32,
        restart_in_ms: u64,
        last_line: Option<String>,
    },
    /// Its command wasn't found, so it stays down until it is started.
    GaveUp {
        status: String,
        last_line: Option<String>,
    },
    /// Stopped by the user, or because its environment is down.
    Stopped,
}

impl ProcessStateView {
    /// `running`, `crashed`, `gave up` or `stopped`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Crashed { .. } => "crashed",
            Self::GaveUp { .. } => "gave up",
            Self::Stopped => "stopped",
        }
    }
}

impl From<ProcessState> for ProcessStateView {
    fn from(state: ProcessState) -> Self {
        match state {
            ProcessState::Running { .. } => Self::Running,
            ProcessState::Crashed {
                status,
                crashes,
                restart_in,
                last_line,
            } => Self::Crashed {
                status,
                crashes,
                restart_in_ms: millis(restart_in),
                last_line,
            },
            ProcessState::GaveUp { status, last_line } => Self::GaveUp { status, last_line },
            ProcessState::Stopped => Self::Stopped,
        }
    }
}

/// `duration` in whole milliseconds.
fn millis(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Something that happened in the host (EN-9), as [`Core::subscribe`](crate::api::Core::subscribe)
/// delivers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventView {
    /// The project `project` was added.
    ProjectAdded { project: String },
    /// The main checkout URL of `project` was set to `url`, or cleared.
    MainCheckoutUrlChanged {
        project: String,
        url: Option<String>,
    },
    /// The project `project` was removed from Dailies.
    ProjectRemoved { project: String },
    /// The session `session` (`<project>/<slug>`) was created: a worktree session's setup
    /// starts, a single session's agent starts.
    SessionCreated { session: String },
    /// The session status of `session` changed to `status`.
    SessionStatusChanged {
        session: String,
        status: SessionStatus,
    },
    /// The worktree session `session` was cut, and is gone.
    SessionCut { session: String },
    /// The worktree session `session` was kept, and is gone.
    SessionKept { session: String },
    /// The single session `session` was ended, and is gone.
    SessionEnded { session: String },
    /// A process of `session` (`<project>/<slug>`) started, or started again.
    ProcessStarted {
        session: String,
        process: String,
        pid: u32,
    },
    /// A process exited, or couldn't start, without Dailies asking it to stop. It starts
    /// again in `restart_in_ms`; `crashes` counts its crashes in a row.
    ProcessCrashed {
        session: String,
        process: String,
        status: String,
        crashes: u32,
        restart_in_ms: u64,
    },
    /// A process exited in a way starting it again can't help, such as a command that
    /// wasn't found; it stays down until it is restarted.
    ProcessGaveUp {
        session: String,
        process: String,
        status: String,
    },
    /// Dailies stopped a process: to restart it, or because its environment stopped.
    ProcessStopped {
        session: String,
        process: String,
        status: String,
    },
    /// The agent of `session` started in its agent terminal.
    AgentStarted { session: String, pid: u32 },
    /// The agent of `session` exited, on its own or because it was stopped. `code` is
    /// `None` when a signal killed it; `status` says how it ended.
    AgentExited {
        session: String,
        code: Option<i32>,
        status: String,
    },
    /// The agent state of `session` changed: to `state`, or to none once Dailies stopped
    /// its agent.
    AgentStateChanged {
        session: String,
        state: Option<SourcedStateView>,
    },
    /// The session shell of `session` started.
    ShellStarted { session: String, pid: u32 },
    /// The session shell of `session` exited, on its own or because Dailies ended it.
    /// `code` is `None` when a signal killed it; `status` says how it ended.
    ShellExited {
        session: String,
        code: Option<i32>,
        status: String,
    },
    /// A setup step of the worktree session `session` started, while it is `creating`.
    /// `position` counts the session's steps from 0.
    SetupStepStarted {
        session: String,
        position: u32,
        label: String,
        detail: String,
    },
    /// A setup step finished after `took_ms`.
    SetupStepFinished {
        session: String,
        position: u32,
        label: String,
        detail: String,
        took_ms: u64,
    },
    /// A setup step failed with `error`, and setup with it.
    SetupStepFailed {
        session: String,
        position: u32,
        label: String,
        error: String,
    },
    /// Files in the checkout of `session` changed and settled, or its index, `HEAD` or
    /// branches did (RV-1): its uncommitted changes now list `uncommitted` files, and its
    /// branch changes `branch`, `None` for a single session or when they can't be read.
    ChangesUpdated {
        session: String,
        uncommitted: u32,
        branch: Option<u32>,
    },
}

impl From<SetupStepEvent> for EventView {
    fn from(event: SetupStepEvent) -> Self {
        let SetupStepEvent {
            session,
            position,
            label,
            change,
        } = event;
        let session = session.to_string();
        match change {
            SetupStepChange::Started { detail } => Self::SetupStepStarted {
                session,
                position,
                label,
                detail,
            },
            SetupStepChange::Finished { detail, took } => Self::SetupStepFinished {
                session,
                position,
                label,
                detail,
                took_ms: millis(took),
            },
            SetupStepChange::Failed { error } => Self::SetupStepFailed {
                session,
                position,
                label,
                error,
            },
        }
    }
}

impl From<Event> for EventView {
    fn from(event: Event) -> Self {
        match event {
            Event::Project(ProjectEvent { project, change }) => {
                let project = project.to_string();
                match change {
                    ProjectChange::Added => Self::ProjectAdded { project },
                    ProjectChange::MainCheckoutUrlChanged(url) => Self::MainCheckoutUrlChanged {
                        project,
                        url: url.map(|url| url.to_string()),
                    },
                    ProjectChange::Removed => Self::ProjectRemoved { project },
                }
            }
            Event::Session(SessionEvent { session, change }) => {
                let session = session.to_string();
                match change {
                    SessionChange::Created => Self::SessionCreated { session },
                    SessionChange::StatusChanged(status) => Self::SessionStatusChanged {
                        session,
                        status: status.into(),
                    },
                    SessionChange::Cut => Self::SessionCut { session },
                    SessionChange::Kept => Self::SessionKept { session },
                    SessionChange::Ended => Self::SessionEnded { session },
                }
            }
            Event::Process(event) => event.into(),
            Event::SetupStep(event) => event.into(),
            Event::Changes(ChangesEvent {
                session,
                uncommitted,
                branch,
            }) => Self::ChangesUpdated {
                session: session.to_string(),
                uncommitted,
                branch,
            },
            Event::Agent(AgentEvent { session, change }) => {
                let session = session.to_string();
                match change {
                    AgentChange::Started { pid } => Self::AgentStarted { session, pid },
                    AgentChange::Exited(exit) => Self::AgentExited {
                        session,
                        code: exit.code,
                        status: exit.to_string(),
                    },
                    AgentChange::StateChanged(state) => Self::AgentStateChanged {
                        session,
                        state: state.map(SourcedStateView::from),
                    },
                }
            }
            Event::Shell(ShellEvent { session, change }) => {
                let session = session.to_string();
                match change {
                    ShellChange::Started { pid } => Self::ShellStarted { session, pid },
                    ShellChange::Exited(exit) => Self::ShellExited {
                        session,
                        code: exit.code,
                        status: exit.to_string(),
                    },
                }
            }
        }
    }
}

impl From<ProcessEvent> for EventView {
    fn from(event: ProcessEvent) -> Self {
        let ProcessEvent {
            session,
            process,
            change,
        } = event;
        let (session, process) = (session.to_string(), process.to_string());
        match change {
            ProcessChange::Started { pid } => Self::ProcessStarted {
                session,
                process,
                pid,
            },
            ProcessChange::Crashed {
                status,
                crashes,
                restart_in,
            } => Self::ProcessCrashed {
                session,
                process,
                status,
                crashes,
                restart_in_ms: millis(restart_in),
            },
            ProcessChange::GaveUp { status } => Self::ProcessGaveUp {
                session,
                process,
                status,
            },
            ProcessChange::Stopped { status } => Self::ProcessStopped {
                session,
                process,
                status,
            },
        }
    }
}

/// Lines of a session's process logs (EN-9), oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogsView {
    pub lines: Vec<LogLineView>,
    /// What to ask for next to get only lines written after these: the number of the last
    /// line written so far.
    pub next: u64,
}

/// One line of a process's logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLineView {
    /// Counts up across the session's processes, in the order lines came.
    pub number: u64,
    pub process: String,
    pub source: LogSource,
    pub text: String,
}

/// Who wrote a log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogSource {
    /// The process, on its stdout or stderr.
    Process,
    /// Dailies, about the process: that it crashed, started again or stopped.
    Dailies,
}

impl From<LogLine> for LogLineView {
    fn from(line: LogLine) -> Self {
        Self {
            number: line.number,
            process: line.process.to_string(),
            source: match line.source {
                LineSource::Process => LogSource::Process,
                LineSource::Dailies => LogSource::Dailies,
            },
            text: line.text,
        }
    }
}

/// Something Dailies created for a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedView {
    /// `branch`, `worktree` or `route`.
    pub kind: String,
    /// The branch name, worktree path or session host.
    pub name: String,
}

impl From<&OwnedResource> for OwnedView {
    fn from(resource: &OwnedResource) -> Self {
        Self {
            kind: resource.kind.to_string(),
            name: resource.name.clone(),
        }
    }
}

/// A single session that was just ended, and is gone (SE-8). The main checkout is as its
/// agent left it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndedView {
    /// `<project>/<slug>`.
    pub session: String,
    /// Its name, `<agent> on <branch>`.
    pub name: String,
}

/// A single session that works in its project's main checkout, and does until it is ended
/// (SE-5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveSingleView {
    /// `<project>/<slug>`.
    pub session: String,
    /// Its name, `<agent> on <branch>`.
    pub name: String,
    /// Its agent's name.
    pub agent: String,
    pub is_agent_running: bool,
}

impl ActiveSingleView {
    /// The single session `row`, whose agent ran last in `agent`.
    pub(crate) fn new(row: &SingleRow, agent: Option<&TerminalRunner>) -> Self {
        let agent = SessionAgentView::new(&row.agent, agent, None);
        Self {
            session: row.reference().to_string(),
            name: row.name.clone(),
            agent: agent.name,
            is_agent_running: agent.run.is_running(),
        }
    }
}

/// What cutting a session removed, and what it couldn't.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutView {
    pub session: String,
    pub removed: Vec<OwnedView>,
    /// What the cut couldn't remove. Empty when it removed everything, and the session
    /// with it; otherwise the session stays, stopped, and cutting it again retries these.
    #[serde(default)]
    pub left: Vec<LeftView>,
    /// The session's branch, which the cut left as it existed before the session.
    #[serde(default)]
    pub kept_branch: Option<String>,
}

/// An owned resource a cut couldn't remove.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftView {
    pub resource: OwnedView,
    /// Why it couldn't be removed.
    pub problem: String,
}

/// The exact list of what cutting a session loses (NF-6), in the order the cut removes it.
/// Empty when Dailies created nothing for the session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LossesView {
    pub session: String,
    pub losses: Vec<LossView>,
    /// The session's branch, which the cut leaves: it existed before the session, so
    /// Dailies doesn't own it.
    #[serde(default)]
    pub kept_branch: Option<String>,
}

/// One thing cutting a session loses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LossView {
    /// The session URL stops answering.
    SessionUrl { url: String },
    /// The session database is deleted (SQLite, `name` is its file) or dropped (MySQL,
    /// `name` is the database on `server`).
    Database {
        engine: DatabaseEngine,
        name: String,
        server: Option<String>,
    },
    /// The worktree is removed, with these files' changes that aren't committed (ignored
    /// files aren't listed).
    Worktree {
        path: PathBuf,
        uncommitted: ListingView<String>,
    },
    /// The branch is deleted, with these commits that neither its base branch nor any
    /// remote branch has. The remote branches in `pushed` (`origin/feat-x`) stay on the
    /// remote, with any pull request.
    Branch {
        name: String,
        base_branch: String,
        lost: ListingView<CommitView>,
        #[serde(default)]
        pushed: Vec<String>,
    },
    /// An ownership record Dailies can't read; the cut tries to remove it all the same.
    Unreadable { resource: OwnedView },
}

/// What git could list about part of a session's work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ListingView<T> {
    Listed {
        items: Vec<T>,
    },
    /// Git couldn't say, for this reason; the cut loses whatever is there all the same.
    Unknown {
        problem: String,
    },
}

impl<T, U: Into<T>> From<Listing<U>> for ListingView<T> {
    fn from(listing: Listing<U>) -> Self {
        match listing {
            Listing::Listed(items) => Self::Listed {
                items: items.into_iter().map(Into::into).collect(),
            },
            Listing::Unknown(problem) => Self::Unknown { problem },
        }
    }
}

/// The engine of a session database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseEngine {
    Sqlite,
    Mysql,
}

impl From<dailies_domain::database::Engine> for DatabaseEngine {
    fn from(engine: dailies_domain::database::Engine) -> Self {
        match engine {
            dailies_domain::database::Engine::Sqlite => Self::Sqlite,
            dailies_domain::database::Engine::Mysql => Self::Mysql,
        }
    }
}

impl DatabaseEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "SQLite",
            Self::Mysql => "MySQL",
        }
    }
}

/// A commit on a session's branch that a cut loses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitView {
    /// The abbreviated hash.
    pub id: String,
    pub subject: String,
}

impl From<Commit> for CommitView {
    fn from(commit: Commit) -> Self {
        Self {
            id: commit.id,
            subject: commit.subject,
        }
    }
}

impl From<Loss> for LossView {
    fn from(loss: Loss) -> Self {
        match loss {
            Loss::SessionUrl(url) => Self::SessionUrl { url },
            Loss::Database(DbRef::SqliteFile(file)) => Self::Database {
                engine: DatabaseEngine::Sqlite,
                name: file.display().to_string(),
                server: None,
            },
            Loss::Database(DbRef::Mysql { server, name }) => Self::Database {
                engine: DatabaseEngine::Mysql,
                name,
                server: Some(server.to_string()),
            },
            Loss::Worktree { path, uncommitted } => Self::Worktree {
                path,
                uncommitted: uncommitted.into(),
            },
            Loss::Branch {
                name,
                base_branch,
                lost,
                pushed,
            } => Self::Branch {
                name,
                base_branch,
                lost: lost.into(),
                pushed,
            },
            Loss::Unreadable(resource) => Self::Unreadable {
                resource: OwnedView::from(&resource),
            },
        }
    }
}

/// A project's effective config (PR-5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigView {
    pub project: String,
    /// The effective config as TOML, each value followed by a comment naming where it came
    /// from: the stack preset, `.dailies.toml` or `.dailies.local.toml`.
    pub text: String,
    /// Where new worktree sessions won't read the config shown, why, and how to fix it.
    #[serde(default)]
    pub note: Option<String>,
}

/// A project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectView {
    pub name: String,
    /// The main checkout.
    pub path: PathBuf,
    /// Where the user's own setup serves the main checkout, if they said.
    #[serde(default)]
    pub main_checkout_url: Option<String>,
}

impl From<&ProjectRow> for ProjectView {
    fn from(project: &ProjectRow) -> Self {
        Self {
            name: project.name.to_string(),
            path: project.path.clone(),
            main_checkout_url: project.main_checkout_url.as_ref().map(ToString::to_string),
        }
    }
}

/// A project just added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddedProjectView {
    pub project: ProjectView,
    /// The `.dailies.toml` Dailies wrote into the main checkout, if it wrote one.
    #[serde(default)]
    pub written_file: Option<PathBuf>,
    /// Where new worktree sessions won't read the config, why, and how to fix it: the
    /// main checkout's `.dailies.toml` isn't committed.
    #[serde(default)]
    pub note: Option<String>,
}

/// A project preview: what adding a folder as a project would do, before anything is
/// stored or written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectPreviewView {
    /// The folder, canonical once it passes the folder check; as given otherwise.
    pub path: PathBuf,
    /// Why the folder can't be added: not a git repository, inside another one, already a
    /// project, or unreadable. When set, nothing below is.
    pub folder_problem: Option<String>,
    /// The name the project gets if the user gives none.
    pub suggested_name: Option<String>,
    /// Why the name the user gave can't be used: not a valid name, or taken.
    pub name_problem: Option<String>,
    /// The stack preset to preselect: `laravel` when the repository has `artisan` at its
    /// top.
    pub suggested_stack: Option<String>,
    /// The repository's `.dailies.toml`, or the draft adding would write.
    pub config_file: Option<ConfigFileView>,
    /// The effective config as `dailies config show` prints it, unless it is invalid.
    pub effective_config: Option<String>,
    /// Why the config is invalid or unreadable, as `dailies config show` says it.
    pub config_problem: Option<String>,
    /// What the folder showed, in order: the stack, the database, the processes and the
    /// dependencies, each left out when it wasn't found. Read from its files and the
    /// effective config, never by running a command. Empty with a folder or config problem.
    pub findings: Vec<FindingView>,
}

/// One thing a project preview found in the folder, and the evidence for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingView {
    /// Such as `Laravel 13` or `MySQL on Sail`.
    pub label: String,
    /// One line naming what showed it, such as `.env DB_HOST=mysql → 127.0.0.1:3306`.
    pub evidence: String,
}

/// A project preview's `.dailies.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigFileView {
    pub text: String,
    /// The repository has this file, so it is shown as is, and the preset and mode the
    /// user picks are ignored. Otherwise it is the draft, written only when not empty.
    pub is_existing: bool,
}

impl ConfigFileView {
    /// Whether adding the project writes this file.
    pub fn is_written(&self) -> bool {
        !self.is_existing && !self.text.is_empty()
    }
}

/// The local certificate authority, and what a trust step did with it (EN-6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustView {
    /// The certificate authority's certificate, the one browsers have to trust.
    pub certificate: PathBuf,
    pub outcome: TrustOutcome,
    /// Where the step trusted it, or removed it from.
    pub store: TrustStoreView,
    /// The command that does the same for the whole system, for tools that read only the
    /// system's store. It takes `sudo`, so Dailies leaves it to the user. `None` where the
    /// step already covers the system.
    pub system_command: Option<String>,
    /// The certificate authority was made by an older Dailies and can sign for any site, not
    /// only `localhost` names, so the user should replace it.
    #[serde(default)]
    pub should_replace: bool,
}

/// What a trust step did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TrustOutcome {
    /// It is trusted now.
    Trusted,
    /// It was trusted already, so nothing changed.
    AlreadyTrusted,
    /// It is no longer trusted, nor where trusting it put it.
    Removed,
    /// It wasn't trusted or where trusting it puts it, so there was nothing to remove.
    NotTrusted,
}

/// Where a trust step trusts the certificate authority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TrustStoreView {
    /// macOS: the user's login keychain.
    LoginKeychain,
    /// Linux: the user's NSS databases, the shared one Chrome and Chromium use and each
    /// Firefox profile's.
    NssDatabases { databases: Vec<PathBuf> },
}

/// An agent definition (AG-3), with where its command was found (AG-1): on the host's
/// `PATH`, or in the folders agent installers use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentView {
    /// How commands name the agent.
    pub key: String,
    pub name: String,
    /// One program: a bare name looked up on `PATH`, then in the folders agent installers
    /// use, or an absolute path.
    pub command: String,
    pub arguments: Vec<String>,
    /// How the agent takes a first prompt.
    pub prompt: PromptArgumentView,
    /// How the agent resumes its conversation (AG-7).
    #[serde(default)]
    pub resume: ResumeArgumentView,
    /// Defined by Dailies and read-only, rather than added by the user.
    pub built_in: bool,
    /// Where the command was found when the agents were listed; `None` when it wasn't, so
    /// the agent isn't detected.
    pub found: Option<PathBuf>,
}

impl AgentView {
    pub(crate) fn new(agent: &AgentDefinition, found: Option<PathBuf>) -> Self {
        Self {
            key: agent.key.to_string(),
            name: agent.name.clone(),
            command: agent.command.clone(),
            arguments: agent.arguments.clone(),
            prompt: PromptArgumentView::from(agent.prompt.as_ref()),
            resume: ResumeArgumentView::from(agent.resume.as_ref()),
            built_in: agent.origin == AgentOrigin::BuiltIn,
            found,
        }
    }
}

/// How an agent takes its first prompt on the command line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PromptArgumentView {
    /// It takes none: the agent starts without one.
    None,
    /// As its last argument.
    Positional,
    /// After `flag`.
    Flag { flag: String },
}

impl From<Option<&PromptArgument>> for PromptArgumentView {
    fn from(prompt: Option<&PromptArgument>) -> Self {
        match prompt {
            None => Self::None,
            Some(PromptArgument::Positional) => Self::Positional,
            Some(PromptArgument::Flag(flag)) => Self::Flag { flag: flag.clone() },
        }
    }
}

impl From<PromptArgumentView> for Option<PromptArgument> {
    fn from(prompt: PromptArgumentView) -> Self {
        match prompt {
            PromptArgumentView::None => None,
            PromptArgumentView::Positional => Some(PromptArgument::Positional),
            PromptArgumentView::Flag { flag } => Some(PromptArgument::Flag(flag)),
        }
    }
}

/// How an agent resumes its conversation (AG-7).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResumeArgumentView {
    /// It can't: the agent starts fresh every time.
    #[default]
    None,
    /// These arguments resume the latest conversation in the checkout.
    Latest { arguments: Vec<String> },
    /// Dailies picks the conversation's id: a launch that starts a conversation passes it
    /// after `start_flag`, and one that resumes it after `resume_flag`.
    Exact {
        start_flag: String,
        resume_flag: String,
    },
    /// The agent's hooks report its conversation's id: a launch that resumes it passes the
    /// id after `resume_flag`, and `without_id` when none was reported. Only a built-in
    /// agent has it.
    Reported {
        resume_flag: String,
        without_id: Vec<String>,
    },
}

impl From<Option<&ResumeArgument>> for ResumeArgumentView {
    fn from(resume: Option<&ResumeArgument>) -> Self {
        match resume {
            None => Self::None,
            Some(ResumeArgument::Latest(arguments)) => Self::Latest {
                arguments: arguments.clone(),
            },
            Some(ResumeArgument::Exact {
                start_flag,
                resume_flag,
                ..
            }) => Self::Exact {
                start_flag: start_flag.clone(),
                resume_flag: resume_flag.clone(),
            },
            Some(ResumeArgument::Reported {
                resume_flag,
                without_id,
            }) => Self::Reported {
                resume_flag: resume_flag.clone(),
                without_id: without_id.clone(),
            },
        }
    }
}

impl From<ResumeArgumentView> for Option<ResumeArgument> {
    fn from(resume: ResumeArgumentView) -> Self {
        match resume {
            ResumeArgumentView::None => None,
            ResumeArgumentView::Latest { arguments } => Some(ResumeArgument::Latest(arguments)),
            ResumeArgumentView::Exact {
                start_flag,
                resume_flag,
            } => Some(ResumeArgument::Exact {
                start_flag,
                resume_flag,
                latest: None,
            }),
            ResumeArgumentView::Reported {
                resume_flag,
                without_id,
            } => Some(ResumeArgument::Reported {
                resume_flag,
                without_id,
            }),
        }
    }
}

/// Everything the Environment tab shows of one worktree session (EN-9), as one view model:
/// the shells only render it. It can hold env values and setup details that carry
/// credentials, so it is never logged.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentView {
    /// `<project>/<slug>`.
    pub session: String,
    pub status: SessionStatus,
    /// Why setup failed, why the session is broken, or which of its processes crashed.
    pub problem: Option<String>,
    /// The stack preset's name, when the config names one.
    pub preset: Option<String>,
    /// The config files the project has: `.dailies.toml` in the session's worktree,
    /// `.dailies.local.toml` in the main checkout.
    pub config_files: Vec<String>,
    /// Where the last process listing came from: `php artisan dev`, `[processes]`, or the
    /// stack preset's defaults.
    pub process_source: Option<String>,
    /// How long setup took, from its first step's start to its last step's end; `None`
    /// until it is done, and for sessions made before setup steps were recorded.
    pub ready_in_ms: Option<u64>,
    /// In the order they were listed in.
    pub processes: Vec<ProcessView>,
    /// How many of `processes` run.
    pub running_processes: u32,
    /// Whether its environment is up, so it can be restarted or stopped, and its
    /// processes restarted, stopped or started one by one.
    pub can_stop: bool,
    /// Whether its environment is stopped, so it can be started.
    pub can_start: bool,
    /// The process the session URL routes to, when the environment has it.
    pub routed_process: Option<String>,
    /// `None` when the session's config gives it no database.
    pub database: Option<DatabaseView>,
    /// The env values Dailies wrote; `None` when it wrote none, or for sessions made before
    /// that was recorded.
    pub env: Option<EnvValuesView>,
    /// Empty for sessions made before setup steps were recorded.
    pub setup_steps: Vec<SetupStepView>,
}

impl std::fmt::Debug for EnvironmentView {
    /// Leaves out the env values and setup details, which can hold credentials.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvironmentView")
            .field("session", &self.session)
            .field("status", &self.status)
            .field("processes", &self.processes.len())
            .field("setup_steps", &self.setup_steps.len())
            .finish_non_exhaustive()
    }
}

/// A worktree session's database, as setup recorded it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseView {
    /// `None` for sessions made before it was recorded.
    pub engine: Option<DatabaseEngine>,
    /// The database's name, or the SQLite file's path. For a `shared` session, the main
    /// checkout's. `None` when setup didn't get as far as the database.
    pub name: Option<String>,
    /// `host:port` of the MySQL server; the database file for SQLite.
    pub server: Option<String>,
    /// `None` for sessions made before it was recorded.
    pub mode: Option<DatabaseModeView>,
    /// The main checkout's database a `clone` copied.
    pub source: Option<String>,
    /// The `[database] after` command that ran, as the config writes it.
    pub after: Option<String>,
    /// Dailies created it, so cutting the session removes it.
    pub is_owned: bool,
    /// The session has a database of its own, so it has a connection URL to copy.
    pub has_connection_url: bool,
}

/// How a worktree session got its database (EN-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseModeView {
    /// It uses the main checkout's database.
    Shared,
    /// Its session database started as a copy of the main checkout's.
    Clone,
    /// Its session database started empty.
    Empty,
}

impl DatabaseModeView {
    /// `shared`, `clone` or `empty`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Clone => "clone",
            Self::Empty => "empty",
        }
    }
}

impl From<dailies_domain::database::DatabaseMode> for DatabaseModeView {
    fn from(mode: dailies_domain::database::DatabaseMode) -> Self {
        use dailies_domain::database::DatabaseMode;
        match mode {
            DatabaseMode::Shared => Self::Shared,
            DatabaseMode::Clone => Self::Clone,
            DatabaseMode::Empty => Self::Empty,
        }
    }
}

/// The env values Dailies wrote to a session's env file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvValuesView {
    /// The env file, as the config names it, such as `.env`.
    pub file: String,
    /// Each key Dailies wrote, in order.
    pub values: Vec<EnvValueView>,
}

/// One env value Dailies wrote, next to the main checkout's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvValueView {
    pub key: String,
    /// What the worktree's env file holds now; `None` once the key is gone from it.
    pub session: Option<String>,
    /// What the main checkout's env file holds; `None` when it has no such key or file.
    pub main_checkout: Option<String>,
}

/// One step of a worktree session's setup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupStepView {
    /// From 0, in the order the steps ran.
    pub position: u32,
    pub label: String,
    pub detail: String,
    /// How long it took, once it ended.
    pub duration_ms: Option<u64>,
    pub outcome: SetupStepOutcome,
}

/// How a setup step ended, or that it is running.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum SetupStepOutcome {
    Running,
    Done,
    Failed { error: String },
}

impl From<&StepRow> for SetupStepView {
    fn from(step: &StepRow) -> Self {
        Self {
            position: step.position,
            label: step.label.clone(),
            detail: step.detail.clone(),
            duration_ms: step.finished_at.map(|finished| {
                millis(finished.duration_since(step.started_at).unwrap_or_default())
            }),
            outcome: match &step.outcome {
                StepOutcome::Running => SetupStepOutcome::Running,
                StepOutcome::Done => SetupStepOutcome::Done,
                StepOutcome::Failed(error) => SetupStepOutcome::Failed {
                    error: error.clone(),
                },
            },
        }
    }
}

/// How long the setup `steps` took: from the first one's start to the last one's end, once
/// every one is done.
pub(crate) fn ready_in(steps: &[StepRow]) -> Option<u64> {
    let first = steps.first()?;
    if steps.iter().any(|step| step.outcome != StepOutcome::Done) {
        return None;
    }
    let finished = steps.iter().filter_map(|step| step.finished_at).max()?;
    Some(millis(
        finished
            .duration_since(first.started_at)
            .unwrap_or_default(),
    ))
}
