//! A session whose agent needs input, as Home lists it, with Open terminal, which shows the
//! session's agent terminal.

use adw::subclass::prelude::*;
use dailies_linux_model::HomeNotice;
use gtk::prelude::*;
use gtk::{accessible, glib};

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/home/needs_input_notice.ui")]
    pub struct NeedsInputNotice {
        #[template_child]
        pub(super) message: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) show_session: TemplateChild<gtk::Button>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for NeedsInputNotice {
        const NAME: &'static str = "DailiesNeedsInputNotice";
        type Type = super::NeedsInputNotice;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for NeedsInputNotice {}
    impl WidgetImpl for NeedsInputNotice {}
    impl BoxImpl for NeedsInputNotice {}
}

glib::wrapper! {
    pub struct NeedsInputNotice(ObjectSubclass<imp::NeedsInputNotice>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl NeedsInputNotice {
    /// The notice of `notice`, whose button shows its session's Agent tab.
    pub fn new(notice: &HomeNotice) -> Self {
        let widget: Self = glib::Object::new();
        let imp = widget.imp();
        imp.message.set_label(&notice.message);
        imp.show_session
            .set_action_target_value(Some(&notice.session.to_variant()));
        imp.show_session
            .update_property(&[accessible::Property::Label(&format!(
                "Open the agent terminal of {}",
                notice.session
            ))]);
        widget.update_property(&[accessible::Property::Label(&notice.message)]);
        widget
    }
}
