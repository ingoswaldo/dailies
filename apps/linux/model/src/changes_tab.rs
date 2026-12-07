//! The selected session's Changes tab (RV-1, RV-2): its uncommitted changes or, for a
//! worktree session, its branch changes, as a file list beside the selected file's diff,
//! worded as the macOS app's. The model reads the core again each time it says the
//! session's changes changed, so the tab is live and never polls.

use dailies_core::view_models::{
    BranchCommitView, ChangedFileView, ChangesKindView, ChangesView, DiffLineKind as CoreLineKind,
    DiffLineView, DiffView, FileKindView, HunkView, PushView, SessionModeView, SessionView,
    StagingView,
};

use crate::core::CoreError;
use crate::home::tilde;

/// Which view of a session's changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangesKind {
    /// What isn't committed yet in the session's checkout.
    Uncommitted,
    /// A worktree session's branch against its base branch, uncommitted changes included.
    Branch,
}

impl ChangesKind {
    /// What a view that lists no files says.
    pub fn empty_notice(self) -> &'static str {
        match self {
            Self::Uncommitted => "Nothing uncommitted",
            Self::Branch => "No changes on this branch yet",
        }
    }

    /// Where its totals' lines are: `uncommitted` or `on this branch`.
    pub fn scope(self) -> &'static str {
        match self {
            Self::Uncommitted => "uncommitted",
            Self::Branch => "on this branch",
        }
    }
}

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

/// A view the tab offers, as its switcher names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewChoice {
    pub kind: ChangesKind,
    /// `Uncommitted · 3`, `Branch vs main · 7`; without the count until it is known.
    pub title: String,
}

impl ViewChoice {
    /// The views the tab of `session` offers, with the files each lists in `counts`: a
    /// worktree session's two; none for a single session, which has only its uncommitted
    /// changes.
    fn of(session: &SessionView, counts: Option<ViewCounts>) -> Vec<Self> {
        if session.mode == SessionModeView::Single {
            return Vec::new();
        }
        let titled = |title: String, count: Option<u32>| match count {
            Some(count) => format!("{title} \u{b7} {count}"),
            None => title,
        };
        let base = session.base_branch.as_deref().unwrap_or("base");
        vec![
            Self {
                kind: ChangesKind::Uncommitted,
                title: titled(
                    "Uncommitted".to_owned(),
                    counts.map(|counts| counts.uncommitted),
                ),
            },
            Self {
                kind: ChangesKind::Branch,
                title: titled(
                    format!("Branch vs {base}"),
                    counts.and_then(|counts| counts.branch),
                ),
            },
        ]
    }
}

/// How many files each view of a session's changes lists, as the core said last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ViewCounts {
    pub uncommitted: u32,
    /// `None` for a single session, or when its branch changes can't be read.
    pub branch: Option<u32>,
}

/// The lines a file or a view adds and removes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LineCount {
    pub added: u64,
    pub removed: u64,
}

impl LineCount {
    /// A text file's counts; `None` for a binary file, which has no lines.
    fn of_file(file: &ChangedFileView) -> Option<Self> {
        Some(Self {
            added: file.added?.into(),
            removed: file.removed?.into(),
        })
    }
}

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
}

impl FileKind {
    /// The letter the file list shows: `A`, `M`, `D`, `R` or `U`.
    pub fn letter(self) -> &'static str {
        match self {
            Self::Added => "A",
            Self::Modified => "M",
            Self::Deleted => "D",
            Self::Renamed => "R",
            Self::Untracked => "U",
        }
    }

    /// What its letter stands for.
    pub fn name(self) -> &'static str {
        match self {
            Self::Added => "Added",
            Self::Modified => "Modified",
            Self::Deleted => "Deleted",
            Self::Renamed => "Renamed",
            Self::Untracked => "Untracked",
        }
    }
}

impl From<FileKindView> for FileKind {
    fn from(kind: FileKindView) -> Self {
        match kind {
            FileKindView::Added => Self::Added,
            FileKindView::Modified => Self::Modified,
            FileKindView::Deleted => Self::Deleted,
            FileKindView::Renamed => Self::Renamed,
            FileKindView::Untracked => Self::Untracked,
        }
    }
}

/// Whether an uncommitted file's changes are staged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Staging {
    /// All its changes are in the index.
    Staged,
    /// None of its changes are in the index.
    Unstaged,
    /// Some in the index, more in the working tree.
    Partly,
}

impl From<StagingView> for Staging {
    fn from(staging: StagingView) -> Self {
        match staging {
            StagingView::Staged => Self::Staged,
            StagingView::Unstaged => Self::Unstaged,
            StagingView::Partly => Self::Partly,
        }
    }
}

/// What the user can do to an uncommitted file from the Changes tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileAction {
    /// Stages its changes, or those left to stage.
    Stage,
    /// Takes its changes out of the index, leaving the file as it is.
    Unstage,
    /// Returns it to how it was last committed, after asking: it can't be undone.
    Discard,
}

/// One changed file, as its row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// Relative to the checkout.
    pub path: String,
    /// Where a renamed file was.
    pub old_path: Option<String>,
    pub kind: FileKind,
    /// `None` for a binary file.
    pub lines: Option<LineCount>,
    /// Uncommitted changes only.
    pub staging: Option<Staging>,
    /// What discarding it does, as the core words it: uncommitted changes only, which
    /// alone can be discarded.
    pub discard: Option<String>,
}

impl ChangedFile {
    /// What a screen reader reads for its row: its kind of change, its path, where it was
    /// renamed from, and its line counts.
    pub fn label(&self) -> String {
        let renamed = self
            .old_path
            .as_ref()
            .map(|old| format!(" from {old}"))
            .unwrap_or_default();
        let counts = match self.lines {
            Some(lines) => format!(
                "{} added, {} removed",
                counted(lines.added, "line"),
                lines.removed
            ),
            None => "binary".to_owned(),
        };
        format!("{} {}{renamed}, {counts}", self.kind.name(), self.path)
    }

    /// Its whole path, and where it was renamed from.
    pub fn tooltip(&self) -> String {
        match &self.old_path {
            Some(old) => format!("{}, renamed from {old}", self.path),
            None => self.path.clone(),
        }
    }

    /// It is there to open in the editor: not deleted.
    pub fn can_open(&self) -> bool {
        self.kind != FileKind::Deleted
    }

    /// What the tab offers to do to it: staging what is left to stage, unstaging what is
    /// staged, and discarding; nothing in a worktree session's branch changes.
    pub fn actions(&self) -> Vec<FileAction> {
        let staging = match self.staging {
            Some(Staging::Unstaged) => vec![FileAction::Stage],
            Some(Staging::Staged) => vec![FileAction::Unstage],
            Some(Staging::Partly) => vec![FileAction::Stage, FileAction::Unstage],
            None => Vec::new(),
        };
        let discard = self.discard.is_some().then_some(FileAction::Discard);
        staging.into_iter().chain(discard).collect()
    }

    /// What its check box does: stages what is left to stage, or unstages a file staged
    /// whole; `None` when it can't be staged.
    pub fn toggle(&self) -> Option<FileAction> {
        match self.staging? {
            Staging::Staged => Some(FileAction::Unstage),
            Staging::Unstaged | Staging::Partly => Some(FileAction::Stage),
        }
    }

    /// What a screen reader reads for its check box: `Stage app/Cart.php`, or
    /// `Unstage app/Cart.php` once it is staged whole.
    pub fn toggle_label(&self) -> String {
        match self.staging {
            Some(Staging::Staged) => format!("Unstage {}", self.path),
            Some(Staging::Unstaged | Staging::Partly) | None => format!("Stage {}", self.path),
        }
    }

    fn of(file: &ChangedFileView) -> Self {
        Self {
            path: file.path.clone(),
            old_path: file.old_path.clone(),
            kind: file.kind.into(),
            lines: LineCount::of_file(file),
            staging: file.staging.map(Into::into),
            discard: file.discard.clone(),
        }
    }
}

/// What discarding a file asks first: it can't be undone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscardConfirmation {
    /// `Discard the changes to Cart.php?`
    pub heading: String,
    /// What discarding the file does, as the core words it, where it is when that is the
    /// main checkout, and that it can't be undone.
    pub body: String,
}

impl DiscardConfirmation {
    /// What discarding `file`, of `session`'s uncommitted changes, asks; `None` when it
    /// can't be discarded.
    pub(crate) fn of(file: &ChangedFile, session: &SessionView) -> Option<Self> {
        let discard = file.discard.as_deref()?;
        let name = file.path.rsplit('/').next().unwrap_or(&file.path);
        // A single session works in the user's own checkout, not one Dailies made.
        let place = match (session.mode, &session.main_checkout) {
            (SessionModeView::Single, Some(checkout)) => format!(
                " The file is in the main checkout, {}.",
                tilde(checkout, &glib::home_dir())
            ),
            (SessionModeView::Single, None) => {
                " The file is in the main checkout, the project's folder.".to_owned()
            }
            (SessionModeView::Worktree, _) => String::new(),
        };
        Some(Self {
            heading: format!("Discard the changes to {name}?"),
            body: format!("{discard}.{place} This can't be undone."),
        })
    }
}

/// `count` of `noun`: `1 line`, `3 lines`.
pub(crate) fn counted(count: impl Into<u64>, noun: &str) -> String {
    match count.into() {
        1 => format!("1 {noun}"),
        count => format!("{count} {noun}s"),
    }
}

/// A commit on a worktree session's branch that its base branch doesn't have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchCommit {
    /// The abbreviated hash.
    pub id: String,
    pub subject: String,
    pub author: String,
    /// When it was made, in seconds since the Unix epoch.
    pub time: i64,
}

impl BranchCommit {
    /// Its author and how long before `now`, in seconds since the Unix epoch, it was
    /// made: `Dev · 3 hours ago`.
    pub fn byline(&self, now: i64) -> String {
        const MINUTE: i64 = 60;
        const HOUR: i64 = 60 * MINUTE;
        const DAY: i64 = 24 * HOUR;
        let ago = now.saturating_sub(self.time).max(0);
        let units = |unit: i64, noun| format!("{} ago", counted((ago / unit).unsigned_abs(), noun));
        let when = if ago < MINUTE {
            "just now".to_owned()
        } else if ago < HOUR {
            units(MINUTE, "minute")
        } else if ago < DAY {
            units(HOUR, "hour")
        } else if ago < 2 * DAY {
            "yesterday".to_owned()
        } else {
            units(DAY, "day")
        };
        format!("{} \u{b7} {when}", self.author)
    }

    fn of(commit: &BranchCommitView) -> Self {
        Self {
            id: commit.id.clone(),
            subject: commit.subject.clone(),
            author: commit.author.clone(),
            time: commit.time,
        }
    }
}

/// What the diff pane shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffPane {
    /// The view lists no files.
    NoFile,
    /// The selected file's diff is being read.
    Reading,
    /// Why the selected file's diff couldn't be read.
    Problem(String),
    /// Git found the file binary: it has no lines to show.
    Binary,
    /// Only its mode or its name changed.
    NoLineChanges,
    Lines(FileDiff),
}

/// The selected file's diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub path: String,
    pub hunks: Vec<DiffHunk>,
    /// It had more than 10,000 lines; only the first ones are here.
    pub truncated: bool,
}

/// A part of a file that changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHunk {
    /// `@@ -28,6 +28,16 @@`, then git's function context, if any.
    pub header: String,
    pub lines: Vec<DiffLine>,
    /// The rows the split layout shows, as the core paired its lines.
    pub split: Vec<SplitRow>,
}

/// A row of the split layout: an old line on the left, a new one on the right, or one side
/// empty for a line only the other side has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitRow {
    pub left: Option<DiffLine>,
    pub right: Option<DiffLine>,
}

/// One line of a hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    /// Its number in the old file; `None` for an added line.
    pub old: Option<u32>,
    /// Its number in the new file; `None` for a removed line.
    pub new: Option<u32>,
    /// Without its newline.
    pub text: String,
    /// The last line of a file that has no newline at its end.
    pub no_newline: bool,
}

/// What a diff line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
}

impl DiffLineKind {
    /// The mark before its text, as the macOS app's: ` `, `+` or `−`.
    pub fn mark(self) -> &'static str {
        match self {
            Self::Context => " ",
            Self::Added => "+",
            Self::Removed => "\u{2212}",
        }
    }
}

impl FileDiff {
    fn of(diff: &DiffView) -> Self {
        Self {
            path: diff.file.path.clone(),
            hunks: diff.hunks.iter().map(DiffHunk::of).collect(),
            truncated: diff.truncated,
        }
    }
}

impl DiffHunk {
    fn of(hunk: &HunkView) -> Self {
        let lines: Vec<DiffLine> = hunk.lines.iter().map(DiffLine::of).collect();
        let side = |index: Option<u32>| {
            index
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| lines.get(index))
                .cloned()
        };
        let split = hunk
            .split
            .iter()
            .map(|row| SplitRow {
                left: side(row.left),
                right: side(row.right),
            })
            .collect();
        Self {
            header: hunk.header.clone(),
            lines,
            split,
        }
    }
}

impl DiffLine {
    fn of(line: &DiffLineView) -> Self {
        Self {
            kind: match line.kind {
                CoreLineKind::Context => DiffLineKind::Context,
                CoreLineKind::Added => DiffLineKind::Added,
                CoreLineKind::Removed => DiffLineKind::Removed,
            },
            old: line.old,
            new: line.new,
            text: line.text.clone(),
            no_newline: line.no_newline,
        }
    }
}

/// A view's totals: `+12 −3 on this branch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Totals {
    /// The lines its files add and remove, binary files left out.
    pub lines: LineCount,
    /// The view they are of.
    pub view: ChangesKind,
}

impl Totals {
    /// Where its lines are: `uncommitted` or `on this branch`.
    pub fn scope(self) -> &'static str {
        self.view.scope()
    }
}

/// The Push button: what pushing the session's branch would send (RV-8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushButton {
    /// `Push 3 commits to origin`, `Push to origin` for a branch the remote has all of but
    /// that has no upstream yet, or `Push` when Dailies won't push it.
    pub label: String,
    /// What it does, or why it can't.
    pub tooltip: String,
    /// Why Dailies won't push the branch, such as a repository with no remote.
    pub refused: Option<String>,
}

impl PushButton {
    /// Dailies won't push the branch.
    pub fn is_refused(&self) -> bool {
        self.refused.is_some()
    }

    /// What the bar says over its buttons when Dailies won't push: `Can't push: <why>`.
    pub fn refusal_notice(&self) -> Option<String> {
        self.refused
            .as_ref()
            .map(|refused| format!("Can't push: {refused}"))
    }

    fn of(push: &PushView) -> Self {
        let label = match (&push.remote, push.commits) {
            (None, _) => "Push".to_owned(),
            (Some(remote), 0) => format!("Push to {remote}"),
            (Some(remote), commits) => format!("Push {} to {remote}", counted(commits, "commit")),
        };
        let tooltip = push.refused.clone().unwrap_or_else(|| {
            if push.has_upstream {
                format!("Push {} to its upstream", push.branch)
            } else {
                format!("Push {} and set its upstream", push.branch)
            }
        });
        Self {
            label,
            tooltip,
            refused: push.refused.clone(),
        }
    }
}

/// The bar at the foot of the Changes tab. Under the uncommitted changes: a message,
/// Commit and Commit & push, once something is staged and the message isn't empty. In
/// either view: Push whenever the branch has something to push, staged files or not, so
/// an agent's own commits can be pushed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitBar {
    /// Files with staged changes; `None` in the branch view, which has no commit form.
    pub staged: Option<u32>,
    /// `None` when there is nothing to push.
    pub push: Option<PushButton>,
    /// A commit or a push is running: its buttons wait.
    pub is_working: bool,
    /// Why the last commit or push failed, a failing hook's output or git's own words
    /// included, until the next one goes through.
    pub failure: Option<String>,
}

impl CommitBar {
    /// The bar under `changes`, a view that can be read: in the uncommitted view, or while
    /// the branch has something to push.
    fn of(changes: &ChangesView, memory: &ChangesMemory) -> Option<Self> {
        let is_uncommitted = changes.view == ChangesKindView::Uncommitted;
        (is_uncommitted || changes.push.is_some()).then(|| Self {
            staged: is_uncommitted.then_some(changes.staged_count),
            push: changes.push.as_ref().map(PushButton::of),
            is_working: memory.is_sending,
            failure: memory.send_failure.clone(),
        })
    }

    /// `Commit 2 files`, or `Commit` while nothing is staged.
    pub fn commit_label(&self) -> String {
        match self.staged {
            Some(staged) if staged > 0 => format!("Commit {}", counted(staged, "file")),
            _ => "Commit".to_owned(),
        }
    }

    /// What Commit does, or what it needs first.
    pub fn commit_tooltip(&self) -> &'static str {
        if self.has_staged() {
            "Commit the staged files"
        } else {
            "Stage the files to commit first"
        }
    }

    /// What Commit & push does, or why it can't.
    pub fn commit_and_push_tooltip(&self) -> &str {
        match self.push.as_ref().and_then(|push| push.refused.as_deref()) {
            Some(refused) => refused,
            None if self.has_staged() => "Commit the staged files, then push the branch",
            None => "Stage the files to commit first",
        }
    }

    /// Commit with `message`: something is staged, the message isn't blank, and no commit
    /// or push is running.
    pub fn can_commit(&self, message: &str) -> bool {
        self.has_staged() && !message.trim().is_empty() && !self.is_working
    }

    /// Commit & push with `message`: it can commit, and Dailies doesn't refuse to push
    /// the branch. A branch with nothing to push yet will have the new commit.
    pub fn can_commit_and_push(&self, message: &str) -> bool {
        self.can_commit(message) && !self.push.as_ref().is_some_and(PushButton::is_refused)
    }

    /// Push: the branch has something Dailies would push, and no commit or push is
    /// running.
    pub fn can_push(&self) -> bool {
        !self.is_working && self.push.as_ref().is_some_and(|push| !push.is_refused())
    }

    fn has_staged(&self) -> bool {
        self.staged.is_some_and(|staged| staged > 0)
    }
}

/// What the selected session's Changes tab shows.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesChangesTabModel", nullable)]
pub struct ChangesTab {
    /// `<project>/<slug>`.
    pub session: String,
    /// The view it shows.
    pub view: ChangesKind,
    /// The views it offers: a worktree session's two; none for a single session, which has
    /// only its uncommitted changes.
    pub views: Vec<ViewChoice>,
    /// Instead of the files: why the view can't be read, such as a missing checkout.
    pub problem: Option<String>,
    /// Over the files: why the core couldn't be read again; the files it read last stay.
    pub read_problem: Option<String>,
    /// Sorted by path.
    pub files: Vec<ChangedFile>,
    /// The uncommitted view only: its files with staged changes, partly staged ones
    /// included; something to commit when it isn't 0.
    pub staged_count: u32,
    /// When it lists none: what that means.
    pub empty_notice: Option<String>,
    /// While the view can be read.
    pub totals: Option<Totals>,
    /// The branch view only: the commits on the branch, newest first.
    pub commits: Option<Vec<BranchCommit>>,
    /// Dailies watches the checkout, so the tab updates as the agent edits.
    pub is_live: bool,
    /// The file whose diff shows, by path: the one chosen while the view lists it, else
    /// its first.
    pub selected: Option<String>,
    pub diff: DiffPane,
    /// Why the core couldn't open the file last chosen in the editor, until another is.
    pub open_problem: Option<String>,
    /// Why the core refused the last staging, unstaging or discarding, until one goes
    /// through.
    pub action_problem: Option<String>,
    /// While the view can be read, in the uncommitted view or while the branch has
    /// something to push.
    pub commit_bar: Option<CommitBar>,
}

impl ChangesTab {
    /// The tab of `session`, with what the model kept of it; `None` until the core was
    /// read.
    pub(crate) fn of(session: &SessionView, memory: &ChangesMemory) -> Option<Self> {
        if memory.changes.is_none() && memory.read_problem.is_none() {
            return None;
        }
        let view = memory.view(session.mode);
        let views = ViewChoice::of(session, memory.counts);
        // Until the view chosen is read, the one read last stays, so nothing flashes.
        let Some(changes) = &memory.changes else {
            return Some(Self {
                session: session.reference(),
                view,
                views,
                problem: memory.read_problem.clone(),
                read_problem: None,
                files: Vec::new(),
                staged_count: 0,
                empty_notice: None,
                totals: None,
                commits: None,
                is_live: false,
                selected: None,
                diff: DiffPane::NoFile,
                open_problem: None,
                action_problem: memory.action_problem.clone(),
                commit_bar: None,
            });
        };
        let files: Vec<ChangedFile> = changes.files.iter().map(ChangedFile::of).collect();
        let is_readable = changes.problem.is_none();
        let shown = ChangesKind::from(changes.view);
        let empty_notice =
            (is_readable && files.is_empty()).then(|| shown.empty_notice().to_owned());
        let totals = is_readable.then_some(Totals {
            lines: LineCount {
                added: changes.added,
                removed: changes.removed,
            },
            view: shown,
        });
        let staged_count = if shown == ChangesKind::Uncommitted {
            changes.staged_count
        } else {
            0
        };
        let commit_bar = is_readable
            .then(|| CommitBar::of(changes, memory))
            .flatten();
        let commits = (is_readable && shown == ChangesKind::Branch)
            .then(|| changes.commits.iter().map(BranchCommit::of).collect());
        let selected = memory
            .selected
            .clone()
            .filter(|path| files.iter().any(|file| file.path == *path));
        let diff = match (&selected, &memory.diff) {
            (None, _) => DiffPane::NoFile,
            (Some(path), Some(read)) if read.path == *path && read.view == view => {
                match &read.diff {
                    Ok(diff) if diff.binary => DiffPane::Binary,
                    Ok(diff) if diff.hunks.is_empty() => DiffPane::NoLineChanges,
                    Ok(diff) => DiffPane::Lines(FileDiff::of(diff)),
                    Err(problem) => DiffPane::Problem(problem.clone()),
                }
            }
            (Some(_), _) => DiffPane::Reading,
        };
        Some(Self {
            session: session.reference(),
            view,
            views,
            problem: changes.problem.clone(),
            read_problem: memory.read_problem.clone(),
            files,
            staged_count,
            empty_notice,
            totals,
            commits,
            is_live: changes.live,
            selected,
            diff,
            open_problem: memory.open_problem.clone(),
            action_problem: memory.action_problem.clone(),
            commit_bar,
        })
    }

    /// Its tab's title: `Changes · 3`, the files the view it shows lists; `Changes` while
    /// it can't be read.
    pub fn title(&self) -> String {
        if self.problem.is_some() {
            "Changes".to_owned()
        } else {
            format!("Changes \u{b7} {}", self.files.len())
        }
    }

    /// `3 files`, the files it lists.
    pub fn file_count(&self) -> String {
        counted(u64::try_from(self.files.len()).unwrap_or(u64::MAX), "file")
    }

    /// Its row of the file at `path`, if it lists it.
    pub fn file(&self, path: &str) -> Option<&ChangedFile> {
        self.files.iter().find(|file| file.path == path)
    }

    /// The row of the file whose diff shows.
    pub fn selected_file(&self) -> Option<&ChangedFile> {
        self.file(self.selected.as_deref()?)
    }

    /// Stage all: some file it lists has changes left to stage.
    pub fn can_stage_all(&self) -> bool {
        self.files
            .iter()
            .any(|file| file.actions().contains(&FileAction::Stage))
    }

    /// Unstage all: something is staged.
    pub fn can_unstage_all(&self) -> bool {
        self.staged_count > 0
    }
}

/// A diff the model read, of the file at `path` in the `view`.
#[derive(Debug, Clone)]
pub(crate) struct ReadDiff {
    pub view: ChangesKind,
    pub path: String,
    /// The diff, or why it couldn't be read.
    pub diff: Result<DiffView, String>,
}

/// What the model keeps of a session's Changes tab between reads of the core.
#[derive(Debug, Clone, Default)]
pub(crate) struct ChangesMemory {
    /// The view the user chose; `None` for the default one.
    pub chosen: Option<ChangesKind>,
    /// The view the core said last; `None` until it was read.
    pub changes: Option<ChangesView>,
    /// Why the core couldn't be read the last time, until it is.
    pub read_problem: Option<String>,
    /// How many files each view lists, as the core said last.
    pub counts: Option<ViewCounts>,
    /// The file the user chose, or the one selected for them.
    pub selected: Option<String>,
    /// The diff read last.
    pub diff: Option<ReadDiff>,
    /// Why the core couldn't open the file last chosen in the editor.
    pub open_problem: Option<String>,
    /// Why the core refused the last staging, unstaging or discarding.
    pub action_problem: Option<String>,
    /// A commit or a push is running.
    pub is_sending: bool,
    /// Why the last commit or push failed.
    pub send_failure: Option<String>,
}

impl ChangesMemory {
    /// The view the tab of a session in `mode` shows: the one chosen, else a worktree
    /// session's branch changes and a single session's uncommitted ones.
    pub fn view(&self, mode: SessionModeView) -> ChangesKind {
        match mode {
            SessionModeView::Single => ChangesKind::Uncommitted,
            SessionModeView::Worktree => self.chosen.unwrap_or(ChangesKind::Branch),
        }
    }

    /// Keeps what reading the `view` gave: its files and both views' counts, and the
    /// selected file while it lists it, else its first; or why it couldn't be read.
    pub fn remember(&mut self, read: Result<ChangesView, CoreError>) {
        match read {
            Ok(changes) => {
                if changes.problem.is_none() {
                    self.counts = Some(ViewCounts {
                        uncommitted: changes.uncommitted_count,
                        branch: changes.branch_count,
                    });
                }
                let paths: Vec<&str> = changes
                    .files
                    .iter()
                    .map(|file| file.path.as_str())
                    .collect();
                self.selected = keeping(self.selected.as_deref(), &paths);
                self.changes = Some(changes);
                self.read_problem = None;
            }
            Err(error) => self.read_problem = Some(error.to_string()),
        }
    }
}

/// `selected` while `paths` still lists it, or else the first of `paths`.
fn keeping(selected: Option<&str>, paths: &[&str]) -> Option<String> {
    selected
        .filter(|selected| paths.contains(selected))
        .or_else(|| paths.first().copied())
        .map(str::to_owned)
}
