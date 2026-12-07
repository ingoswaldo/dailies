//! The Environment tab's Database card: the model's [`DatabaseCard`] of the selected
//! session, shown again each time it changes. Copy connection URL, its `database.copy-url`
//! action, asks the model for the URL, copies it and says so: its button reads Copied for a
//! moment, and a screen reader hears it.

use std::time::Duration;

use adw::subclass::prelude::*;
use dailies_linux_model::{DatabaseCard as DatabaseCardModel, HostModel};
use gtk::glib;
use gtk::prelude::*;

use crate::ui::shared::{state, text};

/// What Copy connection URL's button reads, as its template gives it.
const COPY_LABEL: &str = "Copy connection URL";
/// How long its button reads Copied once it has copied.
const COPIED_FOR: Duration = Duration::from_secs(2);

mod imp {
    use std::cell::{OnceCell, RefCell};

    use adw::subclass::prelude::*;
    use dailies_linux_model::HostModel;
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/environment/database_card.ui")]
    pub struct DatabaseCard {
        #[template_child]
        pub(super) owned: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) details: TemplateChild<gtk::Grid>,
        #[template_child]
        pub(super) name: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) server: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) mode: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) main_checkout_title: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) main_checkout: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) copy_url: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) notice: TemplateChild<gtk::Label>,
        pub(super) model: OnceCell<HostModel>,
        /// The session whose database it shows, `<project>/<slug>`.
        pub(super) session: RefCell<String>,
        /// Puts Copy connection URL's label back, while its button reads Copied.
        pub(super) restore_label: RefCell<Option<glib::SourceId>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DatabaseCard {
        const NAME: &'static str = "DailiesDatabaseCard";
        type Type = super::DatabaseCard;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.install_action("database.copy-url", None, |card, _, _| card.copy_url());
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for DatabaseCard {
        fn dispose(&self) {
            if let Some(restore) = self.restore_label.take() {
                restore.remove();
            }
        }
    }

    impl WidgetImpl for DatabaseCard {}
    impl BoxImpl for DatabaseCard {}
}

glib::wrapper! {
    pub struct DatabaseCard(ObjectSubclass<imp::DatabaseCard>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl DatabaseCard {
    /// Asks `model` for the connection URL that Copy connection URL copies.
    pub fn set_model(&self, model: &HostModel) {
        self.imp()
            .model
            .set(model.clone())
            .expect("the card shows one model");
    }

    /// Shows `card`, the model's Database card of `session`. Another session's button
    /// doesn't read Copied.
    pub fn show(&self, session: &str, card: &DatabaseCardModel) {
        let imp = self.imp();
        if *imp.session.borrow() != session {
            imp.session.replace(session.to_owned());
            self.stop_saying_copied();
        }
        let details = card.details.as_ref();
        imp.details.set_visible(details.is_some());
        imp.owned
            .set_visible(details.is_some_and(|details| details.is_owned));
        imp.copy_url.set_visible(card.can_copy_url());
        text::show(&imp.notice, card.notice.as_deref());
        text::show(&imp.problem, card.problem.as_deref());
        let Some(details) = details else {
            return;
        };
        imp.name.set_label(&details.name);
        imp.name.set_tooltip_text(details.name_tooltip.as_deref());
        imp.server.set_label(&details.server);
        imp.mode.set_label(&details.mode);
        let main_checkout = details.main_checkout.as_ref();
        imp.main_checkout_title.set_visible(main_checkout.is_some());
        text::show(
            &imp.main_checkout,
            main_checkout.map(|main| main.text.as_str()),
        );
        if let Some(main) = main_checkout {
            imp.main_checkout
                .set_css_classes(&["state-text", state::colour_class(main.colour)]);
        }
    }

    /// Copies the connection URL the model gives, and says so; why it gives none shows on
    /// the card. Once another session shows, only a screen reader hears it was copied.
    fn copy_url(&self) {
        let imp = self.imp();
        let Some(model) = imp.model.get().cloned() else {
            return;
        };
        let session = imp.session.borrow().clone();
        let card = self.downgrade();
        glib::spawn_future_local(async move {
            let Some(url) = model.database_url().await else {
                return;
            };
            let Some(card) = card.upgrade() else { return };
            card.clipboard().set_text(&url);
            if *card.imp().session.borrow() == session {
                card.say_copied();
            } else {
                card.announce_copied();
            }
        });
    }

    /// Has Copy connection URL's button read Copied for a moment, and tells a screen reader.
    fn say_copied(&self) {
        let imp = self.imp();
        self.stop_saying_copied();
        imp.copy_url.set_label("Copied");
        self.announce_copied();
        let restore = glib::timeout_add_local_once(
            COPIED_FOR,
            glib::clone!(
                #[weak(rename_to = card)]
                self,
                move || {
                    let imp = card.imp();
                    imp.restore_label.take();
                    imp.copy_url.set_label(COPY_LABEL);
                }
            ),
        );
        imp.restore_label.replace(Some(restore));
    }

    /// Tells a screen reader the connection URL was copied.
    fn announce_copied(&self) {
        self.announce(
            "Copied the connection URL",
            gtk::AccessibleAnnouncementPriority::Medium,
        );
    }

    /// Puts Copy connection URL's label back now, if its button reads Copied.
    fn stop_saying_copied(&self) {
        let imp = self.imp();
        if let Some(restore) = imp.restore_label.take() {
            restore.remove();
        }
        imp.copy_url.set_label(COPY_LABEL);
    }
}
