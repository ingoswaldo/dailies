//! Settings (EN-7, RV-3): the known browsers and editors, which are detected and chosen,
//! and what opening a checkout in the editor opened.

use std::path::PathBuf;

use dailies_domain::settings::{Browser, Editor};
use serde::{Deserialize, Serialize};

/// A known browser or editor, by key and name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownAppView {
    /// How `dailies settings` names it.
    pub key: String,
    pub name: String,
}

impl From<Browser> for KnownAppView {
    fn from(browser: Browser) -> Self {
        Self {
            key: browser.key().to_owned(),
            name: browser.name().to_owned(),
        }
    }
}

impl From<Editor> for KnownAppView {
    fn from(editor: Editor) -> Self {
        Self {
            key: editor.key().to_owned(),
            name: editor.name().to_owned(),
        }
    }
}

/// The settings: the browser and the editor in use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsView {
    /// The chosen browser; `None` for System default: the command in `$BROWSER` when the
    /// host has one, otherwise the system's default browser.
    pub browser: Option<KnownAppView>,
    /// The chosen editor; `None` for First detected.
    pub editor: Option<KnownAppView>,
    /// The editor First detected opens in right now: the first detected editor in list
    /// order; `None` when no editor is detected.
    pub first_detected_editor: Option<KnownAppView>,
}

/// A known browser, in list order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserView {
    pub key: String,
    pub name: String,
    /// macOS has an app installed with its bundle identifier, as of this listing.
    pub detected: bool,
    /// It is the browser setting.
    pub chosen: bool,
    /// It doesn't open session URLs until the clean URLs setup (EN-6) is done: Safari.
    pub needs_clean_urls: bool,
}

/// A known editor, in list order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorView {
    pub key: String,
    pub name: String,
    /// macOS has an app installed with its bundle identifier, as of this listing.
    pub detected: bool,
    /// It is the editor setting.
    pub chosen: bool,
}

/// What opening a checkout, or a path inside one, in the editor did (RV-3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorOpenedView {
    /// The editor it opened in.
    pub editor: KnownAppView,
    /// The checkout: a worktree session's worktree, or the main checkout.
    pub checkout: PathBuf,
    /// What opened: the checkout, or the file or folder inside it.
    pub opened: PathBuf,
}
