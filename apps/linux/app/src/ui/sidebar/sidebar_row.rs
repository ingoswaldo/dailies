//! One row of the sidebar, showing a [`SidebarItem`].

use adw::subclass::prelude::*;
use dailies_linux_model::{Selection, SidebarItem, SidebarItemKind};
use gtk::prelude::*;
use gtk::{accessible, glib};

mod imp {
    use std::cell::OnceCell;

    use adw::subclass::prelude::*;
    use dailies_linux_model::SidebarItem;
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/sidebar/sidebar_row.ui")]
    pub struct SidebarRow {
        #[template_child]
        pub(super) title: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) subtitle: TemplateChild<gtk::Label>,
        pub(super) item: OnceCell<SidebarItem>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SidebarRow {
        const NAME: &'static str = "DailiesSidebarRow";
        type Type = super::SidebarRow;
        type ParentType = gtk::ListBoxRow;

        fn class_init(klass: &mut Self::Class) {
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
    /// The row for `item`. Only Home's and sessions' rows can be selected.
    pub fn new(item: &SidebarItem) -> Self {
        let row: Self = glib::Object::new();
        let imp = row.imp();
        let (title, subtitle) = labels(item);
        imp.title.set_label(&title);
        if let Some(subtitle) = &subtitle {
            imp.subtitle.set_label(subtitle);
            imp.subtitle.set_visible(true);
        }
        let is_selectable = item.is_selectable();
        row.set_selectable(is_selectable);
        row.set_activatable(is_selectable);
        match item.kind() {
            SidebarItemKind::Home => imp.title.add_css_class("heading"),
            SidebarItemKind::Project => {
                imp.title.add_css_class("heading");
                row.set_margin_top(12);
            }
            SidebarItemKind::MainCheckout => imp.title.add_css_class("dim-label"),
            SidebarItemKind::Session => {}
        }
        row.update_property(&[accessible::Property::Label(&accessible_label(
            item.kind(),
            &title,
            subtitle.as_deref(),
        ))]);
        imp.item
            .set(item.clone())
            .expect("a sidebar row is made for one item");
        row
    }

    /// What selecting it shows; `None` for a row that can't be selected.
    pub fn selection(&self) -> Option<Selection> {
        self.imp().item.get().and_then(SidebarItem::selection)
    }
}

/// What the row says: its title, and what it says under it.
fn labels(item: &SidebarItem) -> (String, Option<String>) {
    match item.kind() {
        SidebarItemKind::Home => ("Dailies".to_owned(), None),
        SidebarItemKind::MainCheckout => (item.title(), Some("Main checkout".to_owned())),
        SidebarItemKind::Project | SidebarItemKind::Session => (item.title(), item.subtitle()),
    }
}

/// What a screen reader reads for the row: what it is, then what it says under it.
fn accessible_label(kind: SidebarItemKind, title: &str, subtitle: Option<&str>) -> String {
    let title = match kind {
        SidebarItemKind::Home => "Dailies, Home".to_owned(),
        SidebarItemKind::Project => format!("Project {title}"),
        SidebarItemKind::MainCheckout => format!("Main checkout {title}"),
        SidebarItemKind::Session => title.to_owned(),
    };
    match (kind, subtitle) {
        (SidebarItemKind::MainCheckout, _) | (_, None) => title,
        (_, Some(subtitle)) => format!("{title}, {subtitle}"),
    }
}
