//! Settings (EN-6, EN-7, RV-3): the known browsers and editors, which are detected and
//! chosen, what opening a checkout in the editor opened, the session URL port, clean URLs,
//! and the certificate authority's trust.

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

/// The settings: the browser and the editor in use, the session URL port and clean URLs.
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
    /// The port the proxy listens on when the host starts.
    pub session_url_port: u16,
    /// The port the proxy listens on now: the session URL port as it was when the host
    /// started, unless `dailies serve --proxy-port` chose another.
    pub proxy_port: u16,
    /// Clean URLs are set up and on.
    pub clean_urls: bool,
    /// The UDP port on `127.0.0.1` the clean URLs resolver answers on.
    pub resolver_port: u16,
}

/// Clean URLs (EN-6, ADR-0014), as the setting says and the system is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanUrlsView {
    /// The clean URLs setting.
    pub on: bool,
    /// What answers on port 443, which session URLs leave out only while it is Dailies.
    pub port_443: Port443View,
    /// Dailies may take port 443: it holds it already, or nothing answers there and neither
    /// Valet's nor Herd's config claims it. The app registers its `LaunchAgent` only then.
    pub take_port_443: bool,
    /// macOS resolves names under `localhost` to loopback, so Safari, Node and PHP reach
    /// session URLs.
    pub resolves: bool,
    /// Dailies' resolver runs, on this UDP port of `127.0.0.1`.
    pub resolver_port: Option<u16>,
    /// The admin command that writes `/etc/resolver/localhost`, while the resolver runs and
    /// macOS doesn't resolve `*.localhost` names without it (macOS 14 and 15).
    pub install_command: Option<String>,
    /// The admin command that removes `/etc/resolver/localhost`: there while the file is.
    pub remove_command: Option<String>,
    /// While clean URLs are on: what isn't as they need, and what to do.
    pub problem: Option<String>,
    /// Every session URL's form now, such as `https://<session>.<project>.localhost:7443`.
    pub url_pattern: String,
    /// A session URL as it reads with clean URLs: `https://feature-x.shop.localhost`.
    pub example_url: String,
}

/// What answers on `127.0.0.1:443`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Port443View {
    /// Not checked.
    Unchecked,
    /// Dailies' proxy, through its `LaunchAgent`.
    Dailies,
    /// Nothing: Dailies' `LaunchAgent` isn't registered, or is turned off in Login Items.
    Nothing,
    /// Another program, such as Valet's or Herd's nginx.
    Other,
}

/// Dailies' certificate authority and whether the system trusts it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertificateAuthorityView {
    /// Its certificate, the one the system trusts.
    pub certificate: PathBuf,
    /// Whether macOS trusts it as a root; `None` where Dailies can't tell (not macOS).
    pub trusted: Option<bool>,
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

/// What opening in the browser opened (EN-7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserOpenedView {
    /// A worktree session's session URL, or a main checkout URL.
    pub url: String,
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
