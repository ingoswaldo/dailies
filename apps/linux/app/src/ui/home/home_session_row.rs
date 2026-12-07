//! A session's row on its project's card: its state's dot, its name, its agent and session
//! URL, its row state in words and its mode. Activating it shows the session; its Open in
//! browser opens its session URL.

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::HomeSession;
use gtk::{accessible, glib};

use crate::ui::shared::state;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/home/home_session_row.ui")]
    pub struct HomeSessionRow {
        #[template_child]
        pub(super) dot: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) merged: TemplateChild<gtk::Image>,
        #[template_child]
        pub(super) state: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) mode: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) open_button: TemplateChild<gtk::Button>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for HomeSessionRow {
        const NAME: &'static str = "DailiesHomeSessionRow";
        type Type = super::HomeSessionRow;
        type ParentType = adw::ActionRow;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for HomeSessionRow {}
    impl WidgetImpl for HomeSessionRow {}
    impl ListBoxRowImpl for HomeSessionRow {}
    impl PreferencesRowImpl for HomeSessionRow {}
    impl ActionRowImpl for HomeSessionRow {}
}

glib::wrapper! {
    pub struct HomeSessionRow(ObjectSubclass<imp::HomeSessionRow>)
        @extends adw::ActionRow, adw::PreferencesRow, gtk::ListBoxRow, gtk::Widget,
        @implements gtk::Accessible, gtk::Actionable, gtk::Buildable, gtk::ConstraintTarget;
}

impl HomeSessionRow {
    /// The row of `session`.
    pub fn new(session: &HomeSession) -> Self {
        let row: Self = glib::Object::new();
        let imp = row.imp();
        row.set_title(&session.name);
        row.set_subtitle(&session.detail);
        state::paint(&*imp.dot, session.colour);
        imp.state.set_label(&session.state);
        state::paint(&*imp.state, session.colour);
        imp.mode.set_label(&session.mode);
        imp.merged.set_visible(session.is_pull_request_merged);
        row.set_action_target_value(Some(&session.session.to_variant()));
        if let Some(label) = session.open_label() {
            imp.open_button
                .set_action_name(Some("win.open-session-url"));
            imp.open_button
                .set_action_target_value(Some(&session.session.to_variant()));
            imp.open_button.set_tooltip_text(Some(&label));
            imp.open_button
                .update_property(&[accessible::Property::Label(&label)]);
            imp.open_button.set_visible(true);
        }
        row.update_property(&[accessible::Property::Label(&session.accessible_label())]);
        row
    }
}
