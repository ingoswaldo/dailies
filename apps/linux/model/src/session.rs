//! The selected session's header: where it sits, its name, mode and row state, its setup
//! progress while its setup runs, its session URL or a single session's main checkout URL
//! and Open in editor, a single session's info bar, and the session outcomes it offers
//! (SE-8), worded as the macOS app's. Stop and End ask first with an
//! [`OutcomeConfirmation`]; Start doesn't.

use dailies_core::view_models::{
    OfferedOutcomeView, SessionModeView, SessionOutcomeView, SessionStatus, SessionView,
    TerminalRunView,
};

use crate::home::{capitalised, tilde};
use crate::host_model::Snapshot;
use crate::state::{StateColour, without_scheme};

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
    /// Where it sits, over its name, before the branch it names: `shop / worktree session ·
    /// base branch`, or `shop / single session · in the main checkout on`.
    pub crumb: String,
    /// The branch the crumb ends with, in monospace: a worktree session's base branch, or
    /// the main checkout's branch a single session works on.
    pub crumb_branch: Option<String>,
    /// `Worktree` or `Single`.
    pub mode: String,
    /// Its row state, as the core words its session status and its agent state.
    pub state: String,
    pub state_colour: StateColour,
    /// What its row says of its agent.
    pub detail: String,
    /// Why it is broken, or which of its processes crashed. Why setup failed shows on its
    /// Agent tab instead.
    pub problem: Option<String>,
    /// A single session's info bar: what it is, and what End does.
    pub info: Option<String>,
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
    /// What its Open in browser opens in the browser setting's browser: a worktree
    /// session's session URL without its scheme, `feat-cart.shop.localhost:7443`, or a
    /// single session's project's main checkout URL.
    pub url: Option<String>,
    /// Its URL is its project's main checkout URL, a single session's, not a session URL.
    pub is_main_checkout_url: bool,
    /// What Open in editor opens: the worktree, or a single session's main checkout.
    pub editor_tooltip: String,
    /// Why the core refused to open it in the browser or the editor, until an open goes
    /// through.
    pub open_problem: Option<String>,
}

/// What the model keeps of a session for its header, besides the snapshot.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct HeaderState<'a> {
    /// The setup step the core last reported.
    pub setup_step: Option<&'a str>,
    /// The outcome running for it.
    pub running: Option<SessionOutcome>,
    /// Why the core refused the outcome last chosen.
    pub outcome_problem: Option<&'a str>,
    /// Why the core refused to open it last.
    pub open_problem: Option<&'a str>,
}

impl SessionHeader {
    /// The header of the session `reference` names in `snapshot`, with what the model keeps
    /// of it in `state`; `None` when the snapshot doesn't have it.
    pub(crate) fn of(snapshot: &Snapshot, reference: &str, state: HeaderState<'_>) -> Option<Self> {
        let HeaderState {
            setup_step,
            running,
            outcome_problem,
            open_problem,
        } = state;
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
        let (crumb, crumb_branch, mode) = match session.mode {
            SessionModeView::Worktree => match &session.base_branch {
                Some(base) => (
                    format!("{} / worktree session \u{b7} base branch", session.project),
                    Some(base.clone()),
                    "Worktree",
                ),
                None => (
                    format!("{} / worktree session", session.project),
                    None,
                    "Worktree",
                ),
            },
            SessionModeView::Single => (
                format!(
                    "{} / single session \u{b7} in the main checkout on",
                    session.project
                ),
                Some(session.branch.clone()),
                "Single",
            ),
        };
        let info = session.main_checkout.as_deref().map(|main_checkout| {
            format!(
                "No environment of its own: the agent works in {}, which you run yourself. \
                 End stops the agent and leaves the main checkout exactly as it is.",
                tilde(main_checkout, &glib::home_dir())
            )
        });
        let has_failed_setup = session.status == Some(SessionStatus::Failed);
        Some(Self {
            session: reference.to_owned(),
            name: session.name.clone(),
            crumb,
            crumb_branch,
            mode: mode.to_owned(),
            state: row.map(|row| row.state.label.clone()).unwrap_or_default(),
            state_colour: row.map(|row| row.state.colour.into()).unwrap_or_default(),
            detail: row.map(|row| row.detail.clone()).unwrap_or_default(),
            problem: session.problem.clone().filter(|_| !has_failed_setup),
            info: info.filter(|_| session.mode == SessionModeView::Single),
            setup,
            outcomes: session
                .outcomes
                .iter()
                .map(|offered| OfferedOutcome::of(offered, running.is_some()))
                .collect(),
            outcome_problem: outcome_problem.map(str::to_owned),
            has_environment: session.mode == SessionModeView::Worktree,
            url: match session.mode {
                SessionModeView::Worktree => session
                    .url
                    .as_deref()
                    .map(|url| without_scheme(url).to_owned()),
                SessionModeView::Single => snapshot
                    .project(&session.project)
                    .and_then(|project| project.main_checkout.url.clone()),
            },
            is_main_checkout_url: session.mode == SessionModeView::Single,
            editor_tooltip: match session.mode {
                SessionModeView::Worktree => "Open the worktree in your editor",
                SessionModeView::Single => "Open the main checkout in your editor",
            }
            .to_owned(),
            open_problem: open_problem.map(str::to_owned),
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
