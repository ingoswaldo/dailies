//! The quit confirmation: what closing the window asks before it stops the host
//! (ADR-0016), worded as the macOS app's.

use dailies_core::view_models::{QuitView, SessionStatus, SessionView, TerminalRunView};

use crate::core::CoreError;

/// What the quit confirmation says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuitConfirmation {
    pub heading: String,
    pub body: String,
    /// One line for each session that stops, saying what of it stops.
    pub sessions: Vec<String>,
}

impl QuitConfirmation {
    /// The confirmation for quitting while `stops` runs; `None` when nothing does, so
    /// quitting needn't ask.
    pub fn of(stops: &QuitView) -> Option<Self> {
        if stops.sessions.is_empty() {
            return None;
        }
        let mut body =
            String::from("Their processes stop now and start again when you open Dailies.");
        if stops.sessions.iter().any(has_agent_running) {
            body.push_str(" Their agents stop and don't start again on their own.");
        }
        if stops
            .sessions
            .iter()
            .any(|session| session.status == Some(SessionStatus::Creating))
        {
            body.push_str(" A setup still running stops, and its session fails.");
        }
        Some(Self {
            heading: format!(
                "Quit Dailies and stop {}?",
                counted(stops.sessions.len(), "session")
            ),
            body,
            sessions: stops.sessions.iter().map(quit_line).collect(),
        })
    }

    /// The confirmation for when the core couldn't say what runs, because of `error`.
    pub fn unknown(error: &CoreError) -> Self {
        Self {
            heading: "Quit Dailies?".to_owned(),
            body: format!(
                "Dailies couldn't list what is running ({error}). Quitting stops every session."
            ),
            sessions: Vec::new(),
        }
    }
}

/// Whether the session's environment is up: its processes stop.
fn has_environment_up(session: &SessionView) -> bool {
    matches!(
        session.status,
        Some(SessionStatus::Running | SessionStatus::Crashing)
    )
}

fn has_agent_running(session: &SessionView) -> bool {
    session
        .agent
        .as_ref()
        .is_some_and(|agent| matches!(agent.run, TerminalRunView::Running { .. }))
}

/// What quitting stops of `session`: `<project>/<slug>: <process>, <process>, agent
/// <name>`, or that its setup stops.
fn quit_line(session: &SessionView) -> String {
    let reference = session.reference();
    if session.status == Some(SessionStatus::Creating) {
        return format!("{reference}: its setup");
    }
    let mut names: Vec<String> = if has_environment_up(session) {
        session
            .processes
            .iter()
            .map(|process| process.name.clone())
            .collect()
    } else {
        Vec::new()
    };
    if has_agent_running(session)
        && let Some(agent) = &session.agent
    {
        names.push(format!("agent {}", agent.name));
    }
    if names.is_empty() {
        reference
    } else {
        format!("{reference}: {}", names.join(", "))
    }
}

/// `1 session`, `2 sessions`.
fn counted(count: usize, noun: &str) -> String {
    match count {
        0 => format!("no {noun}s"),
        1 => format!("1 {noun}"),
        _ => format!("{count} {noun}s"),
    }
}
