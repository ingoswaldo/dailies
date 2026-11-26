//! The selected session's header: its name and row state, its setup progress while its
//! setup runs, and the session outcomes it offers (SE-8), worded as the macOS app's. Stop
//! and End ask first with an [`OutcomeConfirmation`]; Start doesn't.

use dailies_core::view_models::{
    OfferedOutcomeView, SessionModeView, SessionOutcomeView, SessionStatus, SessionView,
    TerminalRunView,
};

use crate::home::{capitalised, tilde};
use crate::host_model::Snapshot;
use crate::state::StateColour;

/// What the user can choose for a session: a session outcome, or Start, which brings a
/// stopped worktree session's environment back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, glib::Enum)]
#[enum_type(name = "DailiesSessionOutcome")]
pub enum SessionOutcome {
    Keep,
    Stop,
    Start,
    Cut,
    End,
}

impl From<SessionOutcomeView> for SessionOutcome {
    fn from(outcome: SessionOutcomeView) -> Self {
        match outcome {
            SessionOutcomeView::Keep => Self::Keep,
            SessionOutcomeView::Stop => Self::Stop,
            SessionOutcomeView::Start => Self::Start,
            SessionOutcomeView::Cut => Self::Cut,
            SessionOutcomeView::End => Self::End,
        }
    }
}

impl SessionOutcome {
    /// Its button. The ellipsis says a confirmation follows.
    pub fn title(self) -> &'static str {
        match self {
            Self::Keep => "Keep\u{2026}",
            Self::Stop => "Stop\u{2026}",
            Self::Start => "Start",
            Self::Cut => "Cut\u{2026}",
            Self::End => "End\u{2026}",
        }
    }

    /// What choosing it does, for its button's tooltip.
    fn help(self) -> &'static str {
        match self {
            Self::Keep => "Merge the branch into its base branch, then clean up",
            Self::Stop => {
                "Stop the agent and the environment, keeping the worktree, branch and session database"
            }
            Self::Start => "Start the environment again; the agent starts from its Agent tab",
            Self::Cut => {
                "Remove the session and everything Dailies created for it, without merging"
            }
            Self::End => "Stop the agent and leave the main checkout exactly as it is",
        }
    }

    /// Whether the Linux app offers it yet: Keep and Cut come with their dialogs.
    fn is_offered_here(self) -> bool {
        matches!(self, Self::Stop | Self::Start | Self::End)
    }

    /// What to tell the user once it is done to the session `name`.
    fn done(self, name: &str) -> String {
        match self {
            Self::Keep => format!("Kept {name}"),
            Self::Stop => format!("Stopped {name}"),
            Self::Start => format!("Started {name}"),
            Self::Cut => format!("Cut {name}"),
            Self::End => format!("Ended {name}"),
        }
    }
}

/// A session outcome the header offers, and whether it can be chosen now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedOutcome {
    pub outcome: SessionOutcome,
    /// `Stop…`, `Start` or `End…`.
    pub title: String,
    /// Why it can't be chosen yet, or else what it does.
    pub tooltip: String,
    /// The core offers it enabled, and none of the session's outcomes is running.
    pub is_enabled: bool,
}

impl OfferedOutcome {
    fn of(offered: &OfferedOutcomeView, is_running: bool) -> Self {
        let outcome = SessionOutcome::from(offered.outcome);
        let tooltip = offered
            .disabled
            .as_deref()
            .map_or_else(|| outcome.help().to_owned(), capitalised);
        Self {
            outcome,
            title: outcome.title().to_owned(),
            tooltip,
            is_enabled: offered.disabled.is_none() && !is_running,
        }
    }
}

/// What the selected session's header shows.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesSessionHeader", nullable)]
pub struct SessionHeader {
    /// `<project>/<slug>`.
    pub session: String,
    pub name: String,
    /// Its row state, as the core words its session status and its agent state.
    pub state: String,
    pub state_colour: StateColour,
    /// What its row says of its agent.
    pub detail: String,
    /// Why setup failed, why it is broken, or which of its processes crashed.
    pub problem: Option<String>,
    /// While its setup runs: the setup step the core last reported, and that its agent
    /// waits for it.
    pub setup: Option<String>,
    /// The outcomes it offers, in the order the core gives them.
    pub outcomes: Vec<OfferedOutcome>,
    /// Why the core refused the outcome last chosen, until another is.
    pub outcome_problem: Option<String>,
    /// It is a worktree session, with an environment of its own and so an Environment
    /// tab; a single session has neither.
    pub has_environment: bool,
}

impl SessionHeader {
    /// The header of the session `reference` names in `snapshot`, set up as far as
    /// `setup_step`, while `running` runs for it, after the core refused the last outcome
    /// with `outcome_problem`; `None` when the snapshot doesn't have it.
    pub(crate) fn of(
        snapshot: &Snapshot,
        reference: &str,
        setup_step: Option<&str>,
        running: Option<SessionOutcome>,
        outcome_problem: Option<&str>,
    ) -> Option<Self> {
        let session = snapshot.session(reference)?;
        let row = snapshot.row(reference);
        let setup = (session.status == Some(SessionStatus::Creating)).then(|| {
            let step = setup_step.map_or_else(
                || "files, dependencies, database and processes.".to_owned(),
                |step| format!("{step}\u{2026}"),
            );
            let agent = session
                .agent
                .as_ref()
                .map(|agent| format!(" {} starts once it's ready.", agent.name))
                .unwrap_or_default();
            format!("Setting up the environment: {step}{agent}")
        });
        Some(Self {
            session: reference.to_owned(),
            name: session.name.clone(),
            state: row.map(|row| row.state.label.clone()).unwrap_or_default(),
            state_colour: row.map(|row| row.state.colour.into()).unwrap_or_default(),
            detail: row.map(|row| row.detail.clone()).unwrap_or_default(),
            problem: session.problem.clone(),
            setup,
            outcomes: session
                .outcomes
                .iter()
                .filter(|offered| SessionOutcome::from(offered.outcome).is_offered_here())
                .map(|offered| OfferedOutcome::of(offered, running.is_some()))
                .collect(),
            outcome_problem: outcome_problem.map(str::to_owned),
            has_environment: session.mode == SessionModeView::Worktree,
        })
    }

    /// The outcome `outcome`, if the header offers it and it can be chosen now.
    pub fn can_choose(&self, outcome: SessionOutcome) -> bool {
        self.outcomes
            .iter()
            .any(|offered| offered.outcome == outcome && offered.is_enabled)
    }

    /// What to tell the user once `outcome` is done to it.
    pub(crate) fn done(&self, outcome: SessionOutcome) -> String {
        outcome.done(&self.name)
    }
}

/// What Stop and End ask before they stop anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeConfirmation {
    /// `Stop feat-cart?`
    pub heading: String,
    /// What comes before the lines, such as `This stops:`; may be empty.
    pub body: String,
    /// What it stops, and what it leaves.
    pub lines: Vec<String>,
    /// What stays.
    pub note: Option<String>,
    /// The confirming button: `Stop` or `End`.
    pub confirm: String,
    /// The confirming button is styled as destructive.
    pub is_destructive: bool,
}

impl OutcomeConfirmation {
    /// What choosing `outcome` for `session` asks first; `None` when it doesn't ask.
    /// Stopping and ending delete nothing, but the agent's terminal output is lost, so they
    /// always ask.
    pub fn of(outcome: SessionOutcome, session: &SessionView) -> Option<Self> {
        match outcome {
            SessionOutcome::Stop => Some(Self::stop(session)),
            SessionOutcome::End => Some(Self::end(session)),
            // Start doesn't ask; Keep and Cut have their own dialogs.
            SessionOutcome::Start | SessionOutcome::Keep | SessionOutcome::Cut => None,
        }
    }

    fn stop(session: &SessionView) -> Self {
        let mut lines = Vec::new();
        if let Some(agent) = running_agent(session) {
            lines.push(format!(
                "Its agent, {agent}, and its terminal output is lost"
            ));
        }
        if is_running(&session.shell) {
            lines.push("Its shell, and anything running in it".to_owned());
        }
        let processes: Vec<_> = session
            .processes
            .iter()
            .map(|process| process.name.as_str())
            .collect();
        lines.push(if processes.is_empty() {
            "Its processes".to_owned()
        } else {
            format!("Its processes: {}", processes.join(", "))
        });
        if let Some(url) = &session.url {
            lines.push(format!(
                "Its session URL {}, which stops answering",
                without_scheme(url)
            ));
        }
        Self {
            heading: format!("Stop {}?", session.name),
            body: "This stops:".to_owned(),
            lines,
            note: Some(
                "The worktree, branch and session database are kept. Start brings the \
                 environment back; the agent starts from its Agent tab."
                    .to_owned(),
            ),
            confirm: "Stop".to_owned(),
            is_destructive: false,
        }
    }

    fn end(session: &SessionView) -> Self {
        let mut lines = vec![if running_agent(session).is_some() {
            "Its agent stops and its terminal output is lost.".to_owned()
        } else {
            "Its agent isn't running.".to_owned()
        }];
        if is_running(&session.shell) {
            lines.push("Its shell closes and its output is lost.".to_owned());
        }
        lines.push("The session leaves Dailies.".to_owned());
        if let Some(main_checkout) = &session.main_checkout {
            lines.push(format!(
                "The main checkout {} stays exactly as it is: its files, branch and \
                 uncommitted changes.",
                tilde(main_checkout, &glib::home_dir())
            ));
        }
        Self {
            heading: format!("End {}?", session.name),
            body: String::new(),
            lines,
            note: None,
            confirm: "End".to_owned(),
            is_destructive: true,
        }
    }
}

/// The name of the session's agent, while it runs.
fn running_agent(session: &SessionView) -> Option<&str> {
    session
        .agent
        .as_ref()
        .filter(|agent| is_running(&agent.run))
        .map(|agent| agent.name.as_str())
}

fn is_running(run: &TerminalRunView) -> bool {
    matches!(run, TerminalRunView::Running { .. })
}

/// `https://feat-cart.shop.localhost:7443` → `feat-cart.shop.localhost:7443`.
fn without_scheme(url: &str) -> &str {
    url.split_once("://").map_or(url, |(_, rest)| rest)
}
