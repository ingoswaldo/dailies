//! The selected session's Agent tab: its agent card, with the agent's terminal and Stop
//! agent, Start agent, Resume agent (AG-7) or Start new conversation, worded as the macOS
//! app's, its session shell (TN-1), a worktree session's summary of its environment, and a
//! failed setup's box with Start agent anyway.

use std::path::{Path, PathBuf};

use dailies_core::view_models::{
    SessionModeView, SessionStatus, SessionView, StateSourceView, TerminalRunView,
};

use crate::environment_tab::process_state;
use crate::home::tilde;
use crate::state::StateColour;
use crate::terminal::{TerminalId, TerminalKind};

/// What the agent card offers for its agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentAction {
    /// Stops the running agent; the session's environment keeps running.
    Stop,
    /// Starts an agent that has never launched, with the session's first prompt.
    Start,
    /// Starts it again in its current conversation.
    Resume,
    /// Starts it in a fresh conversation, which the next Resume agent resumes.
    StartNewConversation,
}

impl AgentAction {
    /// Its button.
    pub fn title(self) -> &'static str {
        match self {
            Self::Stop => "Stop agent",
            Self::Start => "Start agent",
            Self::Resume => "Resume agent",
            Self::StartNewConversation => "Start new conversation",
        }
    }

    /// What choosing it does, for its button's tooltip.
    pub fn help(self) -> &'static str {
        match self {
            Self::Stop => "Stop the agent; the environment keeps running",
            Self::Start => "Start the agent with the session's first prompt",
            Self::Resume => "Start the agent again in its current conversation",
            Self::StartNewConversation => {
                "Start the agent in a new conversation, which Resume agent then resumes"
            }
        }
    }
}

/// What the selected session's Agent tab shows.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesAgentTabModel", nullable)]
pub struct AgentTab {
    /// `<project>/<slug>`.
    pub session: String,
    /// Its agent's card; `None` for a worktree session made without one.
    pub agent: Option<AgentCard>,
    pub shell: ShellCard,
    /// A worktree session's summary beside its terminals; `None` for a single session.
    pub summary: Option<SessionSummary>,
    /// While its setup failed: why, over its terminals.
    pub setup_failure: Option<SetupFailure>,
}

/// A worktree session's summary: its environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummary {
    /// Its processes, in the order it runs them.
    pub processes: Vec<SummaryProcess>,
    /// Its session database, when it has one of its own.
    pub database: Option<SummaryDatabase>,
}

/// A process in the summary: its state dot, name, port and process state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryProcess {
    pub name: String,
    pub port: u16,
    /// `Running`, `Crashed`, `Gave up` or `Stopped`.
    pub state: String,
    pub colour: StateColour,
}

impl SummaryProcess {
    /// What a screen reader reads for it: its name, its state (which the row shows by
    /// colour too) and its port.
    pub fn label(&self) -> String {
        format!("{}, {}, port {}", self.name, self.state, self.port)
    }
}

/// A session database in the summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryDatabase {
    /// Its file's name, or its name: `feat-cart.sqlite`.
    pub name: String,
    /// Its full path, `~` for the home folder, for the tooltip.
    pub path: String,
}

/// Why a worktree session's setup failed, in a box over its terminals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupFailure {
    /// The core's message.
    pub message: Option<String>,
    /// Start agent anyway can be chosen: the agent hasn't started.
    pub offers_start: bool,
    /// Why the core refused to start the agent, until another agent action is chosen.
    pub problem: Option<String>,
}

/// The session shell's card, under the agent's: a head over its terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellCard {
    /// `running`, `not started`, `exited (code 0)`.
    pub state: String,
    pub is_running: bool,
    /// Once it exited: `Shell exited (code 0)`.
    pub notice: Option<String>,
    /// New shell can be chosen: a running shell is the one to use.
    pub offers_new_shell: bool,
    /// Why the core refused to start it.
    pub problem: Option<String>,
    /// The terminal it shows; `None` until it has started in this host run.
    pub terminal: Option<TerminalId>,
}

/// The agent's card: its head, over its terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCard {
    /// `Claude Code`.
    pub name: String,
    /// Where it works: the session's worktree, or a single session's main checkout.
    pub working_directory: String,
    /// Where its agent state comes from, while it has one.
    pub state_source: Option<String>,
    /// While it isn't running: `Agent not started`, `Agent exited (code 1)`.
    pub notice: Option<String>,
    /// Its buttons, in the order they show.
    pub actions: Vec<AgentAction>,
    /// Why the core refused the action last chosen, until another is.
    pub problem: Option<String>,
    /// An action is running, so none can be chosen meanwhile.
    pub is_busy: bool,
    /// The terminal it shows; `None` until its agent has started in this host run.
    pub terminal: Option<TerminalId>,
}

impl AgentCard {
    /// Start agent or Resume agent, whichever it offers now.
    pub fn start_action(&self) -> Option<AgentAction> {
        self.actions
            .iter()
            .copied()
            .find(|action| matches!(action, AgentAction::Start | AgentAction::Resume))
    }
}

/// What the model keeps of a session's Agent tab between reads of the core.
#[derive(Debug, Clone, Default)]
pub(crate) struct TabMemory {
    /// How many times the core reported its agent started since the app read it first.
    pub agent_launch: u32,
    /// How many times the core reported its shell started since the app read it first.
    pub shell_launch: u32,
    /// Why the core refused the agent action last chosen.
    pub agent_problem: Option<String>,
    /// An agent action is running.
    pub is_agent_busy: bool,
    /// The app started its shell in this host run, so one that exited stays exited until
    /// New shell.
    pub is_shell_started: bool,
    pub is_shell_starting: bool,
    /// Why the core last refused to start its shell, and the session status it refused it
    /// in.
    pub shell_refusal: Option<(Option<SessionStatus>, String)>,
}

impl TabMemory {
    /// The core started its program in the terminal `kind` again.
    pub(crate) fn launched(&mut self, kind: TerminalKind) {
        match kind {
            TerminalKind::Agent => self.agent_launch += 1,
            TerminalKind::Shell => self.shell_launch += 1,
        }
    }

    /// Whether to start its shell, with the session in `status`: not once it was started in
    /// this host run or while it starts; after a refusal, only when `is_retry` is false or
    /// the status changed since.
    pub(crate) fn should_start_shell(&self, status: Option<SessionStatus>, is_retry: bool) -> bool {
        if self.is_shell_started || self.is_shell_starting {
            return false;
        }
        let refused_in_status = self
            .shell_refusal
            .as_ref()
            .is_some_and(|(refused_in, _)| *refused_in == status);
        !is_retry || !refused_in_status
    }
}

impl AgentTab {
    /// The tab of `session`, with what the model kept of it.
    pub(crate) fn of(session: &SessionView, state: &TabMemory) -> Self {
        let reference = session.reference();
        let setup_failure = (session.status == Some(SessionStatus::Failed)).then(|| SetupFailure {
            message: session.problem.clone(),
            offers_start: session
                .agent
                .as_ref()
                .is_some_and(|agent| agent.run == TerminalRunView::NotStarted),
            problem: state.agent_problem.clone(),
        });
        let agent = session.agent.as_ref().map(|agent| {
            let is_running = agent.run.is_running();
            let offers_start_anyway = setup_failure
                .as_ref()
                .is_some_and(|failure| failure.offers_start);
            let actions = if is_running {
                vec![AgentAction::Stop]
            } else if offers_start_anyway {
                // The Setup failed box offers Start agent anyway instead.
                Vec::new()
            } else {
                let start = if agent.resumes {
                    AgentAction::Resume
                } else {
                    AgentAction::Start
                };
                // Whenever the core offers one: after an error, a normal exit or Stop
                // agent.
                if agent.can_start_new_conversation {
                    vec![AgentAction::StartNewConversation, start]
                } else {
                    vec![start]
                }
            };
            let working_directory: PathBuf = session
                .worktree
                .clone()
                .or_else(|| session.main_checkout.clone())
                .unwrap_or_default();
            AgentCard {
                name: agent.name.clone(),
                working_directory: tilde(&working_directory, &glib::home_dir()),
                state_source: agent.state.as_ref().map(|state| {
                    match state.source {
                        StateSourceView::Hooks => "Agent state from its hooks",
                        StateSourceView::Guess => "Agent state guessed from output",
                    }
                    .to_owned()
                }),
                notice: (!is_running).then(|| notice("Agent", &agent.run)),
                actions,
                // While setup failed, the box says it.
                problem: state
                    .agent_problem
                    .clone()
                    .filter(|_| setup_failure.is_none()),
                is_busy: state.is_agent_busy,
                terminal: (agent.run != TerminalRunView::NotStarted).then(|| TerminalId {
                    session: reference.clone(),
                    kind: TerminalKind::Agent,
                    launch: state.agent_launch,
                }),
            }
        });
        let shell = &session.shell;
        let shell = ShellCard {
            state: state_of(shell),
            is_running: shell.is_running(),
            notice: matches!(shell, TerminalRunView::Exited { .. }).then(|| notice("Shell", shell)),
            offers_new_shell: !shell.is_running(),
            problem: state
                .shell_refusal
                .as_ref()
                .map(|(_, problem)| problem.clone()),
            terminal: (*shell != TerminalRunView::NotStarted).then(|| TerminalId {
                session: reference.clone(),
                kind: TerminalKind::Shell,
                launch: state.shell_launch,
            }),
        };
        Self {
            session: reference,
            agent,
            shell,
            summary: (session.mode == SessionModeView::Worktree)
                .then(|| SessionSummary::of(session)),
            setup_failure,
        }
    }
}

impl SessionSummary {
    fn of(session: &SessionView) -> Self {
        let processes = session
            .processes
            .iter()
            .map(|process| {
                let (state, colour) = process_state(&process.state);
                SummaryProcess {
                    name: process.name.clone(),
                    port: process.port,
                    state: state.to_owned(),
                    colour,
                }
            })
            .collect();
        // The core names a session database by its file's path.
        let database = session
            .owned
            .iter()
            .find(|owned| owned.kind == "database")
            .map(|database| {
                let path = Path::new(&database.name);
                SummaryDatabase {
                    name: path.file_name().map_or_else(
                        || database.name.clone(),
                        |name| name.to_string_lossy().into_owned(),
                    ),
                    path: tilde(path, &glib::home_dir()),
                }
            });
        Self {
            processes,
            database,
        }
    }
}

/// `Agent running`, `Shell not started`, `Agent exited (code 1)`.
fn notice(program: &str, run: &TerminalRunView) -> String {
    format!("{program} {}", state_of(run))
}

/// `running`, `not started`, `exited (code 0)`.
fn state_of(run: &TerminalRunView) -> String {
    match run {
        TerminalRunView::NotStarted => "not started".to_owned(),
        TerminalRunView::Running { .. } => "running".to_owned(),
        TerminalRunView::Exited {
            code: Some(code), ..
        } => format!("exited (code {code})"),
        TerminalRunView::Exited { code: None, status } => format!("exited ({status})"),
    }
}
