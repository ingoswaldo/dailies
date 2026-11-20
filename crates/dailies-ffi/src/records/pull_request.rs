//! A worktree session's pull request (RV-5), and what creating one sends, as `UniFFI`
//! records.

use dailies_core::{api, view_models};

/// How a project's worktree sessions reach their base branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LandingMode {
    /// Keep merges the session branch.
    Merge,
    /// The session branch is merged through a pull request, and Keep merges nothing.
    PullRequest,
}

impl From<view_models::LandingModeView> for LandingMode {
    fn from(view: view_models::LandingModeView) -> Self {
        match view {
            view_models::LandingModeView::Merge => Self::Merge,
            view_models::LandingModeView::PullRequest => Self::PullRequest,
        }
    }
}

/// The state of a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PullRequestState {
    Open,
    Draft,
    Merged,
    /// Closed without merging.
    Closed,
}

impl From<view_models::PullRequestStateView> for PullRequestState {
    fn from(view: view_models::PullRequestStateView) -> Self {
        match view {
            view_models::PullRequestStateView::Open => Self::Open,
            view_models::PullRequestStateView::Draft => Self::Draft,
            view_models::PullRequestStateView::Merged => Self::Merged,
            view_models::PullRequestStateView::Closed => Self::Closed,
        }
    }
}

/// A session branch's pull request, as its code host last said.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PullRequestView {
    pub number: u64,
    pub state: PullRequestState,
    /// Its page on the code host.
    pub url: String,
}

impl From<view_models::PullRequestView> for PullRequestView {
    fn from(view: view_models::PullRequestView) -> Self {
        Self {
            number: view.number,
            state: view.state.into(),
            url: view.url,
        }
    }
}

/// A worktree session's pull request, read from its code host just now.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PullRequestStatusView {
    pub session: String,
    /// In a merge project no code host is asked, and the rest is empty.
    pub landing: LandingMode,
    /// `GitHub` or `GitLab`; `None` without `gh` or `glab` logged in to it.
    pub code_host: Option<String>,
    pub pull_request: Option<PullRequestView>,
    /// Why Dailies can't show the pull request.
    pub problem: Option<String>,
    /// Create pull request, when it is offered.
    pub proposal: Option<PullRequestProposalView>,
}

impl From<view_models::PullRequestStatusView> for PullRequestStatusView {
    fn from(view: view_models::PullRequestStatusView) -> Self {
        Self {
            session: view.session,
            landing: view.landing.into(),
            code_host: view.code_host,
            pull_request: view.pull_request.map(Into::into),
            problem: view.problem,
            proposal: view.proposal.map(Into::into),
        }
    }
}

/// What Create pull request starts from.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PullRequestProposalView {
    pub title: String,
    pub body: String,
    pub base_branch: String,
    /// Why it can't be created.
    pub refused: Option<String>,
}

impl From<view_models::PullRequestProposalView> for PullRequestProposalView {
    fn from(view: view_models::PullRequestProposalView) -> Self {
        Self {
            title: view.title,
            body: view.body,
            base_branch: view.base_branch,
            refused: view.refused,
        }
    }
}

/// What the user chose for a new pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct NewPullRequest {
    pub title: String,
    pub body: String,
    pub draft: bool,
}

impl From<NewPullRequest> for api::NewPullRequest {
    fn from(new: NewPullRequest) -> Self {
        Self {
            title: Some(new.title),
            body: Some(new.body),
            draft: new.draft,
        }
    }
}
