//! What the Changes tab shows (RV-1, RV-2): a session's changes in one view, and one file's
//! diff.

use std::fmt;
use std::str::FromStr;

use dailies_domain::changes::{
    ChangedFile, ChangesKind, DiffLine, FileDiff, FileKind, Hunk, LineCounts, LineKind, SplitRow,
    StagingState, split_rows,
};
use serde::{Deserialize, Serialize};

use crate::git::changes::LoggedCommit;

/// One view of a session's changes: its files, with their totals, and, for branch changes,
/// the commits on the branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangesView {
    /// `<project>/<slug>`.
    pub session: String,
    pub view: ChangesKindView,
    /// The branch a worktree session's branch changes compare with.
    pub base_branch: Option<String>,
    /// Sorted by path.
    pub files: Vec<ChangedFileView>,
    /// Lines the files add, binary files left out.
    pub added: u64,
    /// Lines the files remove, binary files left out.
    pub removed: u64,
    /// Files in the uncommitted changes.
    pub uncommitted_count: u32,
    /// Files in the branch changes: `None` for a single session, or when they can't be read.
    pub branch_count: Option<u32>,
    /// Uncommitted files with staged changes, partly staged ones included: something to
    /// commit when it isn't 0.
    pub staged_count: u32,
    /// Branch changes only: the commits on the branch its base branch doesn't have, newest
    /// first.
    pub commits: Vec<BranchCommitView>,
    /// Dailies watches the checkout, so a changes-updated event follows each change.
    pub live: bool,
    /// Why the view can't be read, such as a missing checkout or base branch. It then
    /// lists no files.
    pub problem: Option<String>,
    /// What pushing the session's branch would send, when there is something to push: the
    /// branch has commits its upstream lacks, or has no upstream. `None` when it is pushed,
    /// or there is no branch, as on a detached `HEAD`.
    #[serde(default)]
    pub push: Option<PushView>,
}

/// What pushing a session's branch would send (RV-8), as the last fetch left the remote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushView {
    /// The local branch: a worktree session's session branch, or the main checkout's
    /// current branch.
    pub branch: String,
    /// The remote the push goes to; `None` when it is refused.
    pub remote: Option<String>,
    /// The commits its upstream lacks or, without one, the commits on no branch of the
    /// remote.
    pub commits: u32,
    /// The branch has an upstream, as the last fetch left it; a push sets one when not.
    pub has_upstream: bool,
    /// Why Dailies won't push it, such as a repository with no remote.
    pub refused: Option<String>,
}

/// A push of a session's branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushedView {
    /// `<project>/<slug>`.
    pub session: String,
    /// The local branch pushed.
    pub branch: String,
    pub remote: String,
    /// The branch on the remote it went to.
    pub remote_branch: String,
    /// The commits the remote lacked, as the last fetch left it.
    pub commits: u32,
    /// The branch had no upstream, and now has this one.
    pub set_upstream: bool,
}

/// Which view of a session's changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangesKindView {
    Uncommitted,
    Branch,
}

impl ChangesKindView {
    /// `uncommitted` or `branch`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Uncommitted => "uncommitted",
            Self::Branch => "branch",
        }
    }
}

impl FromStr for ChangesKindView {
    type Err = UnknownChangesKind;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "uncommitted" => Ok(Self::Uncommitted),
            "branch" => Ok(Self::Branch),
            _ => Err(UnknownChangesKind(text.to_owned())),
        }
    }
}

/// A view of changes that isn't `uncommitted` or `branch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownChangesKind(String);

impl fmt::Display for UnknownChangesKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` is not a view of changes; use uncommitted or branch",
            self.0
        )
    }
}

impl std::error::Error for UnknownChangesKind {}

impl From<ChangesKind> for ChangesKindView {
    fn from(kind: ChangesKind) -> Self {
        match kind {
            ChangesKind::Uncommitted => Self::Uncommitted,
            ChangesKind::Branch => Self::Branch,
        }
    }
}

impl From<ChangesKindView> for ChangesKind {
    fn from(kind: ChangesKindView) -> Self {
        match kind {
            ChangesKindView::Uncommitted => Self::Uncommitted,
            ChangesKindView::Branch => Self::Branch,
        }
    }
}

/// One changed file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFileView {
    /// Relative to the checkout.
    pub path: String,
    /// Where a renamed file was.
    pub old_path: Option<String>,
    pub kind: FileKindView,
    /// Lines added; `None` for a binary file.
    pub added: Option<u32>,
    /// Lines removed; `None` for a binary file.
    pub removed: Option<u32>,
    pub binary: bool,
    /// Uncommitted changes only.
    pub staging: Option<StagingView>,
    /// What discarding it does, for the person to confirm: uncommitted changes only, which
    /// alone can be discarded.
    pub discard: Option<String>,
}

impl From<ChangedFile> for ChangedFileView {
    fn from(file: ChangedFile) -> Self {
        let (added, removed, binary) = match file.lines {
            LineCounts::Text { added, removed } => (Some(added), Some(removed), false),
            LineCounts::Binary => (None, None, true),
        };
        let path = &file.path;
        let discard = file.staging.map(|_| match (file.kind, &file.old_path) {
            (FileKind::Added | FileKind::Untracked, _) => format!("{path} is deleted"),
            (FileKind::Renamed, Some(old)) => {
                format!("{path} is removed and {old} comes back as it was last committed")
            }
            (FileKind::Deleted, _) => format!("{path} comes back as it was last committed"),
            (FileKind::Modified | FileKind::Renamed, _) => {
                format!("{path} goes back to how it was last committed")
            }
        });
        Self {
            discard,
            path: file.path,
            old_path: file.old_path,
            kind: file.kind.into(),
            added,
            removed,
            binary,
            staging: file.staging.map(Into::into),
        }
    }
}

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKindView {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
}

impl FileKindView {
    /// The letter the Changes list shows: `A`, `M`, `D`, `R` or `U`.
    pub fn letter(self) -> &'static str {
        match self {
            Self::Added => "A",
            Self::Modified => "M",
            Self::Deleted => "D",
            Self::Renamed => "R",
            Self::Untracked => "U",
        }
    }
}

impl From<FileKind> for FileKindView {
    fn from(kind: FileKind) -> Self {
        match kind {
            FileKind::Added => Self::Added,
            FileKind::Modified => Self::Modified,
            FileKind::Deleted => Self::Deleted,
            FileKind::Renamed => Self::Renamed,
            FileKind::Untracked => Self::Untracked,
        }
    }
}

/// Whether an uncommitted file's changes are staged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StagingView {
    Staged,
    Unstaged,
    /// Some in the index, more in the working tree.
    Partly,
}

impl StagingView {
    /// `staged`, `unstaged` or `partly staged`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Staged => "staged",
            Self::Unstaged => "unstaged",
            Self::Partly => "partly staged",
        }
    }
}

impl From<StagingState> for StagingView {
    fn from(state: StagingState) -> Self {
        match state {
            StagingState::Staged => Self::Staged,
            StagingState::Unstaged => Self::Unstaged,
            StagingState::Partly => Self::Partly,
        }
    }
}

/// A commit on a worktree session's branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchCommitView {
    /// The abbreviated hash.
    pub id: String,
    pub subject: String,
    pub author: String,
    /// When it was made, in seconds since the Unix epoch.
    pub time: i64,
}

impl From<LoggedCommit> for BranchCommitView {
    fn from(commit: LoggedCommit) -> Self {
        Self {
            id: commit.id,
            subject: commit.subject,
            author: commit.author,
            time: commit.time,
        }
    }
}

/// One file's diff in one view of a session's changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffView {
    /// `<project>/<slug>`.
    pub session: String,
    pub view: ChangesKindView,
    pub file: ChangedFileView,
    pub hunks: Vec<HunkView>,
    /// Git found the file binary, so it has no hunks.
    pub binary: bool,
    /// The diff had more than 10,000 lines; only the first ones are here.
    pub truncated: bool,
}

impl DiffView {
    pub(crate) fn new(
        session: String,
        view: ChangesKind,
        file: ChangedFile,
        diff: FileDiff,
    ) -> Self {
        Self {
            session,
            view: view.into(),
            binary: diff.binary || file.lines == LineCounts::Binary,
            file: file.into(),
            hunks: diff.hunks.into_iter().map(HunkView::from).collect(),
            truncated: diff.truncated,
        }
    }
}

/// A part of a file that changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HunkView {
    /// `@@ -28,6 +28,16 @@`, then git's function context, if any.
    pub header: String,
    pub lines: Vec<DiffLineView>,
    /// The rows a split diff shows, each side an index into `lines`.
    pub split: Vec<SplitRowView>,
}

impl From<Hunk> for HunkView {
    fn from(hunk: Hunk) -> Self {
        let split = split_rows(&hunk.lines)
            .into_iter()
            .map(SplitRowView::from)
            .collect();
        Self {
            header: hunk.header,
            lines: hunk.lines.into_iter().map(DiffLineView::from).collect(),
            split,
        }
    }
}

/// One line of a hunk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLineView {
    pub kind: DiffLineKind,
    /// Without its newline.
    pub text: String,
    /// Its number in the old file; `None` for an added line.
    pub old: Option<u32>,
    /// Its number in the new file; `None` for a removed line.
    pub new: Option<u32>,
    /// The last line of a file that has no newline at its end.
    pub no_newline: bool,
}

impl From<DiffLine> for DiffLineView {
    fn from(line: DiffLine) -> Self {
        Self {
            kind: match line.kind {
                LineKind::Context => DiffLineKind::Context,
                LineKind::Added => DiffLineKind::Added,
                LineKind::Removed => DiffLineKind::Removed,
            },
            text: line.text,
            old: line.old,
            new: line.new,
            no_newline: line.no_newline,
        }
    }
}

/// What a diff line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
}

/// A row of a split diff: indexes into its hunk's lines, the old side on the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitRowView {
    pub left: Option<u32>,
    pub right: Option<u32>,
}

impl From<SplitRow> for SplitRowView {
    fn from(row: SplitRow) -> Self {
        let index = |side: Option<usize>| side.and_then(|index| u32::try_from(index).ok());
        Self {
            left: index(row.left),
            right: index(row.right),
        }
    }
}

/// A commit the Changes tab made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommittedView {
    /// `<project>/<slug>`.
    pub session: String,
    /// The new commit's abbreviated hash.
    pub commit: String,
    /// Commit & push: the push that followed.
    #[serde(default)]
    pub pushed: Option<PushedView>,
    /// Commit & push: why the push failed after the commit went in.
    #[serde(default)]
    pub push_failure: Option<String>,
}
