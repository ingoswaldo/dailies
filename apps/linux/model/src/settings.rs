//! [`Settings`]: the Settings dialog, as macOS's Settings › Browser, General, Domains &
//! HTTPS and Agents (EN-6, EN-7, RV-3, AG-1, AG-3). It reads the browser and editor settings
//! and the known apps the core detected each time it opens, never by polling, and saves a
//! choice as soon as it is made, and the session URL port once it is entered; the core is
//! the only validator. Clean URLs are macOS only for now: it says so, and that session URLs
//! keep the proxy's port. Trust trusts the certificate authority as `dailies trust` does,
//! and shows where the core trusted it and the command that would trust it system-wide. Its
//! [`Agents`] lists the agent definitions and adds, edits and removes custom ones.

use std::rc::Rc;

use dailies_core::view_models::{
    BrowserView, EditorView, SettingsView, TrustOutcome, TrustStoreView, TrustView,
};
use glib::subclass::prelude::*;
use tracing::info;

use crate::agents::Agents;
use crate::core::{CoreApi, CoreError};
use crate::home::tilde;

/// What Settings shows of the browser and editor settings, once the core was read.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesKnownApps", nullable)]
pub struct KnownApps {
    /// The browser setting: System default, then the known browsers.
    pub browser: KnownAppPicker,
    /// The editor setting: First detected, then the known editors.
    pub editor: KnownAppPicker,
}

/// What Settings shows of session URLs and clean URLs, once the settings were read.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesDomains", nullable)]
pub struct Domains {
    /// Every session URL's form now: `https://<session>.<project>.localhost:7443`.
    pub session_urls: String,
    /// The session URL port, which the proxy listens on from the next time the host
    /// starts.
    pub session_url_port: u16,
    /// When the session URL port changed since the host started: from when it applies.
    pub session_urls_note: Option<String>,
    /// That clean URLs can't be turned on here.
    pub clean_urls: String,
    /// Why, and what session URLs do instead.
    pub clean_urls_reason: String,
}

impl Domains {
    fn of(settings: &SettingsView) -> Self {
        let port = settings.proxy_port;
        Self {
            session_urls: format!("https://<session>.<project>.localhost:{port}"),
            session_url_port: settings.session_url_port,
            session_urls_note: (settings.session_url_port != port).then(|| {
                format!(
                    "Port {} from when Dailies next starts.",
                    settings.session_url_port
                )
            }),
            clean_urls: "Not available on Linux".to_owned(),
            clean_urls_reason: format!(
                "Clean URLs drop the port from session URLs. They are macOS only for now, so \
                 session URLs keep the proxy's port, {port}."
            ),
        }
    }
}

/// What trusting the certificate authority did, as the core reported it.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesTrusted", nullable)]
pub struct Trusted {
    /// What it did, and where.
    pub message: String,
    /// The certificate authority's certificate, the one browsers trust.
    pub certificate: String,
    /// On Linux: the NSS databases it is trusted in, the shared one Chrome and Chromium
    /// use and each Firefox profile's.
    pub databases: Vec<String>,
    /// The command that trusts it for the whole system too, for tools that read only the
    /// system's store; it takes `sudo`, so the user runs it.
    pub system_command: Option<String>,
}

impl Trusted {
    fn of(view: &TrustView) -> Self {
        let home = glib::home_dir();
        let (store, databases) = match &view.store {
            TrustStoreView::LoginKeychain => ("your login keychain", Vec::new()),
            TrustStoreView::NssDatabases { databases } => (
                "your NSS databases",
                databases
                    .iter()
                    .map(|database| tilde(database, &home))
                    .collect(),
            ),
        };
        let message = match view.outcome {
            TrustOutcome::Trusted => format!(
                "Trusted the Dailies certificate authority in {store}, so browsers accept \
                 session URLs."
            ),
            TrustOutcome::AlreadyTrusted => {
                format!("The Dailies certificate authority is already trusted in {store}.")
            }
            // Only removing it answers these; Settings doesn't.
            TrustOutcome::Removed => {
                format!("Removed the Dailies certificate authority from {store}.")
            }
            TrustOutcome::NotTrusted => format!(
                "The Dailies certificate authority isn't trusted or in {store}, so there was \
                 nothing to remove."
            ),
        };
        Self {
            message,
            certificate: tilde(&view.certificate, &home),
            databases,
            system_command: view.system_command.clone(),
        }
    }
}

/// A picker of one known app, or the setting's default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownAppPicker {
    /// `Open sessions in`.
    pub label: String,
    /// The options in order, the default first: each detected app in the core's order,
    /// and the chosen one even when it is no longer detected.
    pub options: Vec<KnownAppOption>,
    /// The option the setting names.
    pub selected: usize,
    /// Why the core refused the choice last made, until one goes through.
    pub problem: Option<String>,
}

/// Which setting a picker sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    /// Where session URLs open.
    Browser,
    /// Where checkouts and files open.
    Editor,
}

impl Setting {
    fn picker(self, apps: &mut KnownApps) -> &mut KnownAppPicker {
        match self {
            Self::Browser => &mut apps.browser,
            Self::Editor => &mut apps.editor,
        }
    }
}

/// One option of a [`KnownAppPicker`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownAppOption {
    /// The known app's key; `None` for the setting's default.
    pub key: Option<String>,
    /// What it reads: `Firefox`, or `Microsoft Edge — not found`.
    pub title: String,
}

impl KnownAppPicker {
    /// `default`, then each of `apps` that is detected or chosen.
    fn of(label: &str, default: String, apps: impl Iterator<Item = KnownApp>) -> Self {
        let mut options = vec![KnownAppOption {
            key: None,
            title: default,
        }];
        let mut selected = 0;
        for app in apps.filter(|app| app.is_detected || app.is_chosen) {
            if app.is_chosen {
                selected = options.len();
            }
            let title = if app.is_detected {
                app.title
            } else {
                format!("{} \u{2014} not found", app.title)
            };
            options.push(KnownAppOption {
                key: Some(app.key),
                title,
            });
        }
        Self {
            label: label.to_owned(),
            options,
            selected,
            problem: None,
        }
    }

    fn browsers(browsers: &[BrowserView]) -> Self {
        Self::of(
            "Open sessions in",
            "System default".to_owned(),
            browsers.iter().map(|browser| {
                let mut title = browser.name.clone();
                if browser.needs_clean_urls {
                    title.push_str(" \u{2014} needs clean URLs");
                }
                KnownApp {
                    key: browser.key.clone(),
                    title,
                    is_detected: browser.detected,
                    is_chosen: browser.chosen,
                }
            }),
        )
    }

    fn editors(settings: &SettingsView, editors: &[EditorView]) -> Self {
        let first_detected = settings.first_detected_editor.as_ref().map_or_else(
            || "First detected \u{2014} none found".to_owned(),
            |editor| format!("First detected ({})", editor.name),
        );
        Self::of(
            "Open files in",
            first_detected,
            editors.iter().map(|editor| KnownApp {
                key: editor.key.clone(),
                title: editor.name.clone(),
                is_detected: editor.detected,
                is_chosen: editor.chosen,
            }),
        )
    }
}

/// A known browser or editor, as a picker may offer it.
struct KnownApp {
    key: String,
    title: String,
    is_detected: bool,
    is_chosen: bool,
}

impl KnownApps {
    fn of(settings: &SettingsView, browsers: &[BrowserView], editors: &[EditorView]) -> Self {
        Self {
            browser: KnownAppPicker::browsers(browsers),
            editor: KnownAppPicker::editors(settings, editors),
        }
    }
}

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};
    use std::rc::Rc;

    use glib::prelude::*;
    use glib::subclass::prelude::*;

    use super::{Domains, KnownApps, Trusted};
    use crate::agents::Agents;
    use crate::core::CoreApi;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::Settings)]
    pub struct Settings {
        /// The browser and editor settings; `None` until they were read.
        #[property(get, nullable)]
        pub(super) known_apps: RefCell<Option<KnownApps>>,
        /// Session URLs and clean URLs; `None` until the settings were read.
        #[property(get, nullable)]
        pub(super) domains: RefCell<Option<Domains>>,
        /// Why the settings couldn't be read.
        #[property(get, nullable)]
        pub(super) problem: RefCell<Option<String>>,
        /// The core is trusting the certificate authority.
        #[property(get)]
        pub(super) is_trusting: Cell<bool>,
        /// What trusting it did, once it went through.
        #[property(get, nullable)]
        pub(super) trusted: RefCell<Option<Trusted>>,
        /// Why trusting it failed, until it goes through.
        #[property(get, nullable)]
        pub(super) trust_problem: RefCell<Option<String>>,
        /// A choice is being saved: the pickers wait for it.
        #[property(get)]
        pub(super) is_saving: Cell<bool>,
        /// Why the session URL port typed last wasn't saved, until one is.
        #[property(get, nullable)]
        pub(super) port_problem: RefCell<Option<String>>,
        /// Settings › Agents: the agent definitions, and the form open on one.
        #[property(get)]
        pub(super) agents: OnceCell<Agents>,
        pub(super) core: RefCell<Option<Rc<dyn CoreApi>>>,
    }

    impl std::fmt::Debug for Settings {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Settings")
                .field("known_apps", &self.known_apps.borrow())
                .field("problem", &self.problem.borrow())
                .finish_non_exhaustive()
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Settings {
        const NAME: &'static str = "DailiesSettings";
        type Type = super::Settings;
    }

    #[glib::derived_properties]
    impl ObjectImpl for Settings {}
}

glib::wrapper! {
    /// The Settings dialog, while it is open.
    pub struct Settings(ObjectSubclass<imp::Settings>);
}

impl Settings {
    /// The dialog showing the settings of `core`.
    pub(crate) fn new(core: Rc<dyn CoreApi>) -> Self {
        let settings: Self = glib::Object::new();
        let imp = settings.imp();
        imp.agents
            .set(Agents::new(Rc::clone(&core)))
            .expect("set once");
        imp.core.replace(Some(core));
        settings
    }

    /// Reads the settings and lists the known apps again, which reruns detection, as
    /// opening the dialog does.
    pub(crate) async fn load(&self) {
        let core = self.imp().core.borrow().clone();
        let Some(core) = core else { return };
        match read(core.as_ref()).await {
            Ok((mut apps, domains)) => {
                self.set_problem(None);
                if *self.imp().domains.borrow() != Some(domains.clone()) {
                    self.imp().domains.replace(Some(domains));
                    self.notify_domains();
                }
                // What the core refused stays until a choice goes through.
                if let Some(shown) = self.known_apps() {
                    apps.browser.problem = shown.browser.problem;
                    apps.editor.problem = shown.editor.problem;
                }
                if *self.imp().known_apps.borrow() != Some(apps.clone()) {
                    self.imp().known_apps.replace(Some(apps));
                    self.notify_known_apps();
                }
            }
            Err(error) => self.set_problem(Some(error.to_string())),
        }
    }

    /// Sets `setting` to the option at `index` of its picker, as choosing it does, then
    /// reads the settings again. A refusal shows under the picker, which keeps the setting
    /// as it was.
    pub async fn choose(&self, setting: Setting, index: usize) {
        let imp = self.imp();
        let core = imp.core.borrow().clone();
        let (Some(core), Some(mut apps)) = (core, self.known_apps()) else {
            return;
        };
        let picker = setting.picker(&mut apps);
        let key = match picker.options.get(index) {
            Some(option) if index != picker.selected && !self.is_saving() => option.key.clone(),
            // A picker that shows anything else goes back to what the setting is.
            _ => {
                self.notify_known_apps();
                return;
            }
        };
        self.set_saving(true);
        info!(?setting, key, "changing a setting");
        let saved = match setting {
            Setting::Browser => core.set_browser(key.as_deref()).await,
            Setting::Editor => core.set_editor(key.as_deref()).await,
        };
        self.set_saving(false);
        let problem = saved.err().map(|error| {
            info!(%error, ?setting, "the core refused the setting");
            error.to_string()
        });
        let is_saved = problem.is_none();
        if let Some(mut shown) = self.known_apps() {
            setting.picker(&mut shown).problem = problem;
            imp.known_apps.replace(Some(shown));
        }
        // Even unchanged, so a picker showing the refused choice goes back.
        self.notify_known_apps();
        if is_saved {
            self.load().await;
        }
    }

    /// Sets the session URL port to the port `typed`, as its row does on Enter, then reads
    /// the settings again. Not a port number, it says so; the core refuses the rest, which
    /// shows under the row until a port goes through. The saved port sends nothing.
    pub async fn set_session_url_port(&self, typed: &str) {
        let core = self.imp().core.borrow().clone();
        let Some(core) = core else { return };
        if self.is_saving() {
            return;
        }
        let Ok(port) = typed.trim().parse::<u16>() else {
            self.set_port_problem(Some("Enter a port number.".to_owned()));
            return;
        };
        if self
            .domains()
            .is_some_and(|domains| domains.session_url_port == port)
        {
            self.set_port_problem(None);
            return;
        }
        self.set_saving(true);
        info!(port, "changing the session URL port");
        let saved = core.set_session_url_port(port).await;
        self.set_saving(false);
        match saved {
            Ok(_) => {
                self.set_port_problem(None);
                self.load().await;
            }
            Err(error) => {
                info!(%error, port, "the core refused the session URL port");
                self.set_port_problem(Some(error.to_string()));
            }
        }
    }

    fn set_port_problem(&self, problem: Option<String>) {
        if *self.imp().port_problem.borrow() != problem {
            self.imp().port_problem.replace(problem);
            self.notify_port_problem();
        }
    }

    /// Makes the user's browsers trust the certificate authority, as Trust and `dailies
    /// trust` do, then shows what the core did, or why it couldn't. Does nothing while it
    /// trusts.
    pub async fn trust_certificate_authority(&self) {
        let imp = self.imp();
        let core = imp.core.borrow().clone();
        let Some(core) = core else { return };
        if imp.is_trusting.replace(true) {
            return;
        }
        self.notify_is_trusting();
        info!("trusting the certificate authority");
        let trusted = core.trust().await;
        imp.is_trusting.set(false);
        self.notify_is_trusting();
        let (trusted, problem) = match trusted {
            Ok(view) => (Some(Trusted::of(&view)), None),
            Err(error) => {
                info!(%error, "could not trust the certificate authority");
                (None, Some(error.to_string()))
            }
        };
        if *imp.trusted.borrow() != trusted {
            imp.trusted.replace(trusted);
            self.notify_trusted();
        }
        if *imp.trust_problem.borrow() != problem {
            imp.trust_problem.replace(problem);
            self.notify_trust_problem();
        }
    }

    fn set_saving(&self, is_saving: bool) {
        if self.imp().is_saving.replace(is_saving) != is_saving {
            self.notify_is_saving();
        }
    }

    fn set_problem(&self, problem: Option<String>) {
        if *self.imp().problem.borrow() != problem {
            self.imp().problem.replace(problem);
            self.notify_problem();
        }
    }
}

/// The settings and the known apps, as the core says now.
async fn read(core: &dyn CoreApi) -> Result<(KnownApps, Domains), CoreError> {
    // Each call starts on the core's runtime as it is made, so the three run together.
    let (settings, browsers, editors) = (core.settings(), core.browsers(), core.editors());
    let (settings, browsers, editors) = (settings.await?, browsers.await?, editors.await?);
    Ok((
        KnownApps::of(&settings, &browsers, &editors),
        Domains::of(&settings),
    ))
}
