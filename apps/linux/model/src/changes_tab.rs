//! The selected session's Changes tab (RV-1, RV-2): its uncommitted changes or, for a
//! worktree session, its branch changes, as a file list beside the selected file's diff,
//! worded as the macOS app's. The model reads the core again each time it says the
//! session's changes changed, so the tab is live and never polls.

use dailies_core::view_models::{
    BranchCommitView, ChangedFileView, ChangesKindView, ChangesView, DiffLineKind as CoreLineKind,
    DiffView, FileKindView, SessionModeView, SessionView,
};

use crate::core::CoreError;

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

    fn of(file: &ChangedFileView) -> Self {
        Self {
            path: file.path.clone(),
            old_path: file.old_path.clone(),
            kind: file.kind.into(),
            lines: LineCount::of_file(file),
        }
    }
}

/// `count` of `noun`: `1 line`, `3 lines`.
fn counted(count: impl Into<u64>, noun: &str) -> String {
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
            hunks: diff
                .hunks
                .iter()
                .map(|hunk| DiffHunk {
                    header: hunk.header.clone(),
                    lines: hunk
                        .lines
                        .iter()
                        .map(|line| DiffLine {
                            kind: match line.kind {
                                CoreLineKind::Context => DiffLineKind::Context,
                                CoreLineKind::Added => DiffLineKind::Added,
                                CoreLineKind::Removed => DiffLineKind::Removed,
                            },
                            old: line.old,
                            new: line.new,
                            text: line.text.clone(),
                            no_newline: line.no_newline,
                        })
                        .collect(),
                })
                .collect(),
            truncated: diff.truncated,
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
                empty_notice: None,
                totals: None,
                commits: None,
                is_live: false,
                selected: None,
                diff: DiffPane::NoFile,
                open_problem: None,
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
            empty_notice,
            totals,
            commits,
            is_live: changes.live,
            selected,
            diff,
            open_problem: memory.open_problem.clone(),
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
