//! A session's changes (RV-1, RV-2): its uncommitted changes and branch changes as diffs,
//! the rows a split diff shows, and which paths the Changes actions accept.

use std::error::Error;
use std::fmt;

use crate::checkout_path::{CheckoutPath, CheckoutPathError};

/// The diff lines a file diff keeps; one with more is truncated.
pub const DIFF_LINE_LIMIT: usize = 10_000;

/// Which of a session's changes: its uncommitted changes, or its branch changes, which a
/// worktree session alone has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangesKind {
    Uncommitted,
    Branch,
}

/// One file of a session's changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// Relative to the checkout.
    pub path: String,
    /// Where a renamed file was.
    pub old_path: Option<String>,
    pub kind: FileKind,
    pub lines: LineCounts,
    /// Whether its changes are in the index: in the uncommitted changes only.
    pub staging: Option<StagingState>,
}

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Added,
    /// Changed, or changed type, or a submodule that moved.
    Modified,
    Deleted,
    Renamed,
    /// New, and not yet known to git.
    Untracked,
}

/// How many lines a file's changes add and remove, or that it is binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineCounts {
    Text { added: u32, removed: u32 },
    Binary,
}

/// Whether an uncommitted file's changes are staged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StagingState {
    Staged,
    Unstaged,
    /// Some in the index, more in the working tree.
    Partly,
}

/// What a line of a diff is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// The same on both sides.
    Context,
    Added,
    Removed,
}

/// One line of a hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    /// The line without its newline.
    pub text: String,
    /// Its number in the old file; `None` for an added line.
    pub old: Option<u32>,
    /// Its number in the new file; `None` for a removed line.
    pub new: Option<u32>,
    /// It is the last line of its file, which has no newline at the end.
    pub no_newline: bool,
}

/// A part of a file that changed, as git groups it: its header line and its lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// `@@ -28,6 +28,16 @@`, then git's function context, if any.
    pub header: String,
    pub lines: Vec<DiffLine>,
}

/// One file's diff, read from what `git diff` wrote for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileDiff {
    pub hunks: Vec<Hunk>,
    /// Git found the file binary, so it has no hunks.
    pub binary: bool,
    /// The diff had more lines than the limit, and only the first ones are kept.
    pub truncated: bool,
}

/// Reads what `git diff` wrote for one file into hunks, keeping their first `limit` lines.
pub fn parse_diff(text: &str, limit: usize) -> FileDiff {
    let mut diff = FileDiff::default();
    let mut kept = 0;
    // Where the hunk being read is, and how many of its lines on each side are still to come.
    let mut position = None::<Position>;
    for raw in text.strip_suffix('\n').unwrap_or(text).split('\n') {
        let in_hunk = position.is_some_and(|at: Position| at.old_left > 0 || at.new_left > 0);
        if !in_hunk {
            if let Some(start) = HunkStart::parse(raw) {
                if kept >= limit {
                    diff.truncated = true;
                    break;
                }
                diff.hunks.push(Hunk {
                    header: raw.to_owned(),
                    lines: Vec::new(),
                });
                position = Some(start.position());
            } else if raw.starts_with('\\') {
                mark_no_newline(&mut diff);
            } else if position.is_none() && raw.starts_with("Binary files ") {
                diff.binary = true;
            }
            continue;
        }
        if raw.starts_with('\\') {
            mark_no_newline(&mut diff);
            continue;
        }
        if kept >= limit {
            diff.truncated = true;
            break;
        }
        let Some(at) = position.as_mut() else {
            continue;
        };
        let (kind, text) = match raw.split_at_checked(1) {
            Some(("+", text)) => (LineKind::Added, text),
            Some(("-", text)) => (LineKind::Removed, text),
            Some((_, text)) => (LineKind::Context, text),
            // A blank context line whose space was lost.
            None => (LineKind::Context, ""),
        };
        let (old, new) = at.take(kind);
        if let Some(hunk) = diff.hunks.last_mut() {
            hunk.lines.push(DiffLine {
                kind,
                text: text.to_owned(),
                old,
                new,
                no_newline: false,
            });
            kept += 1;
        }
    }
    diff
}

/// `\ No newline at end of file` follows the line it is about.
fn mark_no_newline(diff: &mut FileDiff) {
    if let Some(line) = diff.hunks.last_mut().and_then(|hunk| hunk.lines.last_mut()) {
        line.no_newline = true;
    }
}

/// What a hunk header says: `@@ -<old>[,<count>] +<new>[,<count>] @@`.
#[derive(Debug, Clone, Copy)]
struct HunkStart {
    old: u32,
    old_count: u32,
    new: u32,
    new_count: u32,
}

impl HunkStart {
    fn parse(line: &str) -> Option<Self> {
        let ranges = line.strip_prefix("@@ -")?;
        let (ranges, _) = ranges.split_once(" @@")?;
        let (old, new) = ranges.split_once(" +")?;
        let range = |text: &str| -> Option<(u32, u32)> {
            match text.split_once(',') {
                Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
                None => Some((text.parse().ok()?, 1)),
            }
        };
        let ((old, old_count), (new, new_count)) = (range(old)?, range(new)?);
        Some(Self {
            old,
            old_count,
            new,
            new_count,
        })
    }

    fn position(self) -> Position {
        Position {
            old: self.old,
            new: self.new,
            old_left: self.old_count,
            new_left: self.new_count,
        }
    }
}

/// The next line numbers of a hunk being read, and how many lines each side has left.
#[derive(Debug, Clone, Copy)]
struct Position {
    old: u32,
    new: u32,
    old_left: u32,
    new_left: u32,
}

impl Position {
    /// The old and new numbers of the next line, which is a `kind` line.
    fn take(&mut self, kind: LineKind) -> (Option<u32>, Option<u32>) {
        let old = (kind != LineKind::Added).then(|| {
            self.old_left = self.old_left.saturating_sub(1);
            self.old += 1;
            self.old - 1
        });
        let new = (kind != LineKind::Removed).then(|| {
            self.new_left = self.new_left.saturating_sub(1);
            self.new += 1;
            self.new - 1
        });
        (old, new)
    }
}

/// A row of a split diff: the old side's line on the left, the new side's on the right,
/// each an index into the hunk's lines. A context line is on both sides; a removed line
/// sits next to the added line that replaced it, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitRow {
    pub left: Option<usize>,
    pub right: Option<usize>,
}

/// The rows a split diff shows for one hunk's `lines`.
pub fn split_rows(lines: &[DiffLine]) -> Vec<SplitRow> {
    let mut rows = Vec::with_capacity(lines.len());
    let mut index = 0;
    while index < lines.len() {
        if lines[index].kind == LineKind::Context {
            rows.push(SplitRow {
                left: Some(index),
                right: Some(index),
            });
            index += 1;
            continue;
        }
        // A block of changes: its removed lines, then the added lines that replace them.
        let removed_from = index;
        while index < lines.len() && lines[index].kind == LineKind::Removed {
            index += 1;
        }
        let added_from = index;
        while index < lines.len() && lines[index].kind == LineKind::Added {
            index += 1;
        }
        let (removed, added) = (removed_from..added_from, added_from..index);
        for offset in 0..removed.len().max(added.len()) {
            rows.push(SplitRow {
                left: (offset < removed.len()).then(|| removed.start + offset),
                right: (offset < added.len()).then(|| added.start + offset),
            });
        }
    }
    rows
}

/// The files of `requested` an action on uncommitted changes takes: each must be one of
/// `listed`, the paths the uncommitted view lists, relative to the checkout. An absolute
/// path, one that goes up with `..`, or any path not listed is refused, and so is the whole
/// request, so an action never reaches a file the user wasn't shown.
pub fn listed_paths<S: AsRef<str>>(
    requested: &[S],
    listed: &[&str],
) -> Result<Vec<CheckoutPath>, PathRefused> {
    if requested.is_empty() {
        return Err(PathRefused::Nothing);
    }
    requested
        .iter()
        .map(|path| {
            let path: CheckoutPath = path.as_ref().parse().map_err(PathRefused::Outside)?;
            if listed.contains(&path.as_str()) {
                Ok(path)
            } else {
                Err(PathRefused::NotListed(path.to_string()))
            }
        })
        .collect()
}

/// Why an action on uncommitted changes refused a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathRefused {
    /// No path was given.
    Nothing,
    /// The path leaves the checkout, or names nothing.
    Outside(CheckoutPathError),
    /// The path isn't one of the uncommitted changes.
    NotListed(String),
}

impl fmt::Display for PathRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("name at least one changed file"),
            Self::Outside(error) => write!(f, "{error}"),
            Self::NotListed(path) => write!(
                f,
                "`{path}` isn't one of the uncommitted changes; name a file the uncommitted \
                 view lists, relative to the checkout"
            ),
        }
    }
}

impl Error for PathRefused {}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: LineKind) -> DiffLine {
        DiffLine {
            kind,
            text: String::new(),
            old: None,
            new: None,
            no_newline: false,
        }
    }

    /// `lines` from a sketch: ` ` context, `+` added, `-` removed.
    fn lines(sketch: &str) -> Vec<DiffLine> {
        sketch
            .chars()
            .map(|mark| match mark {
                ' ' => line(LineKind::Context),
                '+' => line(LineKind::Added),
                '-' => line(LineKind::Removed),
                _ => panic!("unknown mark {mark}"),
            })
            .collect()
    }

    fn row(left: Option<usize>, right: Option<usize>) -> SplitRow {
        SplitRow { left, right }
    }

    #[test]
    fn context_lines_sit_on_both_sides() {
        assert_eq!(
            split_rows(&lines("   ")),
            [
                row(Some(0), Some(0)),
                row(Some(1), Some(1)),
                row(Some(2), Some(2))
            ]
        );
    }

    #[test]
    fn pure_additions_sit_on_the_right_with_nothing_on_the_left() {
        assert_eq!(
            split_rows(&lines(" ++ ")),
            [
                row(Some(0), Some(0)),
                row(None, Some(1)),
                row(None, Some(2)),
                row(Some(3), Some(3)),
            ]
        );
    }

    #[test]
    fn pure_removals_sit_on_the_left_with_nothing_on_the_right() {
        assert_eq!(
            split_rows(&lines(" --")),
            [
                row(Some(0), Some(0)),
                row(Some(1), None),
                row(Some(2), None)
            ]
        );
    }

    #[test]
    fn removed_lines_sit_next_to_the_added_lines_that_replace_them() {
        assert_eq!(
            split_rows(&lines(" --+++ ")),
            [
                row(Some(0), Some(0)),
                row(Some(1), Some(3)),
                row(Some(2), Some(4)),
                row(None, Some(5)),
                row(Some(6), Some(6)),
            ]
        );
    }

    /// What `git diff` wrote for a file changed in two places, its last line without a
    /// newline.
    const TWO_HUNKS: &str = "\
diff --git a/app/Checkout.php b/app/Checkout.php
index 3b18e51..a8f2c90 100644
--- a/app/Checkout.php
+++ b/app/Checkout.php
@@ -2,3 +2,4 @@ class CheckoutController extends Controller
 one
-two
+deux
+zwei
 three
@@ -10,2 +11,2 @@ public function store()
 ten
-eleven
\\ No newline at end of file
+onze
\\ No newline at end of file
";

    /// Each line of `hunk` as `(mark, text, old, new)`.
    fn sketched(hunk: &Hunk) -> Vec<(char, &str, Option<u32>, Option<u32>)> {
        hunk.lines
            .iter()
            .map(|line| {
                let mark = match line.kind {
                    LineKind::Context => ' ',
                    LineKind::Added => '+',
                    LineKind::Removed => '-',
                };
                (mark, line.text.as_str(), line.old, line.new)
            })
            .collect()
    }

    #[test]
    fn a_diff_reads_as_hunks_with_their_headers_and_line_numbers() {
        let diff = parse_diff(TWO_HUNKS, 100);

        assert!(!diff.binary && !diff.truncated);
        let headers: Vec<&str> = diff.hunks.iter().map(|hunk| hunk.header.as_str()).collect();
        assert_eq!(
            headers,
            [
                "@@ -2,3 +2,4 @@ class CheckoutController extends Controller",
                "@@ -10,2 +11,2 @@ public function store()"
            ]
        );
        assert_eq!(
            sketched(&diff.hunks[0]),
            [
                (' ', "one", Some(2), Some(2)),
                ('-', "two", Some(3), None),
                ('+', "deux", None, Some(3)),
                ('+', "zwei", None, Some(4)),
                (' ', "three", Some(4), Some(5)),
            ]
        );
        assert_eq!(
            sketched(&diff.hunks[1]),
            [
                (' ', "ten", Some(10), Some(11)),
                ('-', "eleven", Some(11), None),
                ('+', "onze", None, Some(12)),
            ]
        );
    }

    #[test]
    fn no_newline_at_the_end_marks_the_line_before_it() {
        let diff = parse_diff(TWO_HUNKS, 100);

        let flagged: Vec<&str> = diff
            .hunks
            .iter()
            .flat_map(|hunk| &hunk.lines)
            .filter(|line| line.no_newline)
            .map(|line| line.text.as_str())
            .collect();
        assert_eq!(flagged, ["eleven", "onze"]);
    }

    #[test]
    fn each_hunk_of_a_diff_splits_on_its_own() {
        let diff = parse_diff(TWO_HUNKS, 100);

        let rows: Vec<Vec<SplitRow>> = diff
            .hunks
            .iter()
            .map(|hunk| split_rows(&hunk.lines))
            .collect();
        assert_eq!(
            rows,
            [
                vec![
                    row(Some(0), Some(0)),
                    row(Some(1), Some(2)),
                    row(None, Some(3)),
                    row(Some(4), Some(4)),
                ],
                vec![row(Some(0), Some(0)), row(Some(1), Some(2))],
            ]
        );
    }

    #[test]
    fn a_binary_file_has_no_hunks() {
        let diff = parse_diff(
            "diff --git a/logo.png b/logo.png\nindex 1..2 100644\nBinary files a/logo.png and b/logo.png differ\n",
            100,
        );

        assert!(diff.binary);
        assert_eq!(diff.hunks, []);
    }

    #[test]
    fn a_diff_over_the_limit_keeps_its_first_lines_and_says_so() {
        let diff = parse_diff(TWO_HUNKS, 6);

        assert!(diff.truncated);
        let kept: usize = diff.hunks.iter().map(|hunk| hunk.lines.len()).sum();
        assert_eq!(kept, 6);
        assert_eq!(sketched(&diff.hunks[1]), [(' ', "ten", Some(10), Some(11))]);
    }

    #[test]
    fn a_line_that_looks_like_a_file_header_inside_a_hunk_is_a_line() {
        let diff = parse_diff("@@ -1 +1 @@\n--- a\n+++ b\n", 100);

        assert_eq!(
            sketched(&diff.hunks[0]),
            [('-', "-- a", Some(1), None), ('+', "++ b", None, Some(1))]
        );
    }

    const LISTED: &[&str] = &["app/Checkout.php", "routes/web.php"];

    #[test]
    fn listed_paths_are_taken() {
        let taken = listed_paths(&["routes/web.php", "./app//Checkout.php"], LISTED).unwrap();

        let taken: Vec<&str> = taken.iter().map(CheckoutPath::as_str).collect();
        assert_eq!(taken, ["routes/web.php", "app/Checkout.php"]);
    }

    #[test]
    fn an_absolute_path_is_refused_even_inside_the_checkout() {
        let refused = listed_paths(&["/repo/app/Checkout.php"], LISTED).unwrap_err();

        assert!(matches!(refused, PathRefused::Outside(_)), "{refused:?}");
    }

    #[test]
    fn a_path_going_up_is_refused_even_when_it_comes_back() {
        for path in ["../etc/passwd", "app/../app/Checkout.php"] {
            let refused = listed_paths(&[path], LISTED).unwrap_err();

            assert!(
                matches!(refused, PathRefused::Outside(_)),
                "{path}: {refused:?}"
            );
        }
    }

    #[test]
    fn a_path_the_view_does_not_list_refuses_the_whole_request() {
        let refused = listed_paths(&["routes/web.php", "vendor/autoload.php"], LISTED).unwrap_err();

        assert_eq!(
            refused,
            PathRefused::NotListed("vendor/autoload.php".to_owned())
        );
    }

    #[test]
    fn no_path_at_all_is_refused() {
        assert_eq!(listed_paths::<&str>(&[], LISTED), Err(PathRefused::Nothing));
    }

    #[test]
    fn an_addition_after_context_does_not_pair_with_an_earlier_removal() {
        assert_eq!(
            split_rows(&lines("- +")),
            [
                row(Some(0), None),
                row(Some(1), Some(1)),
                row(None, Some(2))
            ]
        );
    }
}
