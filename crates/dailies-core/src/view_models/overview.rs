//! The overview: everything the sidebar and Home show, as one view model, so shells only
//! render it: they don't group, sort, filter or pick labels.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{AgentStateView, SessionStatus, SourcedStateView, StateSourceView, TerminalRunView};

/// Every project with its main checkout and sessions, and the sessions whose agent needs
/// input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverviewView {
    /// In the order they were added.
    pub projects: Vec<ProjectOverviewView>,
    /// Every session whose agent state is `needs input`, oldest first by when it entered
    /// that state.
    pub needing_input: Vec<NeedsInputView>,
}

/// A project, with its main checkout and its sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectOverviewView {
    pub name: String,
    /// Its stack preset's name; `None` without one, or when its config can't be read.
    pub preset: Option<String>,
    /// What its main checkout's database is, such as `MySQL on Sail` or `SQLite`, read from
    /// its env file; `None` when the config, the env file or the engine can't be read.
    pub database: Option<String>,
    /// Where its processes come from, such as `php artisan dev`; `None` when its config
    /// names neither a process source nor any `[processes]`.
    pub process_source: Option<String>,
    pub main_checkout: MainCheckoutView,
    /// Oldest first.
    pub sessions: Vec<SessionRowView>,
}

/// A project's main checkout, which the user runs (ADR-0004).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MainCheckoutView {
    pub path: PathBuf,
    /// Its current branch, read from git just now, or the short commit on a detached
    /// `HEAD`. `None` when git can't say, and `problem` says why.
    pub branch: Option<String>,
    pub problem: Option<String>,
    /// Its main checkout URL, if the user set one.
    pub url: Option<String>,
    /// What the sidebar shows for it: its URL's host if it has one, otherwise its branch,
    /// otherwise its problem.
    pub label: String,
}

/// One session, as a row of the sidebar and of its project's card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRowView {
    /// `<project>/<slug>`, the way calls name it.
    pub session: String,
    /// Its name: a worktree session's branch, or a single session's `<agent> on <branch>`.
    pub name: String,
    /// Its mode: `worktree` or `single`.
    pub mode: String,
    /// Its agent's name, or `No agent`.
    pub agent: String,
    /// What the row says under its name: its agent's name, then `· in the main checkout`
    /// for a single session.
    pub detail: String,
    /// Its session URL, once it has a route; a single session has none.
    pub url: Option<String>,
    pub state: RowStateView,
    /// Its pull request is merged, as the code host last said: the session is ready to
    /// Keep (RV-5).
    #[serde(default)]
    pub is_pull_request_merged: bool,
}

/// What a session row says about where the session is, and in which colour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowStateView {
    /// Such as `Working`, or `Needs input (guess)` for a guessed agent state.
    pub label: String,
    pub colour: ColourFamily,
    /// The label shows a guessed agent state.
    pub guess: bool,
}

impl RowStateView {
    /// The row state of a session in `status` whose agent is in `agent_state`. The first
    /// match wins: a status that needs attention, or is on its way, then the agent state,
    /// then the status.
    pub fn of(status: SessionStatus, agent_state: Option<&SourcedStateView>) -> Self {
        let plain = |label: &str, colour| Self {
            label: label.to_owned(),
            colour,
            guess: false,
        };
        match (status, agent_state) {
            (SessionStatus::Failed, _) => plain("Setup failed", ColourFamily::Red),
            (SessionStatus::Broken, _) => plain("Broken", ColourFamily::Red),
            (SessionStatus::Crashing, _) => plain("Crashing", ColourFamily::Red),
            (SessionStatus::Creating, _) => plain("Setting up", ColourFamily::Grey),
            (SessionStatus::Stopped, _) => plain("Stopped", ColourFamily::Grey),
            (SessionStatus::Running | SessionStatus::NoProcesses, Some(sourced)) => {
                Self::agent_state(sourced)
            }
            (SessionStatus::Running, None) => plain("Running", ColourFamily::Green),
            (SessionStatus::NoProcesses, None) => plain("No processes", ColourFamily::Grey),
        }
    }

    /// The row state of a single session, which has no session status, whose agent is in
    /// `run` and in `agent_state`: the agent state, then whether the agent runs.
    pub fn single(run: &TerminalRunView, agent_state: Option<&SourcedStateView>) -> Self {
        if let Some(sourced) = agent_state {
            return Self::agent_state(sourced);
        }
        let (label, colour) = match run {
            TerminalRunView::Running { .. } => ("Running", ColourFamily::Green),
            TerminalRunView::Exited { .. } => ("Agent exited", ColourFamily::Grey),
            TerminalRunView::NotStarted => ("Agent not started", ColourFamily::Grey),
        };
        Self {
            label: label.to_owned(),
            colour,
            guess: false,
        }
    }

    /// The row state that shows `sourced`, with the guess marker for a guess.
    fn agent_state(sourced: &SourcedStateView) -> Self {
        let (label, colour) = match sourced.state {
            AgentStateView::Working => ("Working", ColourFamily::Blue),
            AgentStateView::NeedsInput => ("Needs input", ColourFamily::Amber),
            AgentStateView::Done => ("Done", ColourFamily::Green),
            AgentStateView::Error => ("Agent error", ColourFamily::Red),
        };
        let guess = sourced.source == StateSourceView::Guess;
        Self {
            label: if guess {
                format!("{label} (guess)")
            } else {
                label.to_owned()
            },
            colour,
            guess,
        }
    }
}

/// The colour a row state shows in; each shell picks its own shade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColourFamily {
    Red,
    Amber,
    Green,
    Blue,
    Grey,
}

/// A session whose agent waits for the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeedsInputView {
    /// `<project>/<slug>`.
    pub session: String,
    pub project: String,
    /// The session's name: a worktree session's branch, or a single session's
    /// `<agent> on <branch>`.
    pub name: String,
    pub agent: String,
    /// The agent state is a guess.
    pub guess: bool,
    /// `<project> / <session> — <agent> needs your input`, or `may need` for a guess.
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_models::{
        AgentStateView, SessionStatus, SourcedStateView, StateSourceView, TerminalRunView,
    };

    fn hooks(state: AgentStateView) -> SourcedStateView {
        SourcedStateView {
            state,
            source: StateSourceView::Hooks,
        }
    }

    fn row(label: &str, colour: ColourFamily) -> RowStateView {
        RowStateView {
            label: label.to_owned(),
            colour,
            guess: false,
        }
    }

    #[test]
    fn a_session_status_that_needs_attention_wins_over_any_agent_state() {
        for state in [
            None,
            Some(hooks(AgentStateView::Working)),
            Some(hooks(AgentStateView::NeedsInput)),
            Some(hooks(AgentStateView::Done)),
            Some(hooks(AgentStateView::Error)),
        ] {
            for (status, expected) in [
                (
                    SessionStatus::Failed,
                    row("Setup failed", ColourFamily::Red),
                ),
                (SessionStatus::Broken, row("Broken", ColourFamily::Red)),
                (SessionStatus::Crashing, row("Crashing", ColourFamily::Red)),
                (
                    SessionStatus::Creating,
                    row("Setting up", ColourFamily::Grey),
                ),
                (SessionStatus::Stopped, row("Stopped", ColourFamily::Grey)),
            ] {
                assert_eq!(
                    RowStateView::of(status, state.as_ref()),
                    expected,
                    "{status:?} with {state:?}"
                );
            }
        }
    }

    #[test]
    fn otherwise_the_agent_state_shows() {
        for status in [SessionStatus::Running, SessionStatus::NoProcesses] {
            for (state, expected) in [
                (AgentStateView::Working, row("Working", ColourFamily::Blue)),
                (
                    AgentStateView::NeedsInput,
                    row("Needs input", ColourFamily::Amber),
                ),
                (AgentStateView::Done, row("Done", ColourFamily::Green)),
                (AgentStateView::Error, row("Agent error", ColourFamily::Red)),
            ] {
                assert_eq!(
                    RowStateView::of(status, Some(&hooks(state))),
                    expected,
                    "{status:?} with {state:?}"
                );
            }
        }
    }

    #[test]
    fn without_an_agent_state_the_session_status_shows() {
        assert_eq!(
            RowStateView::of(SessionStatus::Running, None),
            row("Running", ColourFamily::Green)
        );
        assert_eq!(
            RowStateView::of(SessionStatus::NoProcesses, None),
            row("No processes", ColourFamily::Grey)
        );
    }

    #[test]
    fn a_guessed_agent_state_carries_the_guess_marker() {
        let guessed = SourcedStateView {
            state: AgentStateView::NeedsInput,
            source: StateSourceView::Guess,
        };

        assert_eq!(
            RowStateView::of(SessionStatus::Running, Some(&guessed)),
            RowStateView {
                label: "Needs input (guess)".to_owned(),
                colour: ColourFamily::Amber,
                guess: true,
            }
        );
    }

    #[test]
    fn a_guess_shows_no_marker_when_the_session_status_wins() {
        let guessed = SourcedStateView {
            state: AgentStateView::Working,
            source: StateSourceView::Guess,
        };

        assert_eq!(
            RowStateView::of(SessionStatus::Stopped, Some(&guessed)),
            row("Stopped", ColourFamily::Grey)
        );
    }

    fn exited() -> TerminalRunView {
        TerminalRunView::Exited {
            code: Some(0),
            status: "exit code 0".to_owned(),
        }
    }

    #[test]
    fn a_single_session_without_an_agent_state_shows_whether_its_agent_runs() {
        for (run, expected) in [
            (
                TerminalRunView::Running { pid: 42 },
                row("Running", ColourFamily::Green),
            ),
            (exited(), row("Agent exited", ColourFamily::Grey)),
            (
                TerminalRunView::NotStarted,
                row("Agent not started", ColourFamily::Grey),
            ),
        ] {
            assert_eq!(RowStateView::single(&run, None), expected, "{run:?}");
        }
    }

    #[test]
    fn a_single_session_shows_its_agent_state() {
        for (state, expected) in [
            (AgentStateView::Working, row("Working", ColourFamily::Blue)),
            (
                AgentStateView::NeedsInput,
                row("Needs input", ColourFamily::Amber),
            ),
            (AgentStateView::Done, row("Done", ColourFamily::Green)),
            (AgentStateView::Error, row("Agent error", ColourFamily::Red)),
        ] {
            assert_eq!(
                RowStateView::single(&TerminalRunView::Running { pid: 42 }, Some(&hooks(state))),
                expected,
                "{state:?}"
            );
        }
        let guessed = SourcedStateView {
            state: AgentStateView::Done,
            source: StateSourceView::Guess,
        };
        assert_eq!(
            RowStateView::single(&exited(), Some(&guessed)),
            RowStateView {
                label: "Done (guess)".to_owned(),
                colour: ColourFamily::Green,
                guess: true,
            }
        );
    }
}
