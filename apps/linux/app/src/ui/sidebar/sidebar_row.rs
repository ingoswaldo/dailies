//! One row of the sidebar, showing a [`SidebarItem`]: the brand row, which shows Home, with
//! the Branch D mark and its Home pill; a project's header; its main checkout; or a
//! session, with its row state's dot and words.

use adw::subclass::prelude::*;
use dailies_linux_model::{Selection, SidebarItem, SidebarItemKind};
use gtk::prelude::*;
use gtk::{accessible, glib};

use crate::ui::shared::state;

mod imp {
    use std::cell::OnceCell;

    use adw::subclass::prelude::*;
    use dailies_linux_model::SidebarItem;
    use gtk::glib;
    use gtk::prelude::*;

    use crate::ui::sidebar::LogoMark;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/sidebar/sidebar_row.ui")]
    pub struct SidebarRow {
        #[template_child]
        pub(super) logo: TemplateChild<LogoMark>,
        #[template_child]
        pub(super) dot: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) title: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) details: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) state: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) subtitle: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) merged: TemplateChild<gtk::Image>,
        #[template_child]
        pub(super) mode: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) home_pill: TemplateChild<gtk::Box>,
        pub(super) item: OnceCell<SidebarItem>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SidebarRow {
        const NAME: &'static str = "DailiesSidebarRow";
        type Type = super::SidebarRow;
        type ParentType = gtk::ListBoxRow;

        fn class_init(klass: &mut Self::Class) {
            LogoMark::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SidebarRow {}
    impl WidgetImpl for SidebarRow {}
    impl ListBoxRowImpl for SidebarRow {}
}

glib::wrapper! {
    pub struct SidebarRow(ObjectSubclass<imp::SidebarRow>)
        @extends gtk::ListBoxRow, gtk::Widget,
        @implements gtk::Accessible, gtk::Actionable, gtk::Buildable, gtk::ConstraintTarget;
}

impl SidebarRow {
    /// The row for `item`. Only the brand row and sessions' rows can be selected.
    pub fn new(item: &SidebarItem) -> Self {
        let row: Self = glib::Object::new();
        let imp = row.imp();
        let is_selectable = item.is_selectable();
        row.set_selectable(is_selectable);
        row.set_activatable(is_selectable);
        match item.kind() {
            SidebarItemKind::Home => row.show_brand(),
            SidebarItemKind::Project => {
                imp.title.set_label(&item.title());
                imp.title.add_css_class("heading");
                row.show_subtitle(item.subtitle().as_deref());
                row.set_margin_top(12);
            }
            SidebarItemKind::MainCheckout => {
                imp.title.set_label(&item.title());
                imp.title.add_css_class("dim-label");
                row.show_subtitle(Some("Main checkout"));
            }
            SidebarItemKind::Session => row.show_session(item),
        }
        row.update_property(&[accessible::Property::Label(&item.accessible_label())]);
        imp.item
            .set(item.clone())
            .expect("a sidebar row is made for one item");
        row
    }

    /// What selecting it shows; `None` for a row that can't be selected.
    pub fn selection(&self) -> Option<Selection> {
        self.imp().item.get().and_then(SidebarItem::selection)
    }

    /// The mark, "Dailies", and the Home pill, which `rules.css` shows on hover, with the
    /// keyboard focus, and while the row is selected, that is while Home is open.
    fn show_brand(&self) {
        let imp = self.imp();
        self.add_css_class("brand-row");
        imp.logo.set_visible(true);
        imp.title.set_label("Dailies");
        imp.title.add_css_class("brand-name");
        imp.home_pill.set_visible(true);
        self.set_margin_bottom(6);
    }

    /// Its row state's dot, its name with its row state in words under it, and its mode.
    /// Its agent is on Home and in its accessible label: beside the row state, the
    /// sidebar's width would cut both short.
    fn show_session(&self, item: &SidebarItem) {
        let imp = self.imp();
        let colour = item.state_colour();
        imp.dot.set_visible(true);
        state::paint(&*imp.dot, colour);
        imp.title.set_label(&item.title());
        if let Some(label) = item.state() {
            imp.state.set_label(&label);
            imp.state.set_tooltip_text(Some(&label));
            imp.state.set_visible(true);
            state::paint(&*imp.state, colour);
            imp.details.set_visible(true);
        }
        imp.merged.set_visible(item.is_pull_request_merged());
        if let Some(mode) = item.mode() {
            imp.mode.set_label(&mode);
            imp.mode.set_visible(true);
        }
    }

    fn show_subtitle(&self, subtitle: Option<&str>) {
        let imp = self.imp();
        let Some(subtitle) = subtitle else { return };
        imp.subtitle.set_label(subtitle);
        imp.subtitle.set_visible(true);
        imp.details.set_visible(true);
    }
}
