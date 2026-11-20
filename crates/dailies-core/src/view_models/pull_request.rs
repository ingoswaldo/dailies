//! What pull requests return (RV-5): a session's pull request, as its code host last said,
//! and whether Dailies offers to create one.

use dailies_domain::pull_request::{LandingMode, PullRequest, PullRequestState};
use serde::{Deserialize, Serialize};

/// How a project's worktree sessions reach their base branch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LandingModeView {
    /// Keep merges the session branch.
    #[default]
    Merge,
    /// The session branch is merged through a pull request on the code host, and Keep
    /// merges nothing.
    PullRequest,
}

impl From<LandingMode> for LandingModeView {
    fn from(mode: LandingMode) -> Self {
        match mode {
            LandingMode::Merge => Self::Merge,
            LandingMode::PullRequest => Self::PullRequest,
        }
    }
}

/// A session branch's pull request, as its code host last said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestView {
    pub number: u64,
    pub state: PullRequestStateView,
    /// Its page on the code host.
    pub url: String,
}

impl From<&PullRequest> for PullRequestView {
    fn from(pull_request: &PullRequest) -> Self {
        Self {
            number: pull_request.number,
            state: pull_request.state.into(),
            url: pull_request.url.clone(),
        }
    }
}

/// The state of a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullRequestStateView {
    Open,
    Draft,
    Merged,
    /// Closed without merging.
    Closed,
}

impl From<PullRequestState> for PullRequestStateView {
    fn from(state: PullRequestState) -> Self {
        match state {
            PullRequestState::Open => Self::Open,
            PullRequestState::Draft => Self::Draft,
            PullRequestState::Merged => Self::Merged,
            PullRequestState::Closed => Self::Closed,
        }
    }
}

/// A worktree session's pull request, read from its code host just now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestStatusView {
    /// `<project>/<slug>`.
    pub session: String,
    /// In a merge project Dailies asks no code host, and every other field is empty.
    pub landing: LandingModeView,
    /// `GitHub` or `GitLab`: the code host whose program is logged in to the host of the
    /// branch's remote; `None` without one, when Dailies only pushes.
    pub code_host: Option<String>,
    /// The session branch's pull request, whoever opened it; `None` when it has none, or
    /// the code host couldn't be asked.
    pub pull_request: Option<PullRequestView>,
    /// Why Dailies can't show the pull request: no program logged in to the code host, or
    /// the code host couldn't be reached.
    pub problem: Option<String>,
    /// Create pull request, offered when the branch has none, or only one closed without
    /// merging.
    pub proposal: Option<PullRequestProposalView>,
}

/// What Create pull request starts from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestProposalView {
    /// The subject of the branch's only commit, else its name.
    pub title: String,
    /// The subjects of the branch's commits, one per line.
    pub body: String,
    /// The branch it targets: the session's base branch.
    pub base_branch: String,
    /// Why it can't be created, such as a remote without the base branch.
    pub refused: Option<String>,
}
