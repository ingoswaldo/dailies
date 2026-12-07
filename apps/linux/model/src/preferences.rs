//! The app's own preferences, which aren't settings the core keeps: how the Changes tab lays
//! out diffs, as the macOS app keeps it in its defaults. They live in a key file under the
//! user's config folder, read once at launch and written on each change; a file that can't
//! be read leaves the defaults.

use std::path::{Path, PathBuf};

use tracing::{debug, warn};

const CHANGES: &str = "changes";
const DIFF_LAYOUT: &str = "diff-layout";

/// How the Changes tab lays out a diff.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, glib::Enum)]
#[enum_type(name = "DailiesDiffLayout")]
pub enum DiffLayout {
    /// Old and new lines in one column, as git prints them.
    #[default]
    Unified,
    /// The old lines on the left, the new on the right, paired by the core.
    Split,
}

impl DiffLayout {
    /// How the preferences file names it.
    fn key(self) -> &'static str {
        match self {
            Self::Unified => "unified",
            Self::Split => "split",
        }
    }

    fn of_key(key: &str) -> Option<Self> {
        [Self::Unified, Self::Split]
            .into_iter()
            .find(|layout| layout.key() == key)
    }
}

/// Where the app keeps its preferences: `~/.config/dailies/linux-app.ini`.
pub fn preferences_file() -> PathBuf {
    glib::user_config_dir()
        .join("dailies")
        .join("linux-app.ini")
}

/// The diff layout `file` holds; the default when it holds none or can't be read.
pub(crate) fn read_diff_layout(file: &Path) -> DiffLayout {
    let keys = glib::KeyFile::new();
    if let Err(error) = keys.load_from_file(file, glib::KeyFileFlags::NONE) {
        debug!(%error, file = %file.display(), "no preferences to read");
        return DiffLayout::default();
    }
    keys.string(CHANGES, DIFF_LAYOUT)
        .ok()
        .and_then(|key| DiffLayout::of_key(&key))
        .unwrap_or_default()
}

/// Writes `layout` to `file`, keeping what else it holds.
pub(crate) fn write_diff_layout(file: &Path, layout: DiffLayout) {
    let keys = glib::KeyFile::new();
    // A missing file starts empty; an unreadable one is replaced.
    let _ = keys.load_from_file(file, glib::KeyFileFlags::KEEP_COMMENTS);
    keys.set_string(CHANGES, DIFF_LAYOUT, layout.key());
    let written = match file.parent() {
        Some(folder) => std::fs::create_dir_all(folder).map_err(|error| error.to_string()),
        None => Ok(()),
    }
    .and_then(|()| keys.save_to_file(file).map_err(|error| error.to_string()));
    if let Err(error) = written {
        warn!(%error, file = %file.display(), "could not save the preferences");
    }
}
