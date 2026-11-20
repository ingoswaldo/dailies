//! What Keep returns (RV-6): the Keep check the Keep dialog reads, and what keeping did.

use std::path::PathBuf;

use dailies_domain::policies::keep::{CleanupItem, MergePlace, Precondition, ReminderCommand};
use serde::{Deserialize, Serialize};

use super::{ActiveSingleView, LandingModeView, LeftView, OwnedView, PullRequestView};

/// Everything the Keep dialog needs to keep a worktree session, read without changing
/// anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepCheckView {
    /// `<project>/<slug>`.
    pub session: String,
    pub branch: String,
    pub base_branch: String,
    /// The branch changes: commits on the branch its base branch doesn't have, and the
    /// files and lines they and the uncommitted changes change.
    pub commits: u32,
    pub files: u32,
    pub added: u64,
    pub removed: u64,
    /// The session's files with changes that aren't committed, untracked ones included and
    /// ignored ones left out. Keep commits them first, with a message the user writes.
    pub uncommitted: Vec<String>,
    /// The project's main checkout.
    pub main_checkout: PathBuf,
    /// Where the merge runs; `None` while Keep is blocked, or once the session is merged.
    pub place: Option<MergePlaceView>,
    /// What the main checkout must be for the merge to run there, each passed or not.
    /// Empty unless the merge runs in the main checkout.
    pub preconditions: Vec<PreconditionView>,
    /// Why Keep can't run at all, whatever the main checkout does.
    pub blocked: Option<String>,
    /// The branch has no commits its base branch doesn't have and no uncommitted files:
    /// keeping it only cleans up.
    pub is_nothing_to_merge: bool,
    /// Keep already merged it, so keeping it again only retries the clean-up.
    pub is_merged: bool,
    /// One item per kind of owned resource, all ticked by default.
    pub cleanup: Vec<CleanupItemView>,
    /// The squash message to start from.
    pub squash_message: String,
    /// The main checkout's database, which Keep never touches, when the session knows it.
    pub main_database: Option<String>,
    /// Nothing blocks Keep and every precondition passes.
    pub can_keep: bool,
    /// In a `pull-request` project Keep merges nothing: `place`, `preconditions` and the
    /// squash message don't apply, and `blocked` lists every reason Keep is refused.
    #[serde(default)]
    pub landing: LandingModeView,
    /// The session's pull request, in a `pull-request` project, as the code host said just
    /// now.
    #[serde(default)]
    pub pull_request: Option<PullRequestView>,
    /// In a `pull-request` project whose code host can't be asked, why Dailies asks the
    /// user to confirm the branch was merged; Keep needs that confirmation.
    #[serde(default)]
    pub confirm_merged: Option<String>,
}

/// Where Keep merges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergePlaceView {
    /// In the main checkout, which has the base branch checked out.
    MainCheckout,
    /// Nothing has the base branch checked out, so only its ref moves.
    WithoutCheckout,
}

impl From<&MergePlace> for MergePlaceView {
    fn from(place: &MergePlace) -> Self {
        match place {
            MergePlace::MainCheckout { .. } => Self::MainCheckout,
            MergePlace::WithoutCheckout => Self::WithoutCheckout,
        }
    }
}

/// One thing the main checkout must be before Keep merges in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreconditionView {
    pub kind: PreconditionKind,
    pub is_passed: bool,
    /// What the main checkout is on instead of the base branch: a branch, or a short
    /// commit when [`is_detached`](Self::is_detached).
    pub instead: Option<String>,
    pub is_detached: bool,
    /// The main checkout's uncommitted files.
    pub files: Vec<String>,
    /// The single sessions active in the main checkout.
    pub sessions: Vec<ActiveSingleView>,
}

/// Which precondition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreconditionKind {
    OnBaseBranch,
    NoUncommittedChanges,
    NoActiveSingleSession,
}

impl PreconditionView {
    /// The view of `precondition`, with the active single sessions it names found in
    /// `singles`.
    pub(crate) fn new(precondition: &Precondition, singles: &[ActiveSingleView]) -> Self {
        let is_passed = precondition.is_passed();
        let mut view = Self {
            kind: PreconditionKind::OnBaseBranch,
            is_passed,
            instead: None,
            is_detached: false,
            files: Vec::new(),
            sessions: Vec::new(),
        };
        match precondition {
            Precondition::OnBaseBranch { instead } => {
                use dailies_domain::policies::keep::MainHead;
                match instead {
                    Some(MainHead::Branch(branch)) => view.instead = Some(branch.clone()),
                    Some(MainHead::Detached(commit)) => {
                        view.instead = Some(commit.clone());
                        view.is_detached = true;
                    }
                    None => {}
                }
            }
            Precondition::NoUncommittedChanges { files } => {
                view.kind = PreconditionKind::NoUncommittedChanges;
                view.files.clone_from(files);
            }
            Precondition::NoActiveSingleSession { sessions } => {
                view.kind = PreconditionKind::NoActiveSingleSession;
                view.sessions = singles
                    .iter()
                    .filter(|single| {
                        sessions
                            .iter()
                            .any(|session| session.reference == single.session)
                    })
                    .cloned()
                    .collect();
            }
        }
        view
    }
}

/// One checkbox under "Then clean up".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupItemView {
    /// `processes`, `database`, `worktree` or `branch`: what `leave` names.
    pub kind: String,
    /// The session URL's host and port, the database's name or SQLite file, the
    /// worktree's path or the branch; `None` for processes without a session URL.
    pub name: Option<String>,
    /// Ticked by default.
    pub is_ticked: bool,
    /// It can't be unticked: a kept session leaves Dailies, so its processes stop.
    pub is_required: bool,
    /// The kinds that are ticked whenever this one is; unticking one of them unticks this.
    pub requires: Vec<String>,
}

impl From<&CleanupItem> for CleanupItemView {
    fn from(item: &CleanupItem) -> Self {
        Self {
            kind: item.kind.as_str().to_owned(),
            name: item.name.clone(),
            is_ticked: true,
            is_required: item.is_required,
            requires: item
                .requires
                .iter()
                .map(|kind| kind.as_str().to_owned())
                .collect(),
        }
    }
}

/// What keeping a session did: it merged, or found a conflict and changed nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum KeepOutcomeView {
    Kept(KeptView),
    Conflict(KeepConflictView),
}

/// A session Keep merged and cleaned up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptView {
    /// `<project>/<slug>`.
    pub session: String,
    pub branch: String,
    pub base_branch: String,
    /// `squash`, `merge` or `rebase`.
    pub strategy: String,
    /// The base branch's commit after the merge, abbreviated; `None` when there was nothing
    /// to merge.
    pub commit: Option<String>,
    /// What it removed, in the order it did.
    pub removed: Vec<OwnedView>,
    /// What the user chose to leave: still there, and no longer Dailies'.
    pub left_behind: Vec<OwnedView>,
    /// What it couldn't remove, with why. Empty when the session is gone; otherwise it
    /// stays, broken and merged, and keeping it again retries these.
    pub failed: Vec<LeftView>,
    pub reminder: ReminderView,
    /// In a `pull-request` project, the pull request the branch was merged through, as its
    /// code host last said; Keep merged nothing, whatever `strategy` says.
    #[serde(default)]
    pub pull_request: Option<PullRequestView>,
}

/// What the main checkout may need after Keep. Dailies runs none of it (ADR-0004).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderView {
    /// Always shown, even without commands.
    pub general: String,
    pub commands: Vec<ReminderCommandView>,
}

/// A command the main checkout may need, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderCommandView {
    pub command: String,
    pub reason: String,
}

impl From<ReminderCommand> for ReminderCommandView {
    fn from(command: ReminderCommand) -> Self {
        Self {
            command: command.command,
            reason: command.reason,
        }
    }
}

/// Merging the session's branch, with its uncommitted files, conflicts: nothing changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepConflictView {
    /// `<project>/<slug>`.
    pub session: String,
    pub base_branch: String,
    pub files: Vec<String>,
    /// What asking the agent to rebase sends it, for copying when it can't be sent.
    pub rebase_request: String,
    /// The session's agent runs, so the request can be sent to it.
    pub can_ask_agent: bool,
}

/// The rebase request Dailies sent a session's agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebaseRequestView {
    /// `<project>/<slug>`.
    pub session: String,
    pub request: String,
}
