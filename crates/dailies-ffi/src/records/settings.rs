//! What Settings reads, as `UniFFI` records: the settings, the known browsers and editors
//! (EN-7, RV-3) and what opening in one did; and for Domains & HTTPS (EN-6, ADR-0014) the
//! session URL port, clean URLs as the system is, and the certificate authority's trust.

use dailies_core::view_models;

/// A known browser or editor, by key and name.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KnownAppView {
    pub key: String,
    pub name: String,
}

impl From<view_models::KnownAppView> for KnownAppView {
    fn from(view: view_models::KnownAppView) -> Self {
        Self {
            key: view.key,
            name: view.name,
        }
    }
}

/// The settings that apply to every project.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SettingsView {
    /// The chosen browser; `None` for System default.
    pub browser: Option<KnownAppView>,
    /// The chosen editor; `None` for First detected.
    pub editor: Option<KnownAppView>,
    /// The editor First detected opens in right now.
    pub first_detected_editor: Option<KnownAppView>,
    /// The port the proxy listens on when the host starts.
    pub session_url_port: u16,
    /// The port the proxy listens on now.
    pub proxy_port: u16,
    /// Clean URLs are set up and on.
    pub clean_urls: bool,
    /// The UDP port the clean URLs resolver answers on.
    pub resolver_port: u16,
}

impl From<view_models::SettingsView> for SettingsView {
    fn from(view: view_models::SettingsView) -> Self {
        Self {
            browser: view.browser.map(Into::into),
            editor: view.editor.map(Into::into),
            first_detected_editor: view.first_detected_editor.map(Into::into),
            session_url_port: view.session_url_port,
            proxy_port: view.proxy_port,
            clean_urls: view.clean_urls,
            resolver_port: view.resolver_port,
        }
    }
}

/// A known browser, in list order.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BrowserView {
    pub key: String,
    pub name: String,
    /// macOS has an app installed with its bundle identifier, as of this listing.
    pub detected: bool,
    /// It is the browser setting.
    pub chosen: bool,
    /// It doesn't open session URLs until the clean URLs setup is done: Safari.
    pub needs_clean_urls: bool,
}

impl From<view_models::BrowserView> for BrowserView {
    fn from(view: view_models::BrowserView) -> Self {
        Self {
            key: view.key,
            name: view.name,
            detected: view.detected,
            chosen: view.chosen,
            needs_clean_urls: view.needs_clean_urls,
        }
    }
}

/// A known editor, in list order.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditorView {
    pub key: String,
    pub name: String,
    /// macOS has an app installed with its bundle identifier, as of this listing.
    pub detected: bool,
    /// It is the editor setting.
    pub chosen: bool,
}

impl From<view_models::EditorView> for EditorView {
    fn from(view: view_models::EditorView) -> Self {
        Self {
            key: view.key,
            name: view.name,
            detected: view.detected,
            chosen: view.chosen,
        }
    }
}

/// What opening in the browser opened.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BrowserOpenedView {
    /// A worktree session's session URL, or a main checkout URL.
    pub url: String,
}

impl From<view_models::BrowserOpenedView> for BrowserOpenedView {
    fn from(view: view_models::BrowserOpenedView) -> Self {
        Self { url: view.url }
    }
}

/// What opening a checkout, or a path inside one, in the editor did.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditorOpenedView {
    /// The editor it opened in.
    pub editor: KnownAppView,
    /// The checkout: a worktree session's worktree, or the main checkout.
    pub checkout: String,
    /// What opened: the checkout, or the file or folder inside it.
    pub opened: String,
}

impl From<view_models::EditorOpenedView> for EditorOpenedView {
    fn from(view: view_models::EditorOpenedView) -> Self {
        Self {
            editor: view.editor.into(),
            checkout: view.checkout.display().to_string(),
            opened: view.opened.display().to_string(),
        }
    }
}

/// Clean URLs, as the setting says and the system is.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CleanUrlsView {
    pub on: bool,
    pub port_443: Port443View,
    /// Dailies may take port 443, so the app registers its `LaunchAgent`.
    pub take_port_443: bool,
    /// macOS resolves names under `localhost` to loopback.
    pub resolves: bool,
    /// Dailies' resolver runs, on this UDP port of `127.0.0.1`.
    pub resolver_port: Option<u16>,
    /// The admin command that writes `/etc/resolver/localhost`, when one is needed.
    pub install_command: Option<String>,
    /// The admin command that removes `/etc/resolver/localhost`, while it is there.
    pub remove_command: Option<String>,
    /// While clean URLs are on: what isn't as they need, and what to do.
    pub problem: Option<String>,
    /// Every session URL's form now.
    pub url_pattern: String,
    /// A session URL as it reads with clean URLs.
    pub example_url: String,
}

impl From<view_models::CleanUrlsView> for CleanUrlsView {
    fn from(view: view_models::CleanUrlsView) -> Self {
        Self {
            on: view.on,
            port_443: view.port_443.into(),
            take_port_443: view.take_port_443,
            resolves: view.resolves,
            resolver_port: view.resolver_port,
            install_command: view.install_command,
            remove_command: view.remove_command,
            problem: view.problem,
            url_pattern: view.url_pattern,
            example_url: view.example_url,
        }
    }
}

/// What answers on `127.0.0.1:443`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Port443View {
    Unchecked,
    Dailies,
    Nothing,
    Other,
}

impl From<view_models::Port443View> for Port443View {
    fn from(view: view_models::Port443View) -> Self {
        use view_models::Port443View as Core;
        match view {
            Core::Unchecked => Self::Unchecked,
            Core::Dailies => Self::Dailies,
            Core::Nothing => Self::Nothing,
            Core::Other => Self::Other,
        }
    }
}

/// Dailies' certificate authority and whether the system trusts it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CertificateAuthorityView {
    pub certificate: String,
    /// `None` where Dailies can't tell.
    pub trusted: Option<bool>,
}

impl From<view_models::CertificateAuthorityView> for CertificateAuthorityView {
    fn from(view: view_models::CertificateAuthorityView) -> Self {
        Self {
            certificate: view.certificate.display().to_string(),
            trusted: view.trusted,
        }
    }
}

/// What a trust step did.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum TrustOutcome {
    Trusted,
    AlreadyTrusted,
    Removed,
    NotTrusted,
    /// Dailies can't do it on this system; these are the steps to do by hand.
    Manual {
        steps: Vec<String>,
    },
}

impl From<view_models::TrustView> for TrustOutcome {
    fn from(view: view_models::TrustView) -> Self {
        use view_models::TrustOutcome as Core;
        match view.outcome {
            Core::Trusted => Self::Trusted,
            Core::AlreadyTrusted => Self::AlreadyTrusted,
            Core::Removed => Self::Removed,
            Core::NotTrusted => Self::NotTrusted,
            Core::Manual { steps } => Self::Manual { steps },
        }
    }
}
