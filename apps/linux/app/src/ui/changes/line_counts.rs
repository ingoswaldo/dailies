//! A file's or a view's line counts, as the macOS app shows them: `+42` in green and `−8`
//! in red, only the ones that say something, or `binary`. Three labels in a box, made in
//! code as `LogConsole` makes its text view: a template would hold nothing more.

use adw::subclass::prelude::*;
use dailies_linux_model::LineCount;
use gtk::glib;
use gtk::prelude::*;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;
    use gtk::prelude::*;

    #[derive(Debug, Default)]
    pub struct LineCounts {
        pub(super) added: gtk::Label,
        pub(super) removed: gtk::Label,
        pub(super) binary: gtk::Label,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LineCounts {
        const NAME: &'static str = "DailiesLineCounts";
        type Type = super::LineCounts;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("line-counts");
        }
    }

    impl ObjectImpl for LineCounts {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_spacing(4);
            obj.set_valign(gtk::Align::Center);
            // A row's or the toolbar's label already reads them.
            obj.set_accessible_role(gtk::AccessibleRole::Presentation);
            self.added.add_css_class("count-added");
            self.removed.add_css_class("count-removed");
            self.binary.set_label("binary");
            self.binary.add_css_class("dim-label");
            for label in [&self.added, &self.removed, &self.binary] {
                label.add_css_class("numeric");
                obj.append(label);
            }
        }
    }

    impl WidgetImpl for LineCounts {}
    impl BoxImpl for LineCounts {}
}

glib::wrapper! {
    pub struct LineCounts(ObjectSubclass<imp::LineCounts>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl LineCounts {
    /// Shows the lines `lines` adds and removes; `None` for a binary file.
    pub fn show(&self, lines: Option<LineCount>) {
        let imp = self.imp();
        imp.binary.set_visible(lines.is_none());
        let LineCount { added, removed } = lines.unwrap_or_default();
        imp.added.set_label(&format!("+{added}"));
        imp.added
            .set_visible(lines.is_some() && (added > 0 || removed == 0));
        imp.removed.set_label(&format!("\u{2212}{removed}"));
        imp.removed.set_visible(lines.is_some() && removed > 0);
    }
}
