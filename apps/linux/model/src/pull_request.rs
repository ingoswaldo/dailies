//! [`PullRequestBar`]: a worktree session's pull request in a `pull-request` project (RV-5),
//! under its header, as the macOS app's bar shows it: the chip `#12 · open`, which opens it
//! on the code host, and why it can't be shown. Dailies never polls the code host: the
//! model reads it when the session is selected and on Refresh. A merge project shows none.

use dailies_core::view_models::{
    LandingModeView, PullRequestStateView, PullRequestStatusView, PullRequestView, SessionView,
};

use crate::home::capitalised;
use crate::state::StateColour;

/// What the selected session's screen shows of its pull request.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesPullRequestBar", nullable)]
pub struct PullRequestBar {
    /// `<project>/<slug>`.
    pub session: String,
    /// The pull request, once a code host was read; `None` when the branch has none, or
    /// no `gh` or `glab` is logged in to the code host.
    pub chip: Option<PullRequestChip>,
    /// The core is reading it from the code host.
    pub is_reading: bool,
    /// Why it can't be shown, or why reading it failed.
    pub problem: Option<String>,
}

/// `#12 · open`, its dot in its state's colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestChip {
    /// `#12 · open`.
    pub label: String,
    /// `Pull request 12, open`.
    pub accessible_label: String,
    pub colour: StateColour,
    /// Its page on the code host.
    pub url: String,
    /// `Open the pull request on GitHub`.
    pub tooltip: String,
}

/// What the model keeps of a session's pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PullRequestMemory {
    /// What the core read last.
    pub status: Option<PullRequestStatusView>,
    /// Why reading it last failed.
    pub problem: Option<String>,
    pub is_reading: bool,
}

impl PullRequestBar {
    /// What `session`'s screen shows of its pull request, as `memory` has it; `None` until
    /// it was read, and in a merge project.
    pub(crate) fn of(session: &SessionView, memory: &PullRequestMemory) -> Option<Self> {
        let status = memory.status.as_ref()?;
        if status.landing != LandingModeView::PullRequest {
            return None;
        }
        // What the core just read, else what it recorded on the session, as when the code
        // host can't be reached; nothing once no `gh` or `glab` is logged in to it.
        let chip = status.code_host.as_deref().and_then(|code_host| {
            let pull_request = status
                .pull_request
                .as_ref()
                .or(session.pull_request.as_ref())?;
            Some(PullRequestChip::of(pull_request, code_host))
        });
        Some(Self {
            session: status.session.clone(),
            chip,
            is_reading: memory.is_reading,
            problem: memory
                .problem
                .clone()
                .or_else(|| status.problem.as_deref().map(capitalised)),
        })
    }
}

impl PullRequestChip {
    fn of(pull_request: &PullRequestView, code_host: &str) -> Self {
        let (state, colour) = match pull_request.state {
            PullRequestStateView::Open => ("open", StateColour::Green),
            PullRequestStateView::Draft => ("draft", StateColour::Grey),
            PullRequestStateView::Merged => ("merged", StateColour::Blue),
            PullRequestStateView::Closed => ("closed", StateColour::Red),
        };
        Self {
            label: format!("#{} \u{b7} {state}", pull_request.number),
            accessible_label: format!("Pull request {}, {state}", pull_request.number),
            colour,
            url: pull_request.url.clone(),
            tooltip: format!("Open the pull request on {code_host}"),
        }
    }
}
