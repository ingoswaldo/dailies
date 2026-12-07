//! A session's changes (RV-1, RV-2): its uncommitted changes and, for a worktree session,
//! its branch changes, each file's diff, staging, discarding and committing its
//! uncommitted changes, and pushing its branch (RV-8). Dailies changes a checkout only
//! through these actions, when the user calls one, never on its own.

use dailies_domain::naming::SessionRef;

use serde::{Deserialize, Serialize};

use super::{ApiError, Core, parse};
use crate::view_models::{
    ChangesKindView, ChangesView, CommittedView, DiffView, PullRequestStatusView, PushedView,
};
use crate::workflows::{changes, pull_request, push};

/// What the user chose for a new pull request. A title or body left out is the proposed
/// one: the only commit's subject or the branch name, and the list of commits.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NewPullRequest {
    pub title: Option<String>,
    pub body: Option<String>,
    pub draft: bool,
}

impl Core {
    /// The `view` of the changes of the session `reference` (`<project>/<slug>`) names:
    /// each file with its kind, its line counts and, in the uncommitted view, its staging
    /// state, the totals, both views' file counts, and, in the branch view, the commits on
    /// the branch. A single session has only uncommitted changes, so its branch view is
    /// refused. A missing checkout, or a base branch that is gone, is the view's problem,
    /// not an error. Starts watching the checkout if nothing does.
    pub async fn changes(
        &self,
        reference: &str,
        view: ChangesKindView,
    ) -> Result<ChangesView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        changes::view(self, &reference, view.into()).await
    }

    /// The diff of `path`, a file the `view` of the changes of the session `reference`
    /// names lists: its hunks, with their lines and split rows, or that it is binary. Only
    /// the first 10,000 lines are kept.
    pub async fn file_diff(
        &self,
        reference: &str,
        view: ChangesKindView,
        path: &str,
    ) -> Result<DiffView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        changes::diff(self, &reference, view.into(), path).await
    }

    /// Stages `paths`, files the uncommitted changes of the session `reference` names list,
    /// or every one of them when `paths` is `None`. Any other path is refused, with nothing
    /// staged.
    pub async fn stage(&self, reference: &str, paths: Option<&[String]>) -> Result<(), ApiError> {
        let reference: SessionRef = parse(reference)?;
        changes::stage(self, &reference, paths).await
    }

    /// Takes `paths`, files the uncommitted changes of the session `reference` names list,
    /// or every one of them when `paths` is `None`, out of the index, leaving the files as
    /// they are. Any other path is refused, with nothing unstaged.
    pub async fn unstage(&self, reference: &str, paths: Option<&[String]>) -> Result<(), ApiError> {
        let reference: SessionRef = parse(reference)?;
        changes::unstage(self, &reference, paths).await
    }

    /// Returns `paths`, files the uncommitted changes of the session `reference` names
    /// list, to `HEAD`, which can't be undone: a tracked file's index and working tree, a
    /// staged new file removed and deleted, a rename's old path back and its new path gone,
    /// an untracked file deleted. Any other path is refused, with nothing discarded.
    pub async fn discard(&self, reference: &str, paths: &[String]) -> Result<(), ApiError> {
        let reference: SessionRef = parse(reference)?;
        changes::discard(self, &reference, paths).await
    }

    /// Commits what is staged in the checkout of the session `reference` names, with
    /// `message`, on its branch: a worktree session's, or the main checkout's current one.
    /// The repository's hooks run, and a failing one stops the commit with its output. Uses
    /// the user's git identity; never amends or pushes. Refused with an empty message or
    /// nothing staged.
    pub async fn commit(&self, reference: &str, message: &str) -> Result<CommittedView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        changes::commit(self, &reference, message).await
    }

    /// Commits as [`commit`](Self::commit) does, then pushes as [`push`](Self::push) does.
    /// A push that fails after the commit went in is the view's `push_failure`, which says
    /// so, rather than an error.
    pub async fn commit_and_push(
        &self,
        reference: &str,
        message: &str,
    ) -> Result<CommittedView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        push::commit_and_push(self, &reference, message).await
    }

    /// Pushes the branch of the session `reference` names (RV-8): a worktree session's
    /// session branch, or a single session's main checkout's current branch. It goes to the
    /// branch's upstream remote, else the only remote, else `origin`, and a branch without
    /// an upstream gets one there. Refused with no remote, or several and none named
    /// `origin`. Never forces and never fetches: a push the remote rejects fails with git's
    /// own output. Changes no files.
    pub async fn push(&self, reference: &str) -> Result<PushedView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        push::run(self, &reference).await
    }

    /// The pull request of the worktree session `reference` names (RV-5), read from the
    /// code host of its branch's remote now, through `gh` or `glab`, and recorded on the
    /// session. In a merge project no code host is asked. Without either program logged in
    /// there, or when the code host can't be reached, the view's `problem` says so.
    pub async fn pull_request(&self, reference: &str) -> Result<PullRequestStatusView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        pull_request::status(self, &reference).await
    }

    /// Creates the pull request of the worktree session `reference` names (RV-5) against
    /// its base branch, pushing its branch first when it needs to. Only in `pull-request`
    /// projects, and only when the branch has no pull request, or one closed without
    /// merging; refused when the remote lacks the base branch.
    pub async fn create_pull_request(
        &self,
        reference: &str,
        new: &NewPullRequest,
    ) -> Result<PullRequestStatusView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let request = pull_request::Request {
            title: new.title.clone(),
            body: new.body.clone(),
            draft: new.draft,
        };
        pull_request::create(self, &reference, request).await
    }
}
