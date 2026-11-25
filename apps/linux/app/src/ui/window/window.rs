//! The main window: the sidebar beside the screen of what it selects, or why the host
//! isn't running. The application asks before closing it quits (ADR-0016).

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{HostModel, HostState, Selection};
use gtk::{gio, glib};

/// What Add project says until its screen comes to the Linux app.
const ADD_PROJECT_LATER: &str =
    "Adding a project from the app comes later. For now, run dailies project add <folder>.";

/// What Settings says until its screen comes to the Linux app.
const SETTINGS_LATER: &str = "Settings come to the Linux app later.";

mod imp {
    use std::cell::{OnceCell, RefCell};

    use adw::subclass::prelude::*;
    use dailies_linux_model::{HostModel, Selection};
    use gtk::glib;
    use gtk::prelude::*;

    use super::{ADD_PROJECT_LATER, SETTINGS_LATER};
    use crate::ui::home::Home;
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
        pub(super) session_page: TemplateChild<adw::StatusPage>,
        pub(super) model: OnceCell<HostModel>,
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
            klass.install_action("win.add-project", None, |window, _, _| {
                window.toast(ADD_PROJECT_LATER);
            });
            klass.install_action("win.settings", None, |window, _, _| {
                window.toast(SETTINGS_LATER);
            });
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for DailiesWindow {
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
        imp.handlers
            .borrow_mut()
            .extend([state, selected, read].map(|handler| (model.clone().upcast(), handler)));
        window.show_screen();
        // So the arrow keys move through the sidebar's rows from the start.
        GtkWindowExt::set_focus(&window, Some(&*imp.sidebar));
        window
    }

    /// Shows `text` briefly at the bottom of the window.
    pub fn toast(&self, text: &str) {
        self.imp().toasts.add_toast(adw::Toast::new(text));
    }

    /// Shows the screen of the model's state and selection.
    fn show_screen(&self) {
        let imp = self.imp();
        let Some(model) = imp.model.get() else { return };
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
                    let snapshot = model.snapshot();
                    let row = snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.row(&reference));
                    let name = row.map_or_else(|| reference.clone(), |row| row.name.clone());
                    let description =
                        row.map(|row| format!("{} · {}", row.detail, row.state.label));
                    imp.session_page.set_title(&name);
                    imp.session_page.set_description(description.as_deref());
                    ("session", name)
                }
            },
        };
        imp.screens.set_visible_child_name(screen);
        imp.content_page.set_title(&title);
    }
}
