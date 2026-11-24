//! What differs between the systems the user works on (architecture §4.10), and the only
//! place that knows which one the host runs on. Four operations go through it:
//!
//! - **trusting** the certificate authority, and removing it (EN-6);
//! - **detecting** which known browsers and editors are installed (EN-7, RV-3);
//! - **opening** a URL in the browser setting (EN-7);
//! - **opening** a checkout or a file in the editor setting (RV-3).
//!
//! Known apps keep one identity: browsers and editors are named by their keys on every
//! system, so settings mean the same everywhere, and each platform maps a key to its own way
//! of finding and launching the app. The platform layer is plain functions over the host's
//! variables and the programs it starts; it keeps nothing.

mod launch;
mod linux;
mod macos;

use std::collections::HashSet;
use std::ffi::OsStr;
use std::hash::Hash;
use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

use dailies_domain::settings::{Browser, BrowserSetting, Editor, EditorSetting};

pub(crate) use self::launch::LaunchError;
use self::launch::launch;
use crate::host::env::HostEnv;
use crate::proxy::ca::Authority;

/// The system the host runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Platform {
    MacOs,
    Linux,
}

impl Platform {
    /// The system the host was built for, which the host picks once as it starts.
    pub(crate) const fn this_build() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }

    /// The known browsers this platform has, in the order lists show them.
    pub(crate) fn browsers(self) -> &'static [Browser] {
        match self {
            Self::MacOs => macos::BROWSERS,
            Self::Linux => linux::BROWSERS,
        }
    }

    /// The known editors this platform has, in the order lists show them and First
    /// detected tries them.
    pub(crate) fn editors(self) -> &'static [Editor] {
        match self {
            Self::MacOs => macos::EDITORS,
            Self::Linux => linux::EDITORS,
        }
    }

    /// Makes the user's browsers trust `authority` as a root, unless they already do.
    pub(crate) async fn trust(
        self,
        host_env: &HostEnv,
        authority: &Authority,
    ) -> Result<TrustReport, TrustError> {
        match self {
            Self::MacOs => macos::trust(authority)
                .await
                .map(TrustReport::in_login_keychain),
            Self::Linux => linux::trust(host_env, authority).await,
        }
    }

    /// Undoes [`trust`](Self::trust).
    pub(crate) async fn untrust(
        self,
        host_env: &HostEnv,
        authority: &Authority,
    ) -> Result<TrustReport, TrustError> {
        match self {
            Self::MacOs => macos::untrust(authority)
                .await
                .map(TrustReport::in_login_keychain),
            Self::Linux => linux::untrust(host_env, authority).await,
        }
    }

    /// Whether the system trusts `authority` as a root; `None` where Dailies can't tell.
    pub(crate) async fn is_trusted_root(
        self,
        authority: &Authority,
    ) -> Result<Option<bool>, TrustError> {
        match self {
            Self::MacOs => macos::is_trusted_root(authority).await.map(Some),
            Self::Linux => Ok(None),
        }
    }

    /// The known browsers the system has an app installed for. Asked every time, never
    /// cached, so an app installed or removed since shows up.
    pub(crate) async fn detected_browsers(self, host_env: &HostEnv) -> HashSet<Browser> {
        self.detected(host_env, self.browsers()).await
    }

    /// The known editors the system has an app installed for, asked every time.
    pub(crate) async fn detected_editors(self, host_env: &HostEnv) -> HashSet<Editor> {
        self.detected(host_env, self.editors()).await
    }

    /// The editor First detected opens in right now, if any is detected.
    pub(crate) async fn first_detected_editor(self, host_env: &HostEnv) -> Option<Editor> {
        let detected = self.detected_editors(host_env).await;
        self.editors()
            .iter()
            .copied()
            .find(|editor| detected.contains(editor))
    }

    /// Opens `url` in the browser `setting` names, returning once the browser command has
    /// handed it over. System default: the command in the host's `$BROWSER` when it has one,
    /// otherwise the system's default browser. A chosen browser is opened as itself,
    /// ignoring `$BROWSER`, and one that isn't installed is an error, never a fall back to
    /// another.
    pub(crate) async fn open_url(
        self,
        host_env: &HostEnv,
        setting: BrowserSetting,
        url: &str,
    ) -> Result<(), BrowserError> {
        if let Some(browser) = setting.chosen() {
            if !self.may_be_installed(host_env, browser.into()).await {
                return Err(BrowserError::NotInstalled(browser));
            }
            return Ok(self
                .open_in(host_env, browser.into(), &[url.as_ref()])
                .await?);
        }
        let command = if host_env
            .var("BROWSER")
            .is_some_and(|browser| !browser.is_empty())
        {
            // Unquoted, so `BROWSER="open -a Firefox"` splits into its words.
            let mut command = host_env.command("sh");
            command.args(["-c", "exec $BROWSER \"$1\"", "sh", url]);
            command
        } else {
            match self {
                Self::MacOs => macos::default_browser(host_env, url),
                Self::Linux => linux::default_browser(host_env, url),
            }
        };
        Ok(launch(command).await?)
    }

    /// Opens `arguments` (a checkout, then maybe a file in it) in the editor `setting`
    /// names: the chosen one if it may be installed, or else the first detected one. Never
    /// falls back from a chosen editor to another. Returns the editor it opened in.
    pub(crate) async fn open_in_editor(
        self,
        host_env: &HostEnv,
        setting: EditorSetting,
        arguments: &[&OsStr],
    ) -> Result<Editor, EditorError> {
        let editor = match setting {
            EditorSetting::Chosen(editor) => {
                if !self.may_be_installed(host_env, editor.into()).await {
                    return Err(EditorError::NotInstalled(editor));
                }
                editor
            }
            EditorSetting::FirstDetected => self
                .first_detected_editor(host_env)
                .await
                .ok_or(EditorError::NoneDetected)?,
        };
        self.open_in(host_env, editor.into(), arguments)
            .await
            .map_err(|source| EditorError::Launch { editor, source })?;
        Ok(editor)
    }

    /// Which of `apps` the system has an app installed for. When it can't be asked, none.
    async fn detected<A>(self, host_env: &HostEnv, apps: &[A]) -> HashSet<A>
    where
        A: Copy + Eq + Hash + Into<KnownApp>,
    {
        let known: Vec<KnownApp> = apps.iter().map(|app| (*app).into()).collect();
        let found = match self {
            Self::MacOs => macos::detected(host_env, &known).await,
            Self::Linux => linux::detected(host_env, &known).await,
        };
        apps.iter()
            .copied()
            .filter(|app| found.contains(&(*app).into()))
            .collect()
    }

    /// Whether `app` may be opened: it is detected, or asking failed, as detection can miss
    /// an app. Then opening it fails on its own if it isn't there.
    async fn may_be_installed(self, host_env: &HostEnv, app: KnownApp) -> bool {
        match self {
            Self::MacOs => macos::may_be_installed(host_env, app).await,
            Self::Linux => linux::may_be_installed(host_env, app).await,
        }
    }

    /// Opens `arguments` (URLs, files or folders) in `app`.
    async fn open_in(
        self,
        host_env: &HostEnv,
        app: KnownApp,
        arguments: &[&OsStr],
    ) -> Result<(), LaunchError> {
        match self {
            Self::MacOs => macos::open_in(host_env, app, arguments).await,
            Self::Linux => linux::open_in(host_env, app, arguments).await,
        }
    }
}

/// A known browser or editor, which each platform finds and launches its own way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum KnownApp {
    Browser(Browser),
    Editor(Editor),
}

impl From<Browser> for KnownApp {
    fn from(browser: Browser) -> Self {
        Self::Browser(browser)
    }
}

impl From<Editor> for KnownApp {
    fn from(editor: Editor) -> Self {
        Self::Editor(editor)
    }
}

/// What a trust step did, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TrustReport {
    pub(crate) outcome: Trust,
    pub(crate) store: TrustStore,
    /// The command that does the same for the whole system, which takes `sudo`, so Dailies
    /// leaves it to the user. `None` where the step already covers the system.
    pub(crate) system_command: Option<String>,
}

impl TrustReport {
    fn in_login_keychain(outcome: Trust) -> Self {
        Self {
            outcome,
            store: TrustStore::LoginKeychain,
            system_command: None,
        }
    }
}

/// What a trust step did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Trust {
    Trusted,
    /// It was trusted already, so nothing changed.
    AlreadyTrusted,
    /// It is no longer trusted, nor where trusting it put it.
    Removed,
    /// It wasn't trusted or where trusting it puts it, so there was nothing to remove.
    NotTrusted,
}

/// Where a trust step trusts the certificate authority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TrustStore {
    /// macOS: the user's login keychain.
    LoginKeychain,
    /// Linux: the user's NSS databases, each a folder.
    NssDatabases(Vec<PathBuf>),
}

/// Why a trust step failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum TrustError {
    #[error("could not run macOS's `security` tool")]
    RunSecurity(#[source] io::Error),
    #[error("`{program} {command}` failed ({status}): {said}")]
    Failed {
        program: &'static str,
        command: String,
        status: ExitStatus,
        /// What it wrote to stderr.
        said: String,
    },
    #[error("could not find the home directory")]
    NoHomeDirectory,
    #[error(
        "`certutil` isn't installed: it comes with the NSS tools, in the `{package}` package \
         on Ubuntu and Debian (`sudo apt install {package}`)",
        package = linux::CERTUTIL_PACKAGE
    )]
    NoCertutil,
    #[error("could not run `certutil`")]
    RunCertutil(#[source] io::Error),
    #[error("could not create the NSS database {}", path.display())]
    CreateDatabase {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Why the browser didn't open.
#[derive(Debug, thiserror::Error)]
pub(crate) enum BrowserError {
    #[error("{0} isn't installed")]
    NotInstalled(Browser),
    #[error("could not open the browser")]
    Launch(#[from] LaunchError),
}

/// Why the editor didn't open.
#[derive(Debug, thiserror::Error)]
pub(crate) enum EditorError {
    /// The chosen editor isn't installed.
    #[error("{0} isn't installed")]
    NotInstalled(Editor),
    /// First detected found no editor.
    #[error("no editor is detected")]
    NoneDetected,
    #[error("could not open {editor}")]
    Launch {
        editor: Editor,
        #[source]
        source: LaunchError,
    },
}
