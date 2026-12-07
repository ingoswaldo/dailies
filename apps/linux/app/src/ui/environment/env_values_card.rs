//! The Environment tab's Env values card: the model's [`EnvValuesCard`] of the selected
//! session. Its rows are made again only when the card changes, so a selection in one of
//! its values survives the tab's refreshes.

use adw::subclass::prelude::*;
use dailies_linux_model::{EnvValueRow, EnvValuesCard as EnvValuesCardModel};
use gtk::glib;
use gtk::prelude::*;

use crate::ui::shared::text;

mod imp {
    use std::cell::RefCell;

    use adw::subclass::prelude::*;
    use dailies_linux_model::EnvValuesCard as EnvValuesCardModel;
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/environment/env_values_card.ui")]
    pub struct EnvValuesCard {
        #[template_child]
        pub(super) title: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) values: TemplateChild<gtk::Grid>,
        #[template_child]
        pub(super) notice: TemplateChild<gtk::Label>,
        /// The card it shows, to make its rows again only when it changes.
        pub(super) shown: RefCell<Option<EnvValuesCardModel>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for EnvValuesCard {
        const NAME: &'static str = "DailiesEnvValuesCard";
        type Type = super::EnvValuesCard;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for EnvValuesCard {}
    impl WidgetImpl for EnvValuesCard {}
    impl BoxImpl for EnvValuesCard {}
}

glib::wrapper! {
    pub struct EnvValuesCard(ObjectSubclass<imp::EnvValuesCard>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl EnvValuesCard {
    /// Shows `card`, the model's Env values card of the selected session.
    pub fn show(&self, card: &EnvValuesCardModel) {
        let imp = self.imp();
        if imp.shown.borrow().as_ref() == Some(card) {
            return;
        }
        imp.title.set_label(&card.title);
        text::show(&imp.notice, card.notice.as_deref());
        let grid = &*imp.values;
        while let Some(child) = grid.first_child() {
            grid.remove(&child);
        }
        grid.set_visible(!card.rows.is_empty());
        if !card.rows.is_empty() {
            grid.attach(&column_title("Key"), 0, 0, 1, 1);
            grid.attach(&column_title("This session"), 1, 0, 1, 1);
            for (row, value) in (1..).step_by(2).zip(&card.rows) {
                grid.attach(
                    &gtk::Separator::new(gtk::Orientation::Horizontal),
                    0,
                    row,
                    2,
                    1,
                );
                attach_value(grid, row + 1, value);
            }
        }
        imp.shown.replace(Some(card.clone()));
    }
}

/// The title over one of the grid's columns.
fn column_title(title: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(title)
        .xalign(0.0)
        .css_classes(["dim-label", "caption"])
        .build()
}

/// Puts `value` in `grid`'s row `row`: its key, then the session's value over the main
/// checkout's.
fn attach_value(grid: &gtk::Grid, row: i32, value: &EnvValueRow) {
    let key = gtk::Label::builder()
        .label(&value.key)
        .xalign(0.0)
        .yalign(0.0)
        .selectable(true)
        .css_classes(["monospace", "env-key"])
        .build();
    let values = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .build();
    let session = gtk::Label::builder()
        .label(&value.session)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .css_classes(["monospace"])
        .build();
    let main_checkout = gtk::Label::builder()
        .label(&value.main_checkout)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .css_classes(["monospace", "caption", "env-main-checkout"])
        .build();
    values.append(&session);
    values.append(&main_checkout);
    grid.attach(&key, 0, row, 1, 1);
    grid.attach(&values, 1, row, 1, 1);
}
