//! What the Keep dialog reads and sends (RV-6), and what ending a single session returns,
//! as `UniFFI` records.

use dailies_core::{api, view_models};

use super::{ActiveSingleView, LandingMode, OwnedView, PullRequestView};

/// Everything the Keep dialog needs, read without changing anything.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KeepCheckView {
    pub session: String,
    pub branch: String,
    pub base_branch: String,
    pub commits: u32,
    pub files: u32,
    pub added: u64,
    pub removed: u64,
    /// The session's uncommitted files, committed first with a message the user writes.
    pub uncommitted: Vec<String>,
    pub main_checkout: String,
    /// `None` while Keep is blocked, or once the session is merged.
    pub place: Option<MergePlace>,
    pub preconditions: Vec<PreconditionView>,
    pub blocked: Option<String>,
    pub is_nothing_to_merge: bool,
    pub is_merged: bool,
    pub cleanup: Vec<CleanupItemView>,
    pub squash_message: String,
    pub main_database: Option<String>,
    pub can_keep: bool,
    /// In a `pull-request` project Keep merges nothing, and `blocked` lists every reason
    /// it is refused, one per line.
    pub landing: LandingMode,
    pub pull_request: Option<PullRequestView>,
    /// Why Dailies asks the user to confirm the branch was merged, when it can't ask the
    /// code host; Keep needs `merged_confirmed` then.
    pub confirm_merged: Option<String>,
}

impl From<view_models::KeepCheckView> for KeepCheckView {
    fn from(view: view_models::KeepCheckView) -> Self {
        Self {
            session: view.session,
            branch: view.branch,
            base_branch: view.base_branch,
            commits: view.commits,
            files: view.files,
            added: view.added,
            removed: view.removed,
            uncommitted: view.uncommitted,
            main_checkout: view.main_checkout.display().to_string(),
            place: view.place.map(Into::into),
            preconditions: view.preconditions.into_iter().map(Into::into).collect(),
            blocked: view.blocked,
            is_nothing_to_merge: view.is_nothing_to_merge,
            is_merged: view.is_merged,
            cleanup: view.cleanup.into_iter().map(Into::into).collect(),
            squash_message: view.squash_message,
            main_database: view.main_database,
            can_keep: view.can_keep,
            landing: view.landing.into(),
            pull_request: view.pull_request.map(Into::into),
            confirm_merged: view.confirm_merged,
        }
    }
}

/// Where Keep merges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MergePlace {
    MainCheckout,
    WithoutCheckout,
}

impl From<view_models::MergePlaceView> for MergePlace {
    fn from(place: view_models::MergePlaceView) -> Self {
        match place {
            view_models::MergePlaceView::MainCheckout => Self::MainCheckout,
            view_models::MergePlaceView::WithoutCheckout => Self::WithoutCheckout,
        }
    }
}

/// One thing the main checkout must be before Keep merges in it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PreconditionView {
    pub kind: PreconditionKind,
    pub is_passed: bool,
    pub instead: Option<String>,
    pub is_detached: bool,
    pub files: Vec<String>,
    pub sessions: Vec<ActiveSingleView>,
}

impl From<view_models::PreconditionView> for PreconditionView {
    fn from(view: view_models::PreconditionView) -> Self {
        Self {
            kind: view.kind.into(),
            is_passed: view.is_passed,
            instead: view.instead,
            is_detached: view.is_detached,
            files: view.files,
            sessions: view.sessions.into_iter().map(Into::into).collect(),
        }
    }
}

/// Which precondition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PreconditionKind {
    OnBaseBranch,
    NoUncommittedChanges,
    NoActiveSingleSession,
}

impl From<view_models::PreconditionKind> for PreconditionKind {
    fn from(kind: view_models::PreconditionKind) -> Self {
        match kind {
            view_models::PreconditionKind::OnBaseBranch => Self::OnBaseBranch,
            view_models::PreconditionKind::NoUncommittedChanges => Self::NoUncommittedChanges,
            view_models::PreconditionKind::NoActiveSingleSession => Self::NoActiveSingleSession,
        }
    }
}

/// One checkbox under "Then clean up".
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CleanupItemView {
    /// `processes`, `database`, `worktree` or `branch`.
    pub kind: String,
    pub name: Option<String>,
    pub is_ticked: bool,
    pub is_required: bool,
    /// The kinds ticked whenever this one is.
    pub requires: Vec<String>,
}

impl From<view_models::CleanupItemView> for CleanupItemView {
    fn from(view: view_models::CleanupItemView) -> Self {
        Self {
            kind: view.kind,
            name: view.name,
            is_ticked: view.is_ticked,
            is_required: view.is_required,
            requires: view.requires,
        }
    }
}

/// What the user chose in the Keep dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct KeepChoices {
    /// `squash`, `merge` or `rebase`; squash when `None`.
    pub strategy: Option<String>,
    /// The squash message; the default when `None`.
    pub message: Option<String>,
    /// The message to commit the session's uncommitted files with.
    pub commit_message: Option<String>,
    /// The clean-up items to leave.
    pub leave: Vec<String>,
    /// Skip the `before_delete` hooks, as when they failed and the user chose to go on.
    pub skip_before_delete: bool,
    /// The user confirms the branch was merged on the code host, when Dailies can't ask it.
    pub merged_confirmed: bool,
}

impl From<KeepChoices> for api::KeepChoices {
    fn from(choices: KeepChoices) -> Self {
        Self {
            strategy: choices.strategy,
            message: choices.message,
            commit_message: choices.commit_message,
            leave: choices.leave,
            before_delete: if choices.skip_before_delete {
                api::BeforeDelete::Skip
            } else {
                api::BeforeDelete::Run
            },
            merged_confirmed: choices.merged_confirmed,
        }
    }
}

/// What keeping a session did.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum KeepOutcomeView {
    Kept {
        kept: KeptView,
    },
    /// Merging conflicts, and nothing changed.
    Conflict {
        conflict: KeepConflictView,
    },
}

impl From<view_models::KeepOutcomeView> for KeepOutcomeView {
    fn from(view: view_models::KeepOutcomeView) -> Self {
        match view {
            view_models::KeepOutcomeView::Kept(kept) => Self::Kept { kept: kept.into() },
            view_models::KeepOutcomeView::Conflict(conflict) => Self::Conflict {
                conflict: conflict.into(),
            },
        }
    }
}

/// A session Keep merged and cleaned up.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KeptView {
    pub session: String,
    pub branch: String,
    pub base_branch: String,
    /// `squash`, `merge` or `rebase`.
    pub strategy: String,
    /// The base branch's new commit, abbreviated; `None` when nothing was merged.
    pub commit: Option<String>,
    pub removed: Vec<OwnedView>,
    pub left_behind: Vec<OwnedView>,
    pub failed: Vec<LeftView>,
    pub reminder: ReminderView,
    /// In a `pull-request` project, the pull request the branch was merged through; Keep
    /// merged nothing.
    pub pull_request: Option<PullRequestView>,
}

impl From<view_models::KeptView> for KeptView {
    fn from(view: view_models::KeptView) -> Self {
        Self {
            session: view.session,
            branch: view.branch,
            base_branch: view.base_branch,
            strategy: view.strategy,
            commit: view.commit,
            removed: view.removed.into_iter().map(Into::into).collect(),
            left_behind: view.left_behind.into_iter().map(Into::into).collect(),
            failed: view.failed.into_iter().map(Into::into).collect(),
            reminder: view.reminder.into(),
            pull_request: view.pull_request.map(Into::into),
        }
    }
}

/// An owned resource that couldn't be removed, and why.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LeftView {
    pub resource: OwnedView,
    pub problem: String,
}

impl From<view_models::LeftView> for LeftView {
    fn from(view: view_models::LeftView) -> Self {
        Self {
            resource: view.resource.into(),
            problem: view.problem,
        }
    }
}

/// What the main checkout may need after Keep.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReminderView {
    pub general: String,
    pub commands: Vec<ReminderCommandView>,
}

impl From<view_models::ReminderView> for ReminderView {
    fn from(view: view_models::ReminderView) -> Self {
        Self {
            general: view.general,
            commands: view
                .commands
                .into_iter()
                .map(|command| ReminderCommandView {
                    command: command.command,
                    reason: command.reason,
                })
                .collect(),
        }
    }
}

/// A command the main checkout may need, and why.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReminderCommandView {
    pub command: String,
    pub reason: String,
}

/// Merging conflicts in `files`: nothing changed.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KeepConflictView {
    pub session: String,
    pub base_branch: String,
    pub files: Vec<String>,
    /// What asking the agent to rebase sends, for copying when it can't be sent.
    pub rebase_request: String,
    pub can_ask_agent: bool,
}

impl From<view_models::KeepConflictView> for KeepConflictView {
    fn from(view: view_models::KeepConflictView) -> Self {
        Self {
            session: view.session,
            base_branch: view.base_branch,
            files: view.files,
            rebase_request: view.rebase_request,
            can_ask_agent: view.can_ask_agent,
        }
    }
}

/// The rebase request sent to a session's agent.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RebaseRequestView {
    pub session: String,
    pub request: String,
}

impl From<view_models::RebaseRequestView> for RebaseRequestView {
    fn from(view: view_models::RebaseRequestView) -> Self {
        Self {
            session: view.session,
            request: view.request,
        }
    }
}

/// A single session that was just ended, and is gone.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EndedView {
    pub session: String,
    /// Its name, `<agent> on <branch>`.
    pub name: String,
}

impl From<view_models::EndedView> for EndedView {
    fn from(view: view_models::EndedView) -> Self {
        Self {
            session: view.session,
            name: view.name,
        }
    }
}
