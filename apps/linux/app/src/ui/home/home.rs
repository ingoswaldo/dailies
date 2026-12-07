//! Home: what the model's [`Home`](dailies_linux_model::Home) lists, made again only when it
//! changes, with the keyboard focus kept on the session it was on.

use adw::subclass::prelude::*;
use dailies_linux_model::HostModel;
use gtk::glib;
use gtk::prelude::*;

use super::{NeedsInputNotice, ProjectCard};

mod imp {
    use std::cell::{OnceCell, RefCell};

    use adw::subclass::prelude::*;
    use dailies_linux_model::HostModel;
    use gtk::glib;
    use gtk::prelude::*;

    use crate::ui::shortcuts;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/home/home.ui")]
    pub struct Home {
        #[template_child]
        pub(super) notices: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) empty: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) projects: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) new_session_button: TemplateChild<gtk::Button>,
        pub(super) model: OnceCell<HostModel>,
        /// Connected to the model, which outlives Home's widgets.
        pub(super) handlers: RefCell<Vec<(glib::Object, glib::SignalHandlerId)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Home {
        const NAME: &'static str = "DailiesHome";
        type Type = super::Home;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Home {
        fn constructed(&self) {
            self.parent_constructed();
            shortcuts::show_shortcut(&*self.new_session_button, "New session", "win.new-session");
        }

        fn dispose(&self) {
            for (object, handler) in self.handlers.take() {
                object.disconnect(handler);
            }
        }
    }

    impl WidgetImpl for Home {}
    impl BinImpl for Home {}
}

glib::wrapper! {
    pub struct Home(ObjectSubclass<imp::Home>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Home {
    /// Shows what `model` lists on Home, as the core reports it.
    pub fn set_model(&self, model: &HostModel) {
        let imp = self.imp();
        imp.model.set(model.clone()).expect("Home shows one model");
        let listed = model.connect_home_notify(glib::clone!(
            #[weak(rename_to = home)]
            self,
            move |_| home.show_current()
        ));
        imp.handlers
            .borrow_mut()
            .push((model.clone().upcast(), listed));
        self.show_current();
    }

    /// Shows what the model lists. The model notifies only when that changes; the row or
    /// button with the keyboard focus keeps it, made again for its session.
    fn show_current(&self) {
        let imp = self.imp();
        let Some(home) = imp.model.get().and_then(HostModel::home) else {
            return;
        };
        let focused = self.focused_session();
        clear(&imp.notices);
        for notice in &home.notices {
            imp.notices.append(&NeedsInputNotice::new(notice));
        }
        imp.notices.set_visible(!home.notices.is_empty());
        imp.empty.set_visible(home.has_no_projects());
        clear(&imp.projects);
        for project in &home.projects {
            imp.projects.append(&ProjectCard::new(project));
        }
        if let Some((kind, action, target)) = focused {
            self.focus_session(kind, action.as_deref(), &target);
        }
    }

    /// The kind of the widget with the keyboard focus, when it is one that acts on a
    /// session or a project (a session's row or its Open in browser, a notice's button),
    /// its action and its target.
    fn focused_session(&self) -> Option<(glib::Type, Option<glib::GString>, glib::Variant)> {
        let focus = self.root()?.focus()?;
        let home: &gtk::Widget = self.upcast_ref();
        let mut widget = Some(focus);
        while let Some(current) = widget {
            if &current == home {
                return None;
            }
            if let Some(actionable) = current.downcast_ref::<gtk::Actionable>()
                && let Some(target) = actionable.action_target_value()
            {
                return Some((current.type_(), actionable.action_name(), target));
            }
            widget = current.parent();
        }
        None
    }

    /// Focuses the widget of `kind` that activates `action` on `target`, if Home still has
    /// one.
    fn focus_session(&self, kind: glib::Type, action: Option<&str>, target: &glib::Variant) {
        let mut pending: Vec<gtk::Widget> = self.first_child().into_iter().collect();
        while let Some(widget) = pending.pop() {
            let shows_it = widget.type_() == kind
                && widget
                    .downcast_ref::<gtk::Actionable>()
                    .is_some_and(|actionable| {
                        actionable.action_name().as_deref() == action
                            && actionable.action_target_value().as_ref() == Some(target)
                    });
            if shows_it {
                widget.grab_focus();
                return;
            }
            pending.extend(widget.next_sibling());
            pending.extend(widget.first_child());
        }
    }
}

/// Removes every child of `container`.
fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}
