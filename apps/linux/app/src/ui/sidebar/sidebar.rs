//! The sidebar: the model's rows, whose selection follows the model's both ways, and Add
//! project and Settings, which activate the window's actions.

use adw::subclass::prelude::*;
use dailies_linux_model::{HostModel, SidebarItem};
use gtk::prelude::*;
use gtk::{gio, glib};

use super::SidebarRow;

mod imp {
    use std::cell::{OnceCell, RefCell};

    use adw::subclass::prelude::*;
    use dailies_linux_model::HostModel;
    use gtk::glib;
    use gtk::prelude::*;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/sidebar/sidebar.ui")]
    pub struct Sidebar {
        #[template_child]
        pub(super) rows: TemplateChild<gtk::ListBox>,
        pub(super) model: OnceCell<HostModel>,
        /// Connected to the model, which outlives the sidebar's widgets.
        pub(super) handlers: RefCell<Vec<(glib::Object, glib::SignalHandlerId)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Sidebar {
        const NAME: &'static str = "DailiesSidebar";
        type Type = super::Sidebar;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Sidebar {
        fn dispose(&self) {
            for (object, handler) in self.handlers.take() {
                object.disconnect(handler);
            }
        }
    }

    impl WidgetImpl for Sidebar {
        /// Focus goes to the selected row, where the arrow keys move the selection.
        fn grab_focus(&self) -> bool {
            match self.rows.selected_row() {
                Some(row) => row.grab_focus(),
                None => self.rows.grab_focus(),
            }
        }
    }
    impl BoxImpl for Sidebar {}
}

glib::wrapper! {
    pub struct Sidebar(ObjectSubclass<imp::Sidebar>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl Sidebar {
    /// Lists `model`'s rows, and selects what it selects.
    pub fn set_model(&self, model: &HostModel) {
        let imp = self.imp();
        imp.model
            .set(model.clone())
            .expect("the sidebar shows one model");
        let items = model.sidebar();
        imp.rows.bind_model(Some(&items), |item| {
            let item = item
                .downcast_ref::<SidebarItem>()
                .expect("the sidebar lists sidebar items");
            SidebarRow::new(item).upcast()
        });
        imp.rows.connect_row_selected(glib::clone!(
            #[weak]
            model,
            move |_, row| {
                // None while the rows are made again: the model's selection stays.
                let selection = row
                    .and_then(|row| row.downcast_ref::<SidebarRow>())
                    .and_then(SidebarRow::selection);
                if let Some(selection) = selection {
                    model.select(&selection);
                }
            }
        ));
        let selected = model.connect_selected_session_notify(glib::clone!(
            #[weak(rename_to = sidebar)]
            self,
            move |_| sidebar.select_current()
        ));
        // After bind_model's own handler, so the rows are already there.
        let listed = items.connect_items_changed(glib::clone!(
            #[weak(rename_to = sidebar)]
            self,
            move |_, _, _, _| sidebar.select_current()
        ));
        imp.handlers.borrow_mut().extend([
            (model.clone().upcast(), selected),
            (items.upcast::<gio::ListModel>().upcast(), listed),
        ]);
        self.select_current();
    }

    /// Selects the row of what the model selects.
    fn select_current(&self) {
        let imp = self.imp();
        let Some(model) = imp.model.get() else { return };
        let selection = Some(model.selection());
        let row = (0..)
            .map_while(|index| imp.rows.row_at_index(index))
            .find(|row| {
                row.downcast_ref::<SidebarRow>()
                    .is_some_and(|row| row.selection() == selection)
            });
        let Some(row) = row else {
            imp.rows.unselect_all();
            return;
        };
        if !row.is_selected() {
            imp.rows.select_row(Some(&row));
        }
        self.keep_focus_on(&row);
    }

    /// Focuses `row` when the keyboard focus is on the list itself or nowhere: the rows
    /// came after the window took its first focus, or were made again with the focused
    /// one among them.
    fn keep_focus_on(&self, row: &gtk::ListBoxRow) {
        let Some(root) = self.root() else { return };
        let focus = root.focus();
        let rows: &gtk::Widget = self.imp().rows.upcast_ref();
        if focus.is_none() || focus.as_ref() == Some(rows) {
            row.grab_focus();
        }
    }
}
