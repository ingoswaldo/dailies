//! Settings: choices that apply to all of the user's projects, kept by Dailies on this Mac:
//! the browser session URLs open in (EN-7), the editor checkouts and files open in (RV-3),
//! each one of the known apps below or its default, and the session URL port and clean URLs
//! (EN-6).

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

/// The session URL port when nothing else is chosen: the port the proxy serves session URLs
/// on, and the port in every session URL while clean URLs are off (EN-6, ADR-0003).
pub const DEFAULT_SESSION_URL_PORT: u16 = 7443;

/// The port session URLs have while clean URLs are on: HTTPS's own, so no port is written.
pub const CLEAN_URL_PORT: u16 = 443;

/// `port` as the session URL port setting: one a program can listen on without admin rights,
/// below which the proxy couldn't start.
pub fn session_url_port(port: u16) -> Result<u16, PrivilegedPort> {
    unprivileged(port, PortSetting::SessionUrl)
}

/// The resolver port when nothing else is chosen: the UDP port on `127.0.0.1` the clean URLs
/// resolver answers on, which `/etc/resolver/localhost` names (ADR-0014).
pub const DEFAULT_RESOLVER_PORT: u16 = 7053;

/// `port` as the resolver port setting: one a program can listen on without admin rights.
pub fn resolver_port(port: u16) -> Result<u16, PrivilegedPort> {
    unprivileged(port, PortSetting::Resolver)
}

fn unprivileged(port: u16, setting: PortSetting) -> Result<u16, PrivilegedPort> {
    if port < FIRST_UNPRIVILEGED_PORT {
        return Err(PrivilegedPort { port, setting });
    }
    Ok(port)
}

/// Ports below this one need admin rights to listen on.
const FIRST_UNPRIVILEGED_PORT: u16 = 1024;

/// A port setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PortSetting {
    SessionUrl,
    Resolver,
}

/// A port setting only an admin could listen on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrivilegedPort {
    port: u16,
    setting: PortSetting,
}

impl fmt::Display for PrivilegedPort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, note) = match self.setting {
            PortSetting::SessionUrl => (
                "session URL port",
                "; clean URLs drop the port without admin rights",
            ),
            PortSetting::Resolver => ("resolver port", ""),
        };
        write!(
            f,
            "the {name} can't be {}: choose one from {FIRST_UNPRIVILEGED_PORT} to 65535, as \
             only an admin can listen below {FIRST_UNPRIVILEGED_PORT}{note}",
            self.port
        )
    }
}

impl Error for PrivilegedPort {}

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
    fn a_session_url_port_must_be_one_a_program_can_listen_on_without_admin_rights() {
        assert_eq!(session_url_port(7443), Ok(7443));
        assert_eq!(session_url_port(1024), Ok(1024));
        assert_eq!(session_url_port(65535), Ok(65535));
        let refused = session_url_port(443).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "the session URL port can't be 443: choose one from 1024 to 65535, as only an \
             admin can listen below 1024; clean URLs drop the port without admin rights"
        );
        assert!(session_url_port(0).is_err());
    }

    #[test]
    fn a_resolver_port_must_be_one_a_program_can_listen_on_without_admin_rights() {
        assert_eq!(resolver_port(7053), Ok(7053));
        assert_eq!(
            resolver_port(53).unwrap_err().to_string(),
            "the resolver port can't be 53: choose one from 1024 to 65535, as only an admin \
             can listen below 1024"
        );
    }

    #[test]
    fn the_settings_default_to_system_default_and_first_detected() {
        assert_eq!(BrowserSetting::default(), BrowserSetting::SystemDefault);
        assert_eq!(EditorSetting::default(), EditorSetting::FirstDetected);
    }
}
