//! One row of the sidebar, showing a [`SidebarItem`]: the brand row, which shows Home, with
//! the Branch D mark and its Home pill; a project's header, whose context menu offers
//! Remove project…; its main checkout; or a session, with its row state's dot and words. A
//! session's row and the main checkout's have Open in browser while they have a URL.

use adw::subclass::prelude::*;
use dailies_linux_model::{Selection, SidebarItem, SidebarItemKind};
use gtk::prelude::*;
use gtk::{accessible, gdk, gio, glib};

use crate::ui::shared::state;

mod imp {
    use std::cell::OnceCell;

    use adw::subclass::prelude::*;
    use dailies_linux_model::SidebarItem;
    use gtk::prelude::*;
    use gtk::{gdk, glib};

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
        #[template_child]
        pub(super) open_button: TemplateChild<gtk::Button>,
        pub(super) item: OnceCell<SidebarItem>,
        /// A project's context menu.
        pub(super) menu: OnceCell<gtk::PopoverMenu>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SidebarRow {
        const NAME: &'static str = "DailiesSidebarRow";
        type Type = super::SidebarRow;
        type ParentType = gtk::ListBoxRow;

        fn class_init(klass: &mut Self::Class) {
            LogoMark::ensure_type();
            klass.bind_template();
            // Shift+F10 and the Menu key open the context menu, as in other GNOME apps;
            // enabled on a project's row only.
            klass.install_action("menu.popup", None, |row, _, _| row.popup_menu(None));
            klass.add_binding_action(gdk::Key::F10, gdk::ModifierType::SHIFT_MASK, "menu.popup");
            klass.add_binding_action(gdk::Key::Menu, gdk::ModifierType::empty(), "menu.popup");
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SidebarRow {
        fn dispose(&self) {
            if let Some(menu) = self.menu.get() {
                menu.unparent();
            }
        }
    }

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
        row.action_set_enabled("menu.popup", false);
        match item.kind() {
            SidebarItemKind::Home => row.show_brand(),
            SidebarItemKind::Project => {
                imp.title.set_label(&item.title());
                imp.title.add_css_class("heading");
                row.show_subtitle(item.subtitle().as_deref());
                row.set_margin_top(12);
                row.add_project_menu(&item.title());
            }
            SidebarItemKind::MainCheckout => {
                imp.title.set_label(&item.title());
                imp.title.add_css_class("dim-label");
                row.show_subtitle(Some("Main checkout"));
                row.show_open(item, "win.open-main-checkout", item.project());
            }
            SidebarItemKind::Session => {
                row.show_session(item);
                row.show_open(item, "win.open-session-url", item.session());
            }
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

    /// Its Open in browser, which activates `action` on `target`, while the item has a URL
    /// to open.
    fn show_open(&self, item: &SidebarItem, action: &str, target: Option<String>) {
        let (Some(label), Some(target)) = (item.open_label(), target) else {
            return;
        };
        let button = &*self.imp().open_button;
        button.set_action_name(Some(action));
        button.set_action_target_value(Some(&target.to_variant()));
        button.set_tooltip_text(Some(&label));
        button.update_property(&[accessible::Property::Label(&label)]);
        button.set_visible(true);
    }

    /// Remove project… on `project`, from a right-click, a long press, Shift+F10 or the
    /// Menu key.
    fn add_project_menu(&self, project: &str) {
        let remove = gio::MenuItem::new(Some("Remove project\u{2026}"), None);
        remove.set_action_and_target_value(Some("win.remove-project"), Some(&project.to_variant()));
        let model = gio::Menu::new();
        model.append_item(&remove);
        let menu = gtk::PopoverMenu::from_model(Some(&model));
        menu.set_has_arrow(false);
        menu.set_halign(gtk::Align::Start);
        menu.set_parent(self);
        self.imp()
            .menu
            .set(menu)
            .expect("a project's row has one context menu");
        self.action_set_enabled("menu.popup", true);
        self.update_property(&[accessible::Property::HasPopup(true)]);

        let click = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .build();
        click.connect_pressed(glib::clone!(
            #[weak(rename_to = row)]
            self,
            move |gesture, _, x, y| {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                row.popup_menu(Some((x, y)));
            }
        ));
        self.add_controller(click);
        let press = gtk::GestureLongPress::builder().touch_only(true).build();
        press.connect_pressed(glib::clone!(
            #[weak(rename_to = row)]
            self,
            move |gesture, x, y| {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                row.popup_menu(Some((x, y)));
            }
        ));
        self.add_controller(press);
    }

    /// Opens the context menu at `point` in the row, or under the whole row from the
    /// keyboard.
    fn popup_menu(&self, point: Option<(f64, f64)>) {
        let Some(menu) = self.imp().menu.get() else {
            return;
        };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a point in the row, whose size is well within i32"
        )]
        let target = point.map(|(x, y)| gdk::Rectangle::new(x as i32, y as i32, 1, 1));
        menu.set_pointing_to(target.as_ref());
        menu.popup();
    }

    fn show_subtitle(&self, subtitle: Option<&str>) {
        let imp = self.imp();
        let Some(subtitle) = subtitle else { return };
        imp.subtitle.set_label(subtitle);
        imp.subtitle.set_visible(true);
        imp.details.set_visible(true);
    }
}
