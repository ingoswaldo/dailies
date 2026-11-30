//! A session's screen: the model's [`SessionHeader`] of the selected session, shown again
//! each time it changes, over its Agent, Changes and Environment tabs. Its outcome buttons activate the window's
//! actions, which the window enables as the header allows.

use adw::subclass::prelude::*;
use dailies_linux_model::{HostModel, SessionHeader, SessionOutcome};
use gtk::prelude::*;
use gtk::{accessible, gdk, glib};

use crate::ui::shared::{state, text};

/// Each outcome's shortcut, the window's action it activates, its key and how a screen
/// reader and its tooltip name the shortcut: Ctrl+Alt and a letter, as ⌥⌘ and a letter on
/// macOS.
pub const OUTCOME_SHORTCUTS: [(SessionOutcome, &str, gdk::Key, &str); 3] = [
    (
        SessionOutcome::Stop,
        "win.stop-session",
        gdk::Key::s,
        "Control+Alt+S",
    ),
    (
        SessionOutcome::Start,
        "win.start-session",
        gdk::Key::r,
        "Control+Alt+R",
    ),
    (
        SessionOutcome::End,
        "win.end-session",
        gdk::Key::e,
        "Control+Alt+E",
    ),
];

/// Each tab's name in the stack, its key with Alt, and how a screen reader names the
/// shortcut, as GNOME's tabbed apps switch tabs. The window's `win.session-tab` action
/// shows it.
pub const TAB_SHORTCUTS: [(&str, gdk::Key, &str); 3] = [
    ("agent", gdk::Key::_1, "Alt+1"),
    ("changes", gdk::Key::_2, "Alt+2"),
    ("environment", gdk::Key::_3, "Alt+3"),
];

mod imp {
    use std::cell::{OnceCell, RefCell};

    use adw::subclass::prelude::*;
    use dailies_linux_model::HostModel;
    use gtk::glib;
    use gtk::prelude::*;

    use crate::ui::changes::ChangesTab;
    use crate::ui::environment::EnvironmentTab;
    use crate::ui::session::AgentTab;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/session/session_screen.ui")]
    pub struct SessionScreen {
        #[template_child]
        pub(super) name: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) dot: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) state: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) detail: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) stop_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) start_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) end_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) setup: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) setup_spinner: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) setup_text: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) outcome_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) tab_switcher: TemplateChild<adw::ViewSwitcher>,
        #[template_child]
        pub(super) tabs: TemplateChild<adw::ViewStack>,
        #[template_child]
        pub(super) agent_tab: TemplateChild<AgentTab>,
        #[template_child]
        pub(super) changes_page: TemplateChild<adw::ViewStackPage>,
        #[template_child]
        pub(super) changes_tab: TemplateChild<ChangesTab>,
        #[template_child]
        pub(super) environment_page: TemplateChild<adw::ViewStackPage>,
        #[template_child]
        pub(super) environment_tab: TemplateChild<EnvironmentTab>,
        pub(super) model: OnceCell<HostModel>,
        /// Connected to the model, which outlives the screen's widgets.
        pub(super) handlers: RefCell<Vec<(glib::Object, glib::SignalHandlerId)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SessionScreen {
        const NAME: &'static str = "DailiesSessionScreen";
        type Type = super::SessionScreen;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            AgentTab::ensure_type();
            ChangesTab::ensure_type();
            EnvironmentTab::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SessionScreen {
        fn dispose(&self) {
            for (object, handler) in self.handlers.take() {
                object.disconnect(handler);
            }
        }
    }

    impl WidgetImpl for SessionScreen {}
    impl BinImpl for SessionScreen {}
}

glib::wrapper! {
    pub struct SessionScreen(ObjectSubclass<imp::SessionScreen>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl SessionScreen {
    /// Shows the header of the session `model` selects, as the core reports it.
    pub fn set_model(&self, model: &HostModel) {
        let imp = self.imp();
        imp.model
            .set(model.clone())
            .expect("the screen shows one model");
        imp.agent_tab.set_model(model);
        imp.changes_tab.set_model(model);
        imp.environment_tab.set_model(model);
        // The switcher makes its buttons itself: it names their shortcuts for them.
        let shortcuts = TAB_SHORTCUTS
            .iter()
            .map(|(tab, _, shortcut)| {
                let title = imp
                    .tabs
                    .child_by_name(tab)
                    .and_then(|page| imp.tabs.page(&page).title())
                    .unwrap_or_default();
                format!("{title} ({shortcut})")
            })
            .collect::<Vec<_>>()
            .join(", ");
        imp.tab_switcher.set_tooltip_text(Some(&shortcuts));
        imp.tab_switcher
            .update_property(&[accessible::Property::Description(&shortcuts)]);
        let changed = model.connect_session_header_notify(glib::clone!(
            #[weak(rename_to = screen)]
            self,
            move |model| screen.show(model.session_header().as_ref())
        ));
        // The Changes tab's title counts the files of the view it shows, as on macOS.
        let counted = model.connect_changes_tab_notify(glib::clone!(
            #[weak(rename_to = screen)]
            self,
            move |model| screen.show_changes_title(model)
        ));
        imp.handlers.borrow_mut().extend([
            (model.clone().upcast(), changed),
            (model.clone().upcast(), counted),
        ]);
        self.show(model.session_header().as_ref());
        self.show_changes_title(model);
    }

    /// Shows `header`; nothing to show on Home.
    fn show(&self, header: Option<&SessionHeader>) {
        let Some(header) = header else { return };
        let imp = self.imp();
        imp.name.set_label(&header.name);
        let colour = state::colour_class(header.state_colour);
        imp.dot.set_css_classes(&["state-dot", colour]);
        imp.state.set_css_classes(&["state-text", colour]);
        imp.state.set_label(&header.state);
        imp.detail.set_label(&header.detail);
        imp.detail.set_visible(!header.detail.is_empty());
        let setup = header.setup.as_deref();
        imp.setup.set_visible(setup.is_some());
        imp.setup_spinner.set_spinning(setup.is_some());
        imp.setup_text.set_label(setup.unwrap_or_default());
        text::show(&imp.problem, header.problem.as_deref());
        let was = imp.outcome_problem.label();
        text::show(&imp.outcome_problem, header.outcome_problem.as_deref());
        // Nothing has the focus on it: a screen reader says it now.
        if let Some(problem) = &header.outcome_problem
            && was != *problem
        {
            self.announce(problem, gtk::AccessibleAnnouncementPriority::High);
        }
        for (button, outcome) in [
            (&imp.stop_button, SessionOutcome::Stop),
            (&imp.start_button, SessionOutcome::Start),
            (&imp.end_button, SessionOutcome::End),
        ] {
            show_outcome(button, header, outcome);
        }
        // A single session has no Environment tab: it shows its Agent tab instead.
        imp.environment_page.set_visible(header.has_environment);
        if !header.has_environment
            && imp.tabs.visible_child_name().as_deref() == Some("environment")
        {
            imp.tabs.set_visible_child_name("agent");
        }
    }

    /// Titles the Changes tab with its count of files, once the model has read them.
    fn show_changes_title(&self, model: &HostModel) {
        let title = model
            .changes_tab()
            .map_or_else(|| "Changes".to_owned(), |tab| tab.title());
        self.imp().changes_page.set_title(Some(&title));
    }

    /// Shows the tab `name` names, if the session has it.
    pub fn show_tab(&self, name: &str) {
        let imp = self.imp();
        let Some(page) = imp.tabs.child_by_name(name) else {
            return;
        };
        if imp.tabs.page(&page).is_visible() {
            imp.tabs.set_visible_child(&page);
        }
    }
}

/// Shows `button` when `header` offers `outcome`, with its tooltip and shortcut.
fn show_outcome(button: &gtk::Button, header: &SessionHeader, outcome: SessionOutcome) {
    let offered = header
        .outcomes
        .iter()
        .find(|offered| offered.outcome == outcome);
    button.set_visible(offered.is_some());
    let Some(offered) = offered else { return };
    button.set_label(&offered.title);
    let shortcut = OUTCOME_SHORTCUTS
        .iter()
        .find(|(known, ..)| *known == outcome)
        .map(|(.., shortcut)| *shortcut);
    let tooltip = match shortcut {
        Some(shortcut) => format!(
            "{} ({})",
            offered.tooltip,
            shortcut.replace("Control", "Ctrl")
        ),
        None => offered.tooltip.clone(),
    };
    button.set_tooltip_text(Some(&tooltip));
    button.update_property(&[accessible::Property::Description(&offered.tooltip)]);
    if let Some(shortcut) = shortcut {
        button.update_property(&[accessible::Property::KeyShortcuts(shortcut)]);
    }
}
