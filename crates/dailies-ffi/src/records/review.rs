//! What the Changes tab shows (RV-1, RV-2, RV-8), as `UniFFI` records.

use dailies_core::view_models;

/// Which view of a session's changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ChangesKind {
    /// Staged, unstaged and untracked files.
    Uncommitted,
    /// Everything a worktree session's branch changes since it split from its base branch,
    /// uncommitted changes included.
    Branch,
}

impl From<ChangesKind> for view_models::ChangesKindView {
    fn from(kind: ChangesKind) -> Self {
        match kind {
            ChangesKind::Uncommitted => Self::Uncommitted,
            ChangesKind::Branch => Self::Branch,
        }
    }
}

impl From<view_models::ChangesKindView> for ChangesKind {
    fn from(kind: view_models::ChangesKindView) -> Self {
        match kind {
            view_models::ChangesKindView::Uncommitted => Self::Uncommitted,
            view_models::ChangesKindView::Branch => Self::Branch,
        }
    }
}

/// One view of a session's changes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChangesView {
    pub session: String,
    pub view: ChangesKind,
    /// The branch a worktree session's branch changes compare with.
    pub base_branch: Option<String>,
    /// Sorted by path.
    pub files: Vec<ChangedFileView>,
    pub added: u64,
    pub removed: u64,
    pub uncommitted_count: u32,
    /// `None` for a single session, or when the branch changes can't be read.
    pub branch_count: Option<u32>,
    /// Uncommitted files with staged changes: something to commit when it isn't 0.
    pub staged_count: u32,
    /// Branch changes only, newest first.
    pub commits: Vec<BranchCommitView>,
    /// A changes-updated event follows each change.
    pub live: bool,
    /// Why the view can't be read; it then lists no files.
    pub problem: Option<String>,
    /// What pushing the branch would send, when there is something to push.
    pub push: Option<PushView>,
}

impl From<view_models::ChangesView> for ChangesView {
    fn from(view: view_models::ChangesView) -> Self {
        Self {
            session: view.session,
            view: view.view.into(),
            base_branch: view.base_branch,
            files: view.files.into_iter().map(Into::into).collect(),
            added: view.added,
            removed: view.removed,
            uncommitted_count: view.uncommitted_count,
            branch_count: view.branch_count,
            staged_count: view.staged_count,
            commits: view.commits.into_iter().map(Into::into).collect(),
            live: view.live,
            problem: view.problem,
            push: view.push.map(Into::into),
        }
    }
}

/// One changed file.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChangedFileView {
    /// Relative to the checkout.
    pub path: String,
    pub old_path: Option<String>,
    pub kind: FileKind,
    /// `M`, `A`, `D`, `R` or `U`.
    pub letter: String,
    /// `None` for a binary file.
    pub added: Option<u32>,
    /// `None` for a binary file.
    pub removed: Option<u32>,
    pub binary: bool,
    /// Uncommitted changes only.
    pub staging: Option<StagingState>,
    /// What discarding it does, for the person to confirm; uncommitted changes only.
    pub discard: Option<String>,
}

impl From<view_models::ChangedFileView> for ChangedFileView {
    fn from(file: view_models::ChangedFileView) -> Self {
        Self {
            letter: file.kind.letter().to_owned(),
            path: file.path,
            old_path: file.old_path,
            kind: match file.kind {
                view_models::FileKindView::Added => FileKind::Added,
                view_models::FileKindView::Modified => FileKind::Modified,
                view_models::FileKindView::Deleted => FileKind::Deleted,
                view_models::FileKindView::Renamed => FileKind::Renamed,
                view_models::FileKindView::Untracked => FileKind::Untracked,
            },
            added: file.added,
            removed: file.removed,
            binary: file.binary,
            discard: file.discard,
            staging: file.staging.map(|staging| match staging {
                view_models::StagingView::Staged => StagingState::Staged,
                view_models::StagingView::Unstaged => StagingState::Unstaged,
                view_models::StagingView::Partly => StagingState::Partly,
            }),
        }
    }
}

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FileKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
}

/// Whether an uncommitted file's changes are staged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum StagingState {
    Staged,
    Unstaged,
    /// Some in the index, more in the working tree.
    Partly,
}

/// A commit on a worktree session's branch.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BranchCommitView {
    /// The abbreviated hash.
    pub id: String,
    pub subject: String,
    pub author: String,
    /// Seconds since the Unix epoch.
    pub time: i64,
}

impl From<view_models::BranchCommitView> for BranchCommitView {
    fn from(commit: view_models::BranchCommitView) -> Self {
        Self {
            id: commit.id,
            subject: commit.subject,
            author: commit.author,
            time: commit.time,
        }
    }
}

/// One file's diff.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DiffView {
    pub session: String,
    pub view: ChangesKind,
    pub file: ChangedFileView,
    pub hunks: Vec<HunkView>,
    pub binary: bool,
    /// Only the first 10,000 lines are here.
    pub truncated: bool,
}

impl From<view_models::DiffView> for DiffView {
    fn from(diff: view_models::DiffView) -> Self {
        Self {
            session: diff.session,
            view: diff.view.into(),
            file: diff.file.into(),
            hunks: diff.hunks.into_iter().map(Into::into).collect(),
            binary: diff.binary,
            truncated: diff.truncated,
        }
    }
}

/// A part of a file that changed.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HunkView {
    /// `@@ -28,6 +28,16 @@`, then git's function context.
    pub header: String,
    pub lines: Vec<DiffLineView>,
    /// The rows a split diff shows, each side an index into `lines`.
    pub split: Vec<SplitRowView>,
}

impl From<view_models::HunkView> for HunkView {
    fn from(hunk: view_models::HunkView) -> Self {
        Self {
            header: hunk.header,
            lines: hunk.lines.into_iter().map(Into::into).collect(),
            split: hunk
                .split
                .into_iter()
                .map(|row| SplitRowView {
                    left: row.left,
                    right: row.right,
                })
                .collect(),
        }
    }
}

/// One line of a hunk.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DiffLineView {
    pub kind: DiffLineKind,
    pub text: String,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub no_newline: bool,
}

impl From<view_models::DiffLineView> for DiffLineView {
    fn from(line: view_models::DiffLineView) -> Self {
        Self {
            kind: match line.kind {
                view_models::DiffLineKind::Context => DiffLineKind::Context,
                view_models::DiffLineKind::Added => DiffLineKind::Added,
                view_models::DiffLineKind::Removed => DiffLineKind::Removed,
            },
            text: line.text,
            old: line.old,
            new: line.new,
            no_newline: line.no_newline,
        }
    }
}

/// What a diff line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
}

/// A row of a split diff: indexes into its hunk's lines, the old side on the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct SplitRowView {
    pub left: Option<u32>,
    pub right: Option<u32>,
}

/// A commit the Changes tab made.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CommittedView {
    pub session: String,
    /// The new commit's abbreviated hash.
    pub commit: String,
    /// Commit & push: the push that followed.
    pub pushed: Option<PushedView>,
    /// Commit & push: why the push failed after the commit went in, saying it did.
    pub push_failure: Option<String>,
}

impl From<view_models::CommittedView> for CommittedView {
    fn from(view: view_models::CommittedView) -> Self {
        Self {
            session: view.session,
            commit: view.commit,
            pushed: view.pushed.map(Into::into),
            push_failure: view.push_failure,
        }
    }
}

/// What pushing a session's branch would send (RV-8), as the last fetch left the remote.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PushView {
    /// The local branch.
    pub branch: String,
    /// The remote the push goes to; `None` when it is refused.
    pub remote: Option<String>,
    /// The commits its upstream lacks or, without one, those on no branch of the remote.
    pub commits: u32,
    /// The branch has an upstream; a push sets one when not.
    pub has_upstream: bool,
    /// Why Dailies won't push it, such as a repository with no remote.
    pub refused: Option<String>,
}

impl From<view_models::PushView> for PushView {
    fn from(view: view_models::PushView) -> Self {
        Self {
            branch: view.branch,
            remote: view.remote,
            commits: view.commits,
            has_upstream: view.has_upstream,
            refused: view.refused,
        }
    }
}

/// A push of a session's branch.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PushedView {
    pub session: String,
    /// The local branch pushed.
    pub branch: String,
    pub remote: String,
    /// The branch on the remote it went to.
    pub remote_branch: String,
    /// The commits the remote lacked.
    pub commits: u32,
    /// The branch had no upstream, and now has this one.
    pub set_upstream: bool,
}

impl From<view_models::PushedView> for PushedView {
    fn from(view: view_models::PushedView) -> Self {
        Self {
            session: view.session,
            branch: view.branch,
            remote: view.remote,
            remote_branch: view.remote_branch,
            commits: view.commits,
            set_upstream: view.set_upstream,
        }
    }
}
