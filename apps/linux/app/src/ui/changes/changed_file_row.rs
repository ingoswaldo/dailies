//! One file's row in the Changes tab: the model's [`ChangedFile`] of it, shown again each
//! time it changes. A screen reader reads its kind of change, its path and its line counts.

use adw::subclass::prelude::*;
use dailies_linux_model::ChangedFile;
use gtk::prelude::*;
use gtk::{accessible, glib};

mod imp {
    use std::cell::OnceCell;

    use adw::subclass::prelude::*;
    use gtk::glib;
    use gtk::prelude::*;

    use crate::ui::changes::LineCounts;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/changes/changed_file_row.ui")]
    pub struct ChangedFileRow {
        #[template_child]
        pub(super) letter: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) path: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) counts: TemplateChild<LineCounts>,
        /// The path of the file it shows.
        pub(super) file: OnceCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ChangedFileRow {
        const NAME: &'static str = "DailiesChangedFileRow";
        type Type = super::ChangedFileRow;
        type ParentType = gtk::ListBoxRow;

        fn class_init(klass: &mut Self::Class) {
            LineCounts::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ChangedFileRow {}
    impl WidgetImpl for ChangedFileRow {}
    impl ListBoxRowImpl for ChangedFileRow {}
}

glib::wrapper! {
    pub struct ChangedFileRow(ObjectSubclass<imp::ChangedFileRow>)
        @extends gtk::ListBoxRow, gtk::Widget,
        @implements gtk::Accessible, gtk::Actionable, gtk::Buildable, gtk::ConstraintTarget;
}

impl ChangedFileRow {
    /// The row of the file at `path`.
    pub fn new(path: &str) -> Self {
        let row: Self = glib::Object::new();
        row.imp()
            .file
            .set(path.to_owned())
            .expect("a new row has no file yet");
        row
    }

    /// The path of the file it shows.
    pub fn file(&self) -> &str {
        self.imp().file.get().expect("a row is made with its file")
    }

    /// Shows `file`, the model's row of its file.
    pub fn show(&self, file: &ChangedFile) {
        let imp = self.imp();
        imp.letter.set_label(file.kind.letter());
        imp.letter
            .set_css_classes(&["monospace", "file-kind", super::kind_class(file.kind)]);
        imp.path.set_label(&file.path);
        imp.counts.show(file.lines);
        self.set_tooltip_text(Some(&file.tooltip()));
        self.update_property(&[accessible::Property::Label(&file.label())]);
    }
}
