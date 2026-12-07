//! The main window: the sidebar beside the screen of what it selects, or why the host isn't
//! running, and the model's open dialog over them, Create pull request among them. New
//! session (Ctrl+N), Settings (Ctrl+,), Remove project…, the selected session's Keep, Stop,
//! Start, Cut and End (Ctrl+Alt+K, S, R, X and E), Open in browser and Open in editor, and
//! its tabs (Alt+1 to Alt+3) are its actions, so their buttons, menus and shortcuts share
//! them; so are the rows' Open in browser and Home's Open terminal. Its shortcuts come from
//! the app's list of them, which Keyboard Shortcuts, its help overlay, shows. It reads the
//! core again whenever it becomes active. The application asks before closing it quits
//! (ADR-0016).

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{
    Dialog, HostModel, HostState, OutcomeConfirmation, ProjectAdded, RemoveProjectAlert, Selection,
    SessionCreated, SessionOutcome,
};
use gtk::{gio, glib};
use tracing::info;

use crate::ui::add_project::{AddProjectDialog, choose_folder};
use crate::ui::cut::CutDialog;
use crate::ui::keep::KeepDialog;
use crate::ui::new_session::NewSessionDialog;
use crate::ui::session::{CreatePullRequestDialog, OUTCOME_ACTIONS};
use crate::ui::settings::SettingsDialog;
use crate::ui::shortcuts::shortcuts_window;

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};

    use adw::subclass::prelude::*;
    use dailies_linux_model::{HostModel, Selection};
    use gtk::glib;
    use gtk::prelude::*;

    use super::OUTCOME_ACTIONS;
    use crate::ui::add_project::AddProjectDialog;
    use crate::ui::cut::CutDialog;
    use crate::ui::home::Home;
    use crate::ui::keep::KeepDialog;
    use crate::ui::new_session::NewSessionDialog;
    use crate::ui::session::{CreatePullRequestDialog, SessionScreen};
    use crate::ui::settings::SettingsDialog;
    use crate::ui::shortcuts::{self, Binding};
    use crate::ui::sidebar::Sidebar;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/window/window.ui")]
    pub struct DailiesWindow {
        #[template_child]
        pub(super) toasts: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub(super) split_view: TemplateChild<adw::NavigationSplitView>,
        #[template_child]
        pub(super) sidebar: TemplateChild<Sidebar>,
        #[template_child]
        pub(super) content_page: TemplateChild<adw::NavigationPage>,
        #[template_child]
        pub(super) screens: TemplateChild<gtk::Stack>,
        #[template_child]
        pub(super) problem_page: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub(super) home: TemplateChild<Home>,
        #[template_child]
        pub(super) session_screen: TemplateChild<SessionScreen>,
        pub(super) model: OnceCell<HostModel>,
        /// Add project, while the model has it open.
        pub(super) add_project: RefCell<Option<AddProjectDialog>>,
        /// New session, while the model has it open.
        pub(super) new_session: RefCell<Option<NewSessionDialog>>,
        /// Keep, while the model has it open.
        pub(super) keep: RefCell<Option<KeepDialog>>,
        /// Cut, while the model has it open.
        pub(super) cut: RefCell<Option<CutDialog>>,
        /// Create pull request, while the model has it open.
        pub(super) create_pull_request: RefCell<Option<CreatePullRequestDialog>>,
        /// Settings, while the model has it open.
        pub(super) settings: RefCell<Option<SettingsDialog>>,
        /// Add project's folder chooser is up.
        pub(super) is_choosing_folder: Cell<bool>,
        /// Connected to the model, which outlives the window's widgets.
        pub(super) handlers: RefCell<Vec<(glib::Object, glib::SignalHandlerId)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DailiesWindow {
        const NAME: &'static str = "DailiesWindow";
        type Type = super::DailiesWindow;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            Sidebar::ensure_type();
            Home::ensure_type();
            SessionScreen::ensure_type();
            klass.bind_template();
            // Home's rows and notices show their session.
            klass.install_action(
                "win.show-session",
                Some(glib::VariantTy::STRING),
                |window, _, session| {
                    let Some(session) = session.and_then(glib::Variant::get::<String>) else {
                        return;
                    };
                    if let Some(model) = window.imp().model.get() {
                        model.select(&Selection::Session(session));
                    }
                },
            );
            // Home's needs-input notice: the session, on its Agent tab.
            klass.install_action(
                "win.open-terminal",
                Some(glib::VariantTy::STRING),
                |window, _, session| {
                    if let Some(session) = session.and_then(glib::Variant::get::<String>) {
                        window.open_terminal(session);
                    }
                },
            );
            // A session's row in the sidebar or on Home: its session URL, without selecting
            // it.
            klass.install_action(
                "win.open-session-url",
                Some(glib::VariantTy::STRING),
                |window, _, session| {
                    if let Some(session) = session.and_then(glib::Variant::get::<String>) {
                        window.open_session_url(session);
                    }
                },
            );
            // A main checkout's row in the sidebar or on Home: its main checkout URL.
            klass.install_action(
                "win.open-main-checkout",
                Some(glib::VariantTy::STRING),
                |window, _, project| {
                    if let Some(project) = project.and_then(glib::Variant::get::<String>) {
                        window.open_main_checkout(project);
                    }
                },
            );
            // The sidebar's and Home's Add project: a folder chooser, then the dialog.
            klass.install_action("win.add-project", None, |window, _, _| {
                window.add_project();
            });
            // The sidebar's Settings, and Ctrl+, as GNOME apps open their settings.
            klass.install_action("win.settings", None, |window, _, _| {
                window.open_settings();
            });
            // The selected session's header: its session URL, and its checkout.
            klass.install_action("win.open-in-browser", None, |window, _, _| {
                window.open_in_browser();
            });
            klass.install_action("win.open-in-editor", None, |window, _, _| {
                window.open_in_editor();
            });
            // Home's New session, and Ctrl+N: on the first project.
            klass.install_action("win.new-session", None, |window, _, _| {
                window.new_session(None);
            });
            // A project card's New session: on its project.
            klass.install_action(
                "win.new-session-in",
                Some(glib::VariantTy::STRING),
                |window, _, project| {
                    let project = project.and_then(glib::Variant::get::<String>);
                    window.new_session(project);
                },
            );
            // A sidebar project row's context menu and a project card's button: Remove
            // project… on the project the target names.
            klass.install_action(
                "win.remove-project",
                Some(glib::VariantTy::STRING),
                |window, _, project| {
                    if let Some(project) = project.and_then(glib::Variant::get::<String>) {
                        window.remove_project(project);
                    }
                },
            );
            // The selected session's tabs, from Alt+1 to Alt+3.
            klass.install_action(
                "win.session-tab",
                Some(glib::VariantTy::STRING),
                |window, _, tab| {
                    let imp = window.imp();
                    let is_session_shown = imp
                        .model
                        .get()
                        .and_then(HostModel::selected_session)
                        .is_some();
                    if let Some(tab) = tab.and_then(glib::Variant::get::<String>)
                        && is_session_shown
                    {
                        imp.session_screen.show_tab(&tab);
                    }
                },
            );
            // The selected session's outcomes, from its screen's buttons or their shortcuts.
            for (outcome, action) in OUTCOME_ACTIONS {
                klass.install_action(action, None, move |window, _, _| {
                    window.choose(outcome);
                });
            }
            // Its shortcuts that a terminal with the focus takes first.
            for shortcut in shortcuts::bound_by(Binding::Window) {
                klass.add_shortcut(&shortcut.to_gtk());
            }
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for DailiesWindow {
        fn constructed(&self) {
            self.parent_constructed();
            // Alt+1 to Alt+3 switch the session's tabs from anywhere in the window, even
            // from inside a terminal, which would take the keys otherwise: caught on the
            // way down to it.
            self.obj()
                .add_controller(shortcuts::capture_controller(Binding::WindowCapture));
        }

        fn dispose(&self) {
            for (object, handler) in self.handlers.take() {
                object.disconnect(handler);
            }
        }
    }

    impl WidgetImpl for DailiesWindow {}
    impl WindowImpl for DailiesWindow {}
    impl ApplicationWindowImpl for DailiesWindow {}
    impl AdwApplicationWindowImpl for DailiesWindow {}
}

glib::wrapper! {
    pub struct DailiesWindow(ObjectSubclass<imp::DailiesWindow>)
        @extends adw::ApplicationWindow, gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl DailiesWindow {
    /// Reads the core again each time the window becomes active, as the macOS window does
    /// when it becomes key: a main checkout's branch changes outside Dailies.
    fn refresh_when_active(&self, model: &HostModel) {
        self.connect_is_active_notify(glib::clone!(
            #[weak]
            model,
            move |window| {
                if window.is_active() {
                    model.schedule_refresh();
                }
            }
        ));
    }

    /// The window of `application`, showing `model`.
    pub fn new(application: &impl IsA<gtk::Application>, model: &HostModel) -> Self {
        let window: Self = glib::Object::builder()
            .property("application", application)
            .build();
        let imp = window.imp();
        imp.model
            .set(model.clone())
            .expect("the window shows one model");
        imp.sidebar.set_model(model);
        imp.home.set_model(model);
        imp.session_screen.set_model(model);
        window.set_help_overlay(Some(&shortcuts_window()));

        let state = model.connect_state_notify(glib::clone!(
            #[weak]
            window,
            move |_| window.show_screen()
        ));
        let selected = model.connect_selected_session_notify(glib::clone!(
            #[weak]
            window,
            move |_| {
                window.show_screen();
                // Collapsed, the sidebar covers the screen it just selected.
                window.imp().split_view.set_show_content(true);
            }
        ));
        // A session's name and state change with the core's.
        let read = model.connect_snapshot_notify(glib::clone!(
            #[weak]
            window,
            move |_| window.show_screen()
        ));
        let dialog = model.connect_add_project_notify(glib::clone!(
            #[weak]
            window,
            move |_| window.show_add_project()
        ));
        let new_session = model.connect_new_session_notify(glib::clone!(
            #[weak]
            window,
            move |_| window.show_new_session()
        ));
        let keep = model.connect_keep_notify(glib::clone!(
            #[weak]
            window,
            move |_| window.show_keep()
        ));
        let cut = model.connect_cut_notify(glib::clone!(
            #[weak]
            window,
            move |_| window.show_cut()
        ));
        let create_pull_request = model.connect_create_pull_request_notify(glib::clone!(
            #[weak]
            window,
            move |_| window.show_create_pull_request()
        ));
        let settings = model.connect_settings_notify(glib::clone!(
            #[weak]
            window,
            move |_| window.show_settings()
        ));
        let header = model.connect_session_header_notify(glib::clone!(
            #[weak]
            window,
            move |_| {
                window.enable_outcomes();
                // Its title is the session's name.
                window.show_screen();
            }
        ));
        imp.handlers.borrow_mut().extend(
            [
                state,
                selected,
                read,
                dialog,
                new_session,
                keep,
                cut,
                create_pull_request,
                settings,
                header,
            ]
            .map(|handler| (model.clone().upcast(), handler)),
        );
        window.refresh_when_active(model);
        window.show_screen();
        window.show_add_project();
        window.show_new_session();
        window.show_keep();
        window.show_cut();
        window.show_create_pull_request();
        window.show_settings();
        window.enable_outcomes();
        // So the arrow keys move through the sidebar's rows from the start.
        GtkWindowExt::set_focus(&window, Some(&*imp.sidebar));
        window
    }

    /// Shows `text` briefly at the bottom of the window.
    pub fn toast(&self, text: &str) {
        self.imp().toasts.add_toast(adw::Toast::new(text));
    }

    /// Asks for a git repository, then opens Add project on it; choosing none opens
    /// nothing.
    fn add_project(&self) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        let imp = self.imp();
        if model.dialog() != Dialog::None || imp.is_choosing_folder.replace(true) {
            return;
        }
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = window)]
            self,
            async move {
                let folder = choose_folder(&window).await;
                window.imp().is_choosing_folder.set(false);
                let Some(folder) = folder else { return };
                info!(folder = %folder.display(), "previewing a folder to add as a project");
                model.open_add_project(&folder).await;
            }
        ));
    }

    /// Presents Add project while the model has it open, and closes it once the model
    /// closed it.
    fn show_add_project(&self) {
        let imp = self.imp();
        let Some(model) = imp.model.get() else { return };
        let Some(add_project) = model.add_project() else {
            // Taken first: closing it tells the model, which has closed it already.
            let shown = imp.add_project.take();
            if let Some(shown) = shown {
                shown.dismiss();
            }
            return;
        };
        if imp.add_project.borrow().is_some() {
            return;
        }
        let dialog = AddProjectDialog::new(model, &add_project);
        dialog.connect_added(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, added| window.say_added(added)
        ));
        imp.add_project.replace(Some(dialog.clone()));
        dialog.present(Some(self));
    }

    /// Says the project was added, and once that new worktree sessions won't read the
    /// `.dailies.toml` Dailies wrote until it is committed.
    fn say_added(&self, added: &ProjectAdded) {
        self.toast(&added.message);
        if let Some(note) = &added.note {
            let alert = adw::AlertDialog::new(Some("Commit .dailies.toml"), Some(note));
            alert.add_response("ok", "OK");
            alert.present(Some(self));
        }
    }

    /// Opens New session on `project`, or on the first project.
    fn new_session(&self, project: Option<String>) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        glib::spawn_future_local(async move {
            model.open_new_session(project.as_deref()).await;
        });
    }

    /// Presents New session while the model has it open, and closes it once the model
    /// closed it.
    fn show_new_session(&self) {
        let imp = self.imp();
        let Some(model) = imp.model.get() else { return };
        let Some(new_session) = model.new_session() else {
            // Taken first: closing it tells the model, which has closed it already.
            let shown = imp.new_session.take();
            if let Some(shown) = shown {
                shown.dismiss();
            }
            return;
        };
        if imp.new_session.borrow().is_some() {
            return;
        }
        let dialog = NewSessionDialog::new(model, &new_session);
        dialog.connect_created(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, created| window.say_created(created)
        ));
        imp.new_session.replace(Some(dialog.clone()));
        dialog.present(Some(self));
    }

    /// Says the session was created; the model shows it already.
    fn say_created(&self, created: &SessionCreated) {
        self.toast(&created.message);
    }

    /// Presents Keep while the model has it open, and closes it once the model closed it.
    fn show_keep(&self) {
        let imp = self.imp();
        let Some(model) = imp.model.get() else { return };
        let Some(keep) = model.keep() else {
            // Taken first: closing it tells the model, which has closed it already.
            let shown = imp.keep.take();
            if let Some(shown) = shown {
                shown.dismiss();
            }
            return;
        };
        if imp.keep.borrow().is_some() {
            return;
        }
        let dialog = KeepDialog::new(model, &keep);
        dialog.connect_kept(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, done| window.toast(done)
        ));
        imp.keep.replace(Some(dialog.clone()));
        dialog.present(Some(self));
    }

    /// Presents Cut while the model has it open, and closes it once the model closed it, as
    /// it does once the session is cut entirely.
    fn show_cut(&self) {
        let imp = self.imp();
        let Some(model) = imp.model.get() else { return };
        let Some(cut) = model.cut() else {
            // Taken first: closing it tells the model, which has closed it already.
            let shown = imp.cut.take();
            if let Some(shown) = shown {
                shown.dismiss();
            }
            return;
        };
        if imp.cut.borrow().is_some() {
            return;
        }
        let dialog = CutDialog::new(model, &cut);
        dialog.connect_cut(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, done| window.toast(done)
        ));
        imp.cut.replace(Some(dialog.clone()));
        dialog.present(Some(self));
    }

    /// Presents Create pull request while the model has it open, and closes it once the
    /// model closed it, as it does once the pull request is created.
    fn show_create_pull_request(&self) {
        let imp = self.imp();
        let Some(model) = imp.model.get() else { return };
        let Some(create_pull_request) = model.create_pull_request() else {
            // Taken first: closing it tells the model, which has closed it already.
            let shown = imp.create_pull_request.take();
            if let Some(shown) = shown {
                shown.dismiss();
            }
            return;
        };
        if imp.create_pull_request.borrow().is_some() {
            return;
        }
        let dialog = CreatePullRequestDialog::new(model, &create_pull_request);
        dialog.connect_created(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, done| window.toast(done)
        ));
        imp.create_pull_request.replace(Some(dialog.clone()));
        dialog.present(Some(self));
    }

    /// Opens Settings, which reads the settings and detects the known apps again.
    fn open_settings(&self) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        glib::spawn_future_local(async move { model.open_settings().await });
    }

    /// Presents Settings while the model has it open, and closes it once the model closed
    /// it.
    fn show_settings(&self) {
        let imp = self.imp();
        let Some(model) = imp.model.get() else { return };
        let Some(settings) = model.settings() else {
            // Taken first: closing it tells the model, which has closed it already.
            let shown = imp.settings.take();
            if let Some(shown) = shown {
                shown.dismiss();
            }
            return;
        };
        if imp.settings.borrow().is_some() {
            return;
        }
        let dialog = SettingsDialog::new(model, &settings);
        imp.settings.replace(Some(dialog.clone()));
        dialog.present(Some(self));
    }

    /// Opens the selected session's URL in the browser setting's browser: its session URL,
    /// or a single session's main checkout URL. Its screen shows why the core refused.
    fn open_in_browser(&self) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        glib::spawn_future_local(async move { model.open_in_browser().await });
    }

    /// Opens the session URL of the session `reference` names, as its row does, without
    /// selecting it. Why the core refused shows as a toast unless the session's screen
    /// shows it already.
    fn open_session_url(&self, reference: String) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = window)]
            self,
            async move {
                let refusal = model.open_session_in_browser(&reference).await;
                if let Some(refusal) = refusal
                    && model.selected_session().as_deref() != Some(reference.as_str())
                {
                    window.toast(&refusal);
                }
            }
        ));
    }

    /// Opens the main checkout URL of `project` through the core; a toast says why it
    /// refused.
    fn open_main_checkout(&self, project: String) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = window)]
            self,
            async move {
                if let Some(refusal) = model.open_main_checkout(&project).await {
                    window.toast(&refusal);
                }
            }
        ));
    }

    /// Shows the session `reference` names on its Agent tab, whichever tab it showed last.
    fn open_terminal(&self, reference: String) {
        let imp = self.imp();
        let Some(model) = imp.model.get() else { return };
        model.select(&Selection::Session(reference));
        imp.session_screen.show_tab("agent");
    }

    /// Opens the selected session's checkout in the editor setting's editor; its screen
    /// shows why the core refused.
    fn open_in_editor(&self) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        glib::spawn_future_local(async move { model.open_checkout_in_editor().await });
    }

    /// Enables the outcome and open actions the selected session's header offers now.
    fn enable_outcomes(&self) {
        let header = self.imp().model.get().and_then(HostModel::session_header);
        for (outcome, action) in OUTCOME_ACTIONS {
            let can_choose = header
                .as_ref()
                .is_some_and(|header| header.can_choose(outcome));
            self.action_set_enabled(action, can_choose);
        }
        self.action_set_enabled(
            "win.open-in-browser",
            header.as_ref().is_some_and(|header| header.url.is_some()),
        );
        self.action_set_enabled("win.open-in-editor", header.is_some());
    }

    /// Chooses `outcome` for the selected session, asking first when it asks; says so once
    /// it is done. The session's screen shows why the core refused it. Keep and Cut open
    /// their dialogs.
    fn choose(&self, outcome: SessionOutcome) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        match outcome {
            SessionOutcome::Keep => {
                glib::spawn_future_local(async move { model.open_keep().await });
                return;
            }
            SessionOutcome::Cut => {
                glib::spawn_future_local(async move { model.open_cut().await });
                return;
            }
            SessionOutcome::Stop | SessionOutcome::Start | SessionOutcome::End => {}
        }
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = window)]
            self,
            async move {
                let asking = window.clone();
                let done = model
                    .choose(outcome, move |confirmation| ask(asking, confirmation))
                    .await;
                if let Some(done) = done {
                    window.toast(&done);
                }
            }
        ));
    }

    /// Removes `project` from Dailies once the user confirms, or says which of its sessions
    /// to keep, cut or end first, or why the core refused.
    fn remove_project(&self, project: String) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = window)]
            self,
            async move {
                model
                    .remove_project(&project, |alert| ask_to_remove(window.clone(), alert))
                    .await;
            }
        ));
    }

    /// Shows the screen of the model's state and selection.
    fn show_screen(&self) {
        let imp = self.imp();
        let Some(model) = imp.model.get() else { return };
        let is_running = model.state() == HostState::Running;
        self.action_set_enabled("win.add-project", is_running);
        self.action_set_enabled("win.settings", is_running);
        for action in [
            "win.new-session",
            "win.new-session-in",
            "win.remove-project",
        ] {
            self.action_set_enabled(action, model.has_projects());
        }
        let problem = model.problem().unwrap_or_default();
        let (screen, title) = match model.state() {
            HostState::Starting => ("starting", "Dailies".to_owned()),
            HostState::AnotherHostRunning => {
                imp.problem_page
                    .set_title("Another Dailies host is running");
                imp.problem_page.set_description(Some(&problem));
                ("problem", "Dailies".to_owned())
            }
            HostState::Failed => {
                imp.problem_page.set_title("Dailies couldn't start");
                imp.problem_page.set_description(Some(&problem));
                ("problem", "Dailies".to_owned())
            }
            HostState::Running => match model.selection() {
                Selection::Home => ("home", "Home".to_owned()),
                Selection::Session(reference) => {
                    let name = model
                        .session_header()
                        .map_or(reference, |header| header.name);
                    ("session", name)
                }
            },
        };
        imp.screens.set_visible_child_name(screen);
        imp.content_page.set_title(&title);
    }
}

/// Shows `confirmation` over `window`; whether the user confirmed it.
async fn ask(window: DailiesWindow, confirmation: OutcomeConfirmation) -> bool {
    let mut body = confirmation.body;
    for line in &confirmation.lines {
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str("\u{2022} ");
        body.push_str(line);
    }
    if let Some(note) = &confirmation.note {
        body.push_str("\n\n");
        body.push_str(note);
    }
    let dialog = adw::AlertDialog::new(Some(&confirmation.heading), Some(&body));
    dialog.add_responses(&[("cancel", "Cancel"), ("confirm", &confirmation.confirm)]);
    let appearance = if confirmation.is_destructive {
        adw::ResponseAppearance::Destructive
    } else {
        adw::ResponseAppearance::Suggested
    };
    dialog.set_response_appearance("confirm", appearance);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.choose_future(Some(&window)).await == "confirm"
}

/// Shows Remove project…'s `alert` over `window`; whether the user chose to remove the
/// project, when the alert asks.
async fn ask_to_remove(window: DailiesWindow, alert: RemoveProjectAlert) -> bool {
    let dialog = adw::AlertDialog::new(Some(&alert.heading), Some(&alert.body));
    let Some(confirm) = &alert.confirm else {
        dialog.add_response("ok", "OK");
        dialog.set_default_response(Some("ok"));
        dialog.set_close_response("ok");
        dialog.choose_future(Some(&window)).await;
        return false;
    };
    dialog.add_responses(&[("cancel", "Cancel"), ("remove", confirm)]);
    dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.choose_future(Some(&window)).await == "remove"
}
