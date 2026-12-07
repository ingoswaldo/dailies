//! One argument of the agent form: the model's [`AgentArgument`], its value bound both
//! ways, and Move up, Move down and Remove through the model's [`AgentForm`].

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{AgentArgument, AgentForm};
use gtk::glib;

mod imp {
    use std::cell::OnceCell;

    use adw::subclass::prelude::*;
    use dailies_linux_model::{AgentArgument, AgentForm};
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/settings/argument_row.ui")]
    pub struct ArgumentRow {
        #[template_child]
        pub(super) up_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) down_button: TemplateChild<gtk::Button>,
        pub(super) form: OnceCell<AgentForm>,
        pub(super) argument: OnceCell<AgentArgument>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ArgumentRow {
        const NAME: &'static str = "DailiesArgumentRow";
        type Type = super::ArgumentRow;
        type ParentType = adw::EntryRow;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[gtk::template_callbacks]
    impl ArgumentRow {
        #[template_callback]
        fn move_up(&self) {
            self.obj().move_by(-1);
        }

        #[template_callback]
        fn move_down(&self) {
            self.obj().move_by(1);
        }

        #[template_callback]
        fn remove(&self) {
            if let (Some(form), Some(argument)) = (self.form.get(), self.argument.get()) {
                form.remove_argument(argument);
            }
        }
    }

    impl ObjectImpl for ArgumentRow {}
    impl WidgetImpl for ArgumentRow {}
    impl ListBoxRowImpl for ArgumentRow {}
    impl PreferencesRowImpl for ArgumentRow {}
    impl EntryRowImpl for ArgumentRow {}
    impl EditableImpl for ArgumentRow {}
}

glib::wrapper! {
    pub struct ArgumentRow(ObjectSubclass<imp::ArgumentRow>)
        @extends adw::EntryRow, adw::PreferencesRow, gtk::ListBoxRow, gtk::Widget,
        @implements gtk::Accessible, gtk::Actionable, gtk::Buildable, gtk::ConstraintTarget,
            gtk::Editable;
}

impl ArgumentRow {
    /// The row of `argument`, one of `form`'s, its text bound to it both ways.
    pub fn new(form: &AgentForm, argument: &AgentArgument) -> Self {
        let row: Self = glib::Object::new();
        let imp = row.imp();
        imp.form.set(form.clone()).expect("set once");
        imp.argument.set(argument.clone()).expect("set once");
        argument
            .bind_property("value", &row, "text")
            .bidirectional()
            .sync_create()
            .build();
        row
    }

    /// Lets it move up unless it is `first`, and down unless it is `last`.
    pub fn set_place(&self, first: bool, last: bool) {
        let imp = self.imp();
        imp.up_button.set_sensitive(!first);
        imp.down_button.set_sensitive(!last);
    }

    fn move_by(&self, offset: i32) {
        let imp = self.imp();
        if let (Some(form), Some(argument)) = (imp.form.get(), imp.argument.get()) {
            form.move_argument(argument, offset);
        }
    }
}
