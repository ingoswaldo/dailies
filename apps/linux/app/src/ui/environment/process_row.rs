//! One process's row in the Environment tab: the model's [`ProcessRow`] of it, shown again
//! each time it changes. Its buttons activate the tab's `process.*` actions with the
//! process's name; a screen reader reads its name, its state, its port and its note.

use adw::subclass::prelude::*;
use dailies_linux_model::{ProcessAction, ProcessRow as ProcessRowModel};
use gtk::prelude::*;
use gtk::{accessible, glib};

use crate::ui::shared::{state, text};

mod imp {
    use std::cell::OnceCell;

    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/environment/process_row.ui")]
    pub struct ProcessRow {
        #[template_child]
        pub(super) dot: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) name: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) command: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) note: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) state: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) port: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) restart_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) stop_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) start_button: TemplateChild<gtk::Button>,
        /// The process it shows.
        pub(super) process: OnceCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ProcessRow {
        const NAME: &'static str = "DailiesProcessRow";
        type Type = super::ProcessRow;
        type ParentType = gtk::ListBoxRow;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ProcessRow {}
    impl WidgetImpl for ProcessRow {}
    impl ListBoxRowImpl for ProcessRow {}
}

glib::wrapper! {
    pub struct ProcessRow(ObjectSubclass<imp::ProcessRow>)
        @extends gtk::ListBoxRow, gtk::Widget,
        @implements gtk::Accessible, gtk::Actionable, gtk::Buildable, gtk::ConstraintTarget;
}

impl ProcessRow {
    /// The row of the process `name`, whose buttons act on it.
    pub fn new(name: &str) -> Self {
        let row: Self = glib::Object::new();
        let imp = row.imp();
        imp.process
            .set(name.to_owned())
            .expect("a new row has no process yet");
        for (button, action) in row.buttons() {
            button.set_icon_name(action.icon_name());
            button.set_action_target_value(Some(&name.to_variant()));
            let title = action.title(name);
            button.set_tooltip_text(Some(&title));
            button.update_property(&[accessible::Property::Label(&title)]);
        }
        row
    }

    /// The process it shows.
    pub fn process(&self) -> &str {
        self.imp()
            .process
            .get()
            .expect("a row is made with its process")
    }

    /// Shows `row`, the model's row of its process.
    pub fn show(&self, row: &ProcessRowModel) {
        let imp = self.imp();
        imp.name.set_label(&row.name);
        let colour = state::colour_class(row.colour);
        imp.dot.set_css_classes(&["state-dot", colour]);
        imp.state.set_css_classes(&["state-text", colour]);
        imp.state.set_label(&row.state);
        imp.command.set_label(&row.command);
        imp.command.set_tooltip_text(Some(&row.command));
        text::show(&imp.note, row.note.as_deref());
        imp.note.set_tooltip_text(row.note.as_deref());
        imp.port.set_label(&format!(":{}", row.port));
        for (button, action) in self.buttons() {
            button.set_visible(row.actions.contains(&action));
            button.set_sensitive(row.can_act);
        }
        self.update_property(&[accessible::Property::Label(&row.label())]);
    }

    /// Gives the keyboard focus to the button `action` left behind: its own, or the one
    /// that took its place, as Start does once Stop has stopped the process.
    pub fn focus_after(&self, action: ProcessAction) {
        let imp = self.imp();
        let button = match action {
            ProcessAction::Restart => &imp.restart_button,
            ProcessAction::Stop | ProcessAction::Start if imp.stop_button.is_visible() => {
                &imp.stop_button
            }
            ProcessAction::Stop | ProcessAction::Start => &imp.start_button,
        };
        if button.is_sensitive() {
            button.grab_focus();
        } else {
            self.grab_focus();
        }
    }

    fn buttons(&self) -> [(&gtk::Button, ProcessAction); 3] {
        let imp = self.imp();
        [
            (&imp.restart_button, ProcessAction::Restart),
            (&imp.stop_button, ProcessAction::Stop),
            (&imp.start_button, ProcessAction::Start),
        ]
    }
}
