//! Settings: choices that apply to all of the user's projects, kept by Dailies on this Mac.
//! There are two: the browser session URLs open in (EN-7), and the editor checkouts and
//! files open in (RV-3). Each is one of the known apps below, or its default.

use std::error::Error;
use std::fmt;
use std::str::FromStr;

/// A browser Dailies knows, opened by its macOS bundle identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Browser {
    Chrome,
    Firefox,
    Safari,
    Arc,
    Brave,
    Edge,
}

impl Browser {
    /// Every known browser, in the order lists show them.
    pub const ALL: [Self; 6] = [
        Self::Chrome,
        Self::Firefox,
        Self::Safari,
        Self::Arc,
        Self::Brave,
        Self::Edge,
    ];

    /// How commands and the store name it.
    pub fn key(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Firefox => "firefox",
            Self::Safari => "safari",
            Self::Arc => "arc",
            Self::Brave => "brave",
            Self::Edge => "edge",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Chrome => "Google Chrome",
            Self::Firefox => "Firefox",
            Self::Safari => "Safari",
            Self::Arc => "Arc",
            Self::Brave => "Brave Browser",
            Self::Edge => "Microsoft Edge",
        }
    }

    pub fn bundle_id(self) -> &'static str {
        match self {
            Self::Chrome => "com.google.Chrome",
            Self::Firefox => "org.mozilla.firefox",
            Self::Safari => "com.apple.Safari",
            Self::Arc => "company.thebrowser.Browser",
            Self::Brave => "com.brave.Browser",
            Self::Edge => "com.microsoft.edgemac",
        }
    }

    /// Safari doesn't resolve `*.localhost` until the clean URLs setup (EN-6) is done.
    pub fn needs_clean_urls(self) -> bool {
        self == Self::Safari
    }
}

/// An editor Dailies knows, opened by its macOS bundle identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Editor {
    VsCode,
    Cursor,
    PhpStorm,
    Zed,
    Sublime,
}

impl Editor {
    /// Every known editor, in the order lists show them and First detected tries them.
    pub const ALL: [Self; 5] = [
        Self::VsCode,
        Self::Cursor,
        Self::PhpStorm,
        Self::Zed,
        Self::Sublime,
    ];

    /// How commands and the store name it.
    pub fn key(self) -> &'static str {
        match self {
            Self::VsCode => "vscode",
            Self::Cursor => "cursor",
            Self::PhpStorm => "phpstorm",
            Self::Zed => "zed",
            Self::Sublime => "sublime",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::VsCode => "Visual Studio Code",
            Self::Cursor => "Cursor",
            Self::PhpStorm => "PhpStorm",
            Self::Zed => "Zed",
            Self::Sublime => "Sublime Text",
        }
    }

    pub fn bundle_id(self) -> &'static str {
        match self {
            Self::VsCode => "com.microsoft.VSCode",
            Self::Cursor => "com.todesktop.230313mzl4w4u92",
            Self::PhpStorm => "com.jetbrains.PhpStorm",
            Self::Zed => "dev.zed.Zed",
            Self::Sublime => "com.sublimetext.4",
        }
    }

    /// The first editor in list order that `is_detected`, which First detected opens in.
    pub fn first_detected(is_detected: impl Fn(Self) -> bool) -> Option<Self> {
        Self::ALL.into_iter().find(|editor| is_detected(*editor))
    }
}

impl fmt::Display for Browser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl fmt::Display for Editor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Browser {
    type Err = UnknownApp;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        known(&Self::ALL, Self::key, "browser", text)
    }
}

impl FromStr for Editor {
    type Err = UnknownApp;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        known(&Self::ALL, Self::key, "editor", text)
    }
}

/// The app in `all` whose key is `text`.
fn known<T: Copy>(
    all: &[T],
    key: fn(T) -> &'static str,
    kind: &'static str,
    text: &str,
) -> Result<T, UnknownApp> {
    all.iter()
        .copied()
        .find(|app| key(*app) == text)
        .ok_or_else(|| UnknownApp {
            kind,
            key: text.to_owned(),
            known: all.iter().map(|app| key(*app)).collect(),
        })
}

/// A key that names no known browser or editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownApp {
    /// `browser` or `editor`.
    kind: &'static str,
    key: String,
    known: Vec<&'static str>,
}

impl fmt::Display for UnknownApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "there is no {} `{}`: choose {}",
            self.kind,
            self.key,
            one_of(&self.known)
        )
    }
}

impl Error for UnknownApp {}

/// `a, b or c`.
pub fn one_of(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// The browser setting: where session URLs open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BrowserSetting {
    /// The command in `$BROWSER` when the host has one, otherwise the system's default
    /// browser.
    #[default]
    SystemDefault,
    Chosen(Browser),
}

impl BrowserSetting {
    /// The chosen browser; `None` for System default.
    pub fn chosen(self) -> Option<Browser> {
        match self {
            Self::SystemDefault => None,
            Self::Chosen(browser) => Some(browser),
        }
    }
}

impl From<Option<Browser>> for BrowserSetting {
    /// `None` is System default.
    fn from(browser: Option<Browser>) -> Self {
        browser.map_or(Self::SystemDefault, Self::Chosen)
    }
}

/// The editor setting: where checkouts and files open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditorSetting {
    /// The first detected editor in list order, at the moment of opening.
    #[default]
    FirstDetected,
    Chosen(Editor),
}

impl EditorSetting {
    /// The chosen editor; `None` for First detected.
    pub fn chosen(self) -> Option<Editor> {
        match self {
            Self::FirstDetected => None,
            Self::Chosen(editor) => Some(editor),
        }
    }
}

impl From<Option<Editor>> for EditorSetting {
    /// `None` is First detected.
    fn from(editor: Option<Editor>) -> Self {
        editor.map_or(Self::FirstDetected, Self::Chosen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_browser_reads_back_from_its_key() {
        let keys: Vec<&str> = Browser::ALL.iter().map(|browser| browser.key()).collect();
        assert_eq!(
            keys,
            ["chrome", "firefox", "safari", "arc", "brave", "edge"]
        );
        for browser in Browser::ALL {
            assert_eq!(browser.key().parse::<Browser>(), Ok(browser));
        }
    }

    #[test]
    fn each_editor_reads_back_from_its_key() {
        let keys: Vec<&str> = Editor::ALL.iter().map(|editor| editor.key()).collect();
        assert_eq!(keys, ["vscode", "cursor", "phpstorm", "zed", "sublime"]);
        for editor in Editor::ALL {
            assert_eq!(editor.key().parse::<Editor>(), Ok(editor));
        }
    }

    #[test]
    fn an_unknown_key_names_the_known_ones() {
        let browser = "netscape".parse::<Browser>().unwrap_err();
        let editor = "vim".parse::<Editor>().unwrap_err();

        assert_eq!(
            browser.to_string(),
            "there is no browser `netscape`: choose chrome, firefox, safari, arc, brave or edge"
        );
        assert_eq!(
            editor.to_string(),
            "there is no editor `vim`: choose vscode, cursor, phpstorm, zed or sublime"
        );
    }

    #[test]
    fn only_safari_needs_clean_urls() {
        let needing: Vec<Browser> = Browser::ALL
            .into_iter()
            .filter(|browser| browser.needs_clean_urls())
            .collect();
        assert_eq!(needing, [Browser::Safari]);
    }

    #[test]
    fn first_detected_is_the_first_detected_editor_in_list_order() {
        let detected = [Editor::Sublime, Editor::PhpStorm];

        assert_eq!(
            Editor::first_detected(|editor| detected.contains(&editor)),
            Some(Editor::PhpStorm)
        );
        assert_eq!(Editor::first_detected(|_| false), None);
    }

    #[test]
    fn the_settings_default_to_system_default_and_first_detected() {
        assert_eq!(BrowserSetting::default(), BrowserSetting::SystemDefault);
        assert_eq!(EditorSetting::default(), EditorSetting::FirstDetected);
    }
}
