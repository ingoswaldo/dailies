//! A session's Changes tab: its uncommitted changes and, for a worktree session, its
//! branch changes, as a file list beside the selected file's diff (RV-1, RV-2).

mod changed_file_row;
mod changes_tab;
mod diff_text;
mod line_counts;

use dailies_linux_model::FileKind;

pub use self::changed_file_row::ChangedFileRow;
pub use self::changes_tab::ChangesTab;
pub use self::diff_text::DiffText;
pub use self::line_counts::LineCounts;

/// The style class of `kind`'s letter, as the macOS app colours it: added and untracked
/// files green, deleted red, modified and renamed blue.
fn kind_class(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Added | FileKind::Untracked => "added",
        FileKind::Deleted => "deleted",
        FileKind::Modified | FileKind::Renamed => "modified",
    }
}
