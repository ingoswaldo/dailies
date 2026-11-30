//! One file's row in the Changes tab: the model's [`ChangedFile`] of it, shown again each
//! time it changes. A screen reader reads its kind of change, its path and its line counts.
//! Its check box shows the file's staging as the model says it; toggling it activates
//! `changes.toggle-staged` with the file's path, and the check box waits for the model.

use adw::subclass::prelude::*;
use dailies_linux_model::{ChangedFile, Staging};
use gtk::prelude::*;
use gtk::{accessible, glib};

mod imp {
    use std::cell::{Cell, OnceCell};

    use adw::subclass::prelude::*;
    use gtk::glib;
    use gtk::prelude::*;

    use dailies_linux_model::Staging;

    use crate::ui::changes::LineCounts;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/changes/changed_file_row.ui")]
    pub struct ChangedFileRow {
        #[template_child]
        pub(super) staged: TemplateChild<gtk::CheckButton>,
        #[template_child]
        pub(super) letter: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) path: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) counts: TemplateChild<LineCounts>,
        /// The path of the file it shows.
        pub(super) file: OnceCell<String>,
        /// Its staging, as the model said last.
        pub(super) staging: Cell<Option<Staging>>,
        /// It is showing what the model says, which isn't the user toggling its check box.
        pub(super) is_showing: Cell<bool>,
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

    impl ObjectImpl for ChangedFileRow {
        fn constructed(&self) {
            self.parent_constructed();
            self.staged.connect_toggled(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |_| {
                    if imp.is_showing.get() {
                        return;
                    }
                    let row = imp.obj();
                    // The model says where the file is once the core has staged it.
                    row.show_staging(imp.staging.get());
                    let path = row.file().to_variant();
                    if let Err(error) = row.activate_action("changes.toggle-staged", Some(&path)) {
                        tracing::warn!(%error, "could not toggle a file's staging");
                    }
                }
            ));
        }
    }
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
        imp.staging.set(file.staging);
        self.show_staging(file.staging);
        let toggle = file.toggle_label();
        imp.staged.set_tooltip_text(Some(&toggle));
        imp.staged
            .update_property(&[accessible::Property::Label(&toggle)]);
    }

    /// Shows `staging` in its check box: checked once staged whole, mixed while partly
    /// staged; none for a file that can't be staged.
    fn show_staging(&self, staging: Option<Staging>) {
        let imp = self.imp();
        imp.is_showing.set(true);
        imp.staged.set_visible(staging.is_some());
        imp.staged.set_active(staging == Some(Staging::Staged));
        imp.staged
            .set_inconsistent(staging == Some(Staging::Partly));
        imp.is_showing.set(false);
    }
}
