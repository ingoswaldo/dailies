//! A project's card on Home: its name, where it is and what Dailies knows of it, then its
//! main checkout, which opens its main checkout URL, and its sessions.

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{HomeMainCheckout, HomeProject};
use gtk::{accessible, glib};

use super::HomeSessionRow;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/home/project_card.ui")]
    pub struct ProjectCard {
        #[template_child]
        pub(super) name: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) path: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) chips: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) new_session: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) remove: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) rows: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) main_checkout: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) main_checkout_icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub(super) main_checkout_open: TemplateChild<gtk::Button>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ProjectCard {
        const NAME: &'static str = "DailiesProjectCard";
        type Type = super::ProjectCard;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ProjectCard {}
    impl WidgetImpl for ProjectCard {}
    impl BoxImpl for ProjectCard {}
}

glib::wrapper! {
    pub struct ProjectCard(ObjectSubclass<imp::ProjectCard>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl ProjectCard {
    /// The card of `project`.
    pub fn new(project: &HomeProject) -> Self {
        let card: Self = glib::Object::new();
        let imp = card.imp();
        imp.name.set_label(&project.name);
        imp.path.set_label(&project.path);
        imp.path.set_tooltip_text(Some(&project.path));
        let new_session = format!("New session in {}", project.name);
        imp.new_session
            .set_action_target_value(Some(&project.name.to_variant()));
        imp.new_session.set_tooltip_text(Some(&new_session));
        imp.new_session
            .update_property(&[accessible::Property::Label(&new_session)]);
        imp.remove
            .set_action_target_value(Some(&project.name.to_variant()));
        // Its tooltip says what it does beside the name; read alone, it names the project.
        imp.remove
            .update_property(&[accessible::Property::Label(&format!(
                "Remove project {}\u{2026}",
                project.name
            ))]);
        if !project.chips.is_empty() {
            imp.chips.set_label(&project.chips.join(" \u{b7} "));
            imp.chips.set_visible(true);
        }
        card.show_main_checkout(&project.name, &project.main_checkout);
        for session in &project.sessions {
            imp.rows.append(&HomeSessionRow::new(session));
        }
        if project.sessions.is_empty() {
            let none = adw::ActionRow::builder()
                .title("No sessions yet")
                .use_markup(false)
                .activatable(false)
                .build();
            none.add_css_class("dim-label");
            imp.rows.append(&none);
        }
        imp.rows
            .update_property(&[accessible::Property::Label(&format!(
                "{}: main checkout and sessions",
                project.name
            ))]);
        card.update_property(&[accessible::Property::Label(&project.name)]);
        card
    }

    /// Its branch and main checkout URL, or why git can't say which branch it is on, and
    /// Open in browser while it has a URL.
    fn show_main_checkout(&self, project: &str, main_checkout: &HomeMainCheckout) {
        let imp = self.imp();
        let row = &*imp.main_checkout;
        let subtitle = [
            main_checkout.branch.as_deref(),
            main_checkout.problem.as_deref(),
            main_checkout.url.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" \u{b7} ");
        row.set_subtitle(&subtitle);
        if main_checkout.problem.is_some() {
            imp.main_checkout_icon
                .set_icon_name(Some("dialog-warning-symbolic"));
            imp.main_checkout_icon
                .add_css_class("main-checkout-problem");
        }
        row.update_property(&[accessible::Property::Label(&format!(
            "Main checkout, {subtitle}, run by you"
        ))]);
        if let Some(label) = main_checkout.open_label() {
            let open = &*imp.main_checkout_open;
            open.set_action_name(Some("win.open-main-checkout"));
            open.set_action_target_value(Some(&project.to_variant()));
            open.set_tooltip_text(Some(&label));
            open.update_property(&[accessible::Property::Label(&label)]);
            open.set_visible(true);
        }
    }
}
