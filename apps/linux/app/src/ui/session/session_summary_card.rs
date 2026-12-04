//! A worktree session's summary card on its Agent tab, showing the model's
//! [`SessionSummary`]: its processes, each with its state dot, name, port and process state,
//! and its session database.

use adw::subclass::prelude::*;
use dailies_linux_model::SessionSummary;
use gtk::prelude::*;
use gtk::{accessible, glib};

use crate::ui::shared::state;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/session/session_summary_card.ui")]
    pub struct SessionSummaryCard {
        #[template_child]
        pub(super) processes: TemplateChild<gtk::Grid>,
        #[template_child]
        pub(super) no_processes: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) database_separator: TemplateChild<gtk::Separator>,
        #[template_child]
        pub(super) database: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) database_name: TemplateChild<gtk::Label>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SessionSummaryCard {
        const NAME: &'static str = "DailiesSessionSummaryCard";
        type Type = super::SessionSummaryCard;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SessionSummaryCard {}
    impl WidgetImpl for SessionSummaryCard {}
    impl BoxImpl for SessionSummaryCard {}
}

glib::wrapper! {
    pub struct SessionSummaryCard(ObjectSubclass<imp::SessionSummaryCard>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl SessionSummaryCard {
    /// Shows `summary`.
    pub fn show(&self, summary: &SessionSummary) {
        let imp = self.imp();
        while let Some(child) = imp.processes.first_child() {
            imp.processes.remove(&child);
        }
        for (row, process) in (0..).zip(&summary.processes) {
            let dot = gtk::Box::builder()
                .valign(gtk::Align::Center)
                .accessible_role(gtk::AccessibleRole::Presentation)
                .build();
            state::paint(&dot, process.colour);
            dot.add_css_class("state-dot");
            let name = gtk::Label::builder()
                .label(&process.name)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            name.update_property(&[accessible::Property::Label(&process.label())]);
            let port = gtk::Label::builder()
                .label(format!(":{}", process.port))
                .xalign(0.0)
                .hexpand(true)
                .accessible_role(gtk::AccessibleRole::Presentation)
                .css_classes(["summary-port", "caption"])
                .build();
            let words = gtk::Label::builder()
                .label(&process.state)
                .xalign(1.0)
                .accessible_role(gtk::AccessibleRole::Presentation)
                .css_classes(["state-text", "caption"])
                .build();
            state::paint(&words, process.colour);
            imp.processes.attach(&dot, 0, row, 1, 1);
            imp.processes.attach(&name, 1, row, 1, 1);
            imp.processes.attach(&port, 2, row, 1, 1);
            imp.processes.attach(&words, 3, row, 1, 1);
        }
        imp.no_processes.set_visible(summary.processes.is_empty());
        let database = summary.database.as_ref();
        imp.database_separator.set_visible(database.is_some());
        imp.database.set_visible(database.is_some());
        if let Some(database) = database {
            imp.database_name.set_label(&database.name);
            imp.database.set_tooltip_text(Some(&database.path));
            imp.database_name
                .update_property(&[accessible::Property::Label(&format!(
                    "Session database {}",
                    database.path
                ))]);
        }
    }
}
