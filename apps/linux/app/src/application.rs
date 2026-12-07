//! The application: a single instance, so starting Dailies again presents the window of
//! the first; that first instance becomes the host as it starts up. Closing the window,
//! Ctrl+Q or the main menu's Quit asks before quitting stops the host (ADR-0016). SIGTERM
//! and SIGINT quit without asking, so the host still stops its sessions and frees the host
//! lock. The model decides whether a quit asks and stops the host; the app shows the
//! confirmation, hides the window while the host stops, and quits once it has.

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{
    HostStart, QuitConfirmation, QuitState, QuitWhileStarting, preferences_file,
};
use gtk::{gio, glib};
use nix::sys::signal::Signal;
use tracing::info;

use crate::ui::shortcuts::{self, Binding};
use crate::ui::window::DailiesWindow;

/// The application ID, which also names its D-Bus name, its resources and its desktop
/// entry.
pub const APP_ID: &str = "dev.dailies.Dailies";

/// Where its resources are, and libadwaita finds `style.css` and `style-dark.css`.
const RESOURCE_BASE_PATH: &str = "/dev/dailies/Dailies";

mod imp {
    use std::cell::RefCell;

    use adw::subclass::prelude::*;
    use dailies_linux_model::{HostModel, HostStart};
    use gtk::glib;

    #[derive(Debug, Default)]
    pub struct DailiesApplication {
        /// Until the primary instance starts up and becomes the host.
        pub(super) start: RefCell<Option<HostStart>>,
        pub(super) model: HostModel,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DailiesApplication {
        const NAME: &'static str = "DailiesApplication";
        type Type = super::DailiesApplication;
        type ParentType = adw::Application;
    }

    impl ObjectImpl for DailiesApplication {}

    impl ApplicationImpl for DailiesApplication {
        /// Only in the primary instance: a second one hands over to it before this.
        fn startup(&self) {
            self.parent_startup();
            let app = self.obj();
            app.add_actions();
            app.quit_on_signals();
            app.follow_the_quit();
            app.start_host();
        }

        fn activate(&self) {
            self.parent_activate();
            self.obj().present_window();
        }
    }

    impl GtkApplicationImpl for DailiesApplication {}
    impl AdwApplicationImpl for DailiesApplication {}
}

glib::wrapper! {
    pub struct DailiesApplication(ObjectSubclass<imp::DailiesApplication>)
        @extends adw::Application, gtk::Application, gio::Application,
        @implements gio::ActionGroup, gio::ActionMap;
}

impl DailiesApplication {
    /// The application, which becomes the host with `start` once its primary instance
    /// starts up.
    pub fn new(start: HostStart) -> Self {
        let app: Self = glib::Object::builder()
            .property("application-id", APP_ID)
            .property("resource-base-path", RESOURCE_BASE_PATH)
            .build();
        app.imp().start.replace(Some(start));
        app
    }

    /// Quit and About Dailies, from the main menu, and the shortcuts every window has:
    /// Ctrl+Q, Ctrl+W, and Ctrl+? for Keyboard Shortcuts.
    fn add_actions(&self) {
        let quit = gio::ActionEntry::builder("quit")
            .activate(|app: &Self, _, _| app.after_the_menu_closes(Self::request_quit))
            .build();
        let about = gio::ActionEntry::builder("about")
            .activate(|app: &Self, _, _| app.after_the_menu_closes(Self::show_about))
            .build();
        self.add_action_entries([quit, about]);
        for shortcut in shortcuts::bound_by(Binding::Application) {
            let target = shortcut.target.map(ToVariant::to_variant);
            let action = gio::Action::print_detailed_name(shortcut.action, target.as_ref());
            self.set_accels_for_action(&action, &[shortcut.accelerator]);
        }
    }

    /// Runs `then` once the main menu, which may have activated the action, has closed,
    /// with the window's focus out of it. A dialog gives the focus back, once closed, to
    /// where it was when it opened; left on the closed menu's item, the window would take
    /// no keys.
    fn after_the_menu_closes(&self, then: fn(&Self)) {
        glib::idle_add_local_once(glib::clone!(
            #[weak(rename_to = app)]
            self,
            move || {
                if let Some(window) = app.active_window()
                    && GtkWindowExt::focus(&window).is_some_and(|focus| !focus.is_mapped())
                {
                    GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
                }
                then(&app);
            }
        ));
    }

    /// About Dailies: its name, icon, version, licence and repository.
    fn show_about(&self) {
        let about = adw::AboutDialog::builder()
            .application_name("Dailies")
            .application_icon(APP_ID)
            .version(env!("CARGO_PKG_VERSION"))
            .license_type(gtk::License::MitX11)
            .website(env!("CARGO_PKG_REPOSITORY"))
            .build();
        about.present(self.active_window().as_ref());
    }

    /// As `kill` and Ctrl+C in the terminal that started it expect: quits without asking.
    fn quit_on_signals(&self) {
        for signal in [Signal::SIGTERM, Signal::SIGINT] {
            glib_unix::unix_signal_add_local(
                signal as i32,
                glib::clone!(
                    #[weak(rename_to = app)]
                    self,
                    #[upgrade_or]
                    glib::ControlFlow::Break,
                    move || {
                        info!(%signal, "quitting Dailies on a signal");
                        app.quit_without_asking();
                        glib::ControlFlow::Continue
                    }
                ),
            );
        }
    }

    /// Reads the app's own preferences, then becomes the host, in the background; the window
    /// shows it starting meanwhile.
    fn start_host(&self) {
        let Some(start) = self.imp().start.take() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = app)]
            self,
            async move {
                app.imp()
                    .model
                    .remember_preferences_in(&preferences_file())
                    .await;
                app.imp().model.start(start).await;
                match app.imp().model.take_quit_while_starting() {
                    None => {}
                    Some(QuitWhileStarting::Ask) => app.request_quit(),
                    Some(QuitWhileStarting::WithoutAsking) => app.quit_without_asking(),
                }
            }
        ));
    }

    /// Hides the window as soon as the host starts to stop, and quits once it has.
    fn follow_the_quit(&self) {
        self.imp().model.connect_quit_state_notify(glib::clone!(
            #[weak(rename_to = app)]
            self,
            move |model| match model.quit_state() {
                QuitState::NotAsked | QuitState::Asking => {}
                QuitState::Stopping => {
                    info!("stopping the Dailies host");
                    for window in app.windows() {
                        window.set_visible(false);
                    }
                }
                QuitState::Stopped => {
                    for window in app.windows() {
                        window.destroy();
                    }
                    app.quit();
                }
            }
        ));
    }

    /// Presents the window, made the first time: on starting, and on starting again.
    fn present_window(&self) {
        if matches!(
            self.imp().model.quit_state(),
            QuitState::Stopping | QuitState::Stopped
        ) {
            return;
        }
        if let Some(window) = self.active_window() {
            window.present();
            return;
        }
        let window = DailiesWindow::new(self, &self.imp().model);
        window.connect_close_request(glib::clone!(
            #[weak(rename_to = app)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_| {
                app.request_quit();
                glib::Propagation::Stop
            }
        ));
        window.connect_map(|_| info!("the Dailies window is shown"));
        window.present();
    }

    /// Asks before quitting stops anything, listing what the core says will stop; quits
    /// without asking when nothing runs. While the confirmation is up, presents it again.
    fn request_quit(&self) {
        if self.imp().model.quit_state() == QuitState::Asking
            && let Some(window) = self.active_window()
        {
            window.present();
        }
        let window = self.active_window();
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = app)]
            self,
            async move {
                app.imp()
                    .model
                    .quit(|confirmation| ask(window, confirmation))
                    .await;
            }
        ));
    }

    /// Stops every environment and agent and the host, then quits.
    fn quit_without_asking(&self) {
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = app)]
            self,
            async move {
                app.imp().model.quit_without_asking().await;
            }
        ));
    }
}

/// Shows `confirmation` over `window`; whether the user chose to quit. Without a window
/// there is no one to ask.
async fn ask(window: Option<gtk::Window>, confirmation: QuitConfirmation) -> bool {
    let Some(window) = window else { return true };
    info!("asking before quitting Dailies");
    let mut body = confirmation.body;
    if !confirmation.sessions.is_empty() {
        body.push_str("\n\n");
        body.push_str(&confirmation.sessions.join("\n"));
    }
    let dialog = adw::AlertDialog::new(Some(&confirmation.heading), Some(&body));
    dialog.add_responses(&[("cancel", "Cancel"), ("quit", "Quit")]);
    dialog.set_response_appearance("quit", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.choose_future(Some(&window)).await == "quit"
}
