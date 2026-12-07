//! The Environment tab's status bar: the model's [`EnvironmentStatus`] of the selected
//! session, shown again each time it changes. Its buttons activate the tab's
//! `environment.restart-all`, `environment.stop` and `environment.start` actions.

use adw::subclass::prelude::*;
use dailies_linux_model::{EnvironmentAction, EnvironmentStatus};
use gtk::glib;
use gtk::prelude::*;

use crate::ui::shared::{state, text};

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;
    use gtk::prelude::*;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/environment/environment_status_bar.ui")]
    pub struct EnvironmentStatusBar {
        #[template_child]
        pub(super) dot: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) headline: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) origin: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) restart_all_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) stop_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) start_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) problem: TemplateChild<gtk::Label>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for EnvironmentStatusBar {
        const NAME: &'static str = "DailiesEnvironmentStatusBar";
        type Type = super::EnvironmentStatusBar;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for EnvironmentStatusBar {
        fn constructed(&self) {
            self.parent_constructed();
            for (button, action) in self.obj().buttons() {
                button.set_label(action.title());
            }
        }
    }
    impl WidgetImpl for EnvironmentStatusBar {}
    impl BoxImpl for EnvironmentStatusBar {}
}

glib::wrapper! {
    pub struct EnvironmentStatusBar(ObjectSubclass<imp::EnvironmentStatusBar>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl EnvironmentStatusBar {
    /// Shows `status`, the model's status bar of the selected session's environment.
    pub fn show(&self, status: &EnvironmentStatus) {
        let imp = self.imp();
        imp.dot
            .set_css_classes(&["state-dot", state::colour_class(status.colour)]);
        imp.headline.set_label(&status.headline);
        let origin = (!status.origin.is_empty()).then_some(status.origin.as_str());
        text::show(&imp.origin, origin);
        imp.origin.set_tooltip_text(origin);
        for (button, action) in self.buttons() {
            button.set_visible(status.actions.contains(&action));
            button.set_sensitive(status.can_act);
        }
        text::show(&imp.problem, status.problem.as_deref());
    }

    /// Gives the keyboard focus to the button `action` left behind: its own, or the one
    /// that took its place, as Start environment does once Stop environment has stopped
    /// it. `false` when none can take it.
    pub fn focus_after(&self, action: EnvironmentAction) -> bool {
        let imp = self.imp();
        let button = match action {
            EnvironmentAction::RestartAll if imp.restart_all_button.is_visible() => {
                &imp.restart_all_button
            }
            _ if imp.start_button.is_visible() => &imp.start_button,
            _ => &imp.stop_button,
        };
        button.is_visible() && button.is_sensitive() && button.grab_focus()
    }

    fn buttons(&self) -> [(&gtk::Button, EnvironmentAction); 3] {
        let imp = self.imp();
        [
            (&imp.restart_all_button, EnvironmentAction::RestartAll),
            (&imp.stop_button, EnvironmentAction::Stop),
            (&imp.start_button, EnvironmentAction::Start),
        ]
    }
}
