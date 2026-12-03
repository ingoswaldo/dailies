//! Create pull request: the model's [`CreatePullRequest`], its title, body and Draft bound to
//! it, starting from what the core proposed. Creating goes through the model; once the core
//! created the pull request the model closes the dialog, which emits `created` for the window
//! to say so. A refusal shows at the top, and the dialog keeps what was typed.

use std::sync::LazyLock;

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{CreatePullRequest, HostModel};
use glib::subclass::Signal;
use gtk::glib;

use crate::ui::shared::text::show;

mod imp {
    use std::cell::{Cell, OnceCell};

    use adw::prelude::*;
    use adw::subclass::prelude::*;
    use dailies_linux_model::{CreatePullRequest, HostModel};
    use gtk::glib;

    use super::{LazyLock, Signal};

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/session/create_pull_request_dialog.ui")]
    pub struct CreatePullRequestDialog {
        #[template_child]
        pub(super) cancel_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) create_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) subtitle: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) working: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) working_spinner: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) title_row: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub(super) body: TemplateChild<gtk::TextView>,
        #[template_child]
        pub(super) draft_check: TemplateChild<gtk::CheckButton>,
        pub(super) model: OnceCell<HostModel>,
        pub(super) create_pull_request: OnceCell<CreatePullRequest>,
        pub(super) is_closed: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CreatePullRequestDialog {
        const NAME: &'static str = "DailiesCreatePullRequestDialog";
        type Type = super::CreatePullRequestDialog;
        type ParentType = adw::Dialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[gtk::template_callbacks]
    impl CreatePullRequestDialog {
        #[template_callback]
        fn cancel(&self) {
            self.obj().close();
        }

        #[template_callback]
        fn create(&self) {
            self.obj().create();
        }
    }

    impl ObjectImpl for CreatePullRequestDialog {
        fn signals() -> &'static [Signal] {
            static SIGNALS: LazyLock<Vec<Signal>> = LazyLock::new(|| {
                // The core created the pull request: what to tell the user.
                vec![
                    Signal::builder("created")
                        .param_types([String::static_type()])
                        .build(),
                ]
            });
            SIGNALS.as_ref()
        }
    }

    impl WidgetImpl for CreatePullRequestDialog {}

    impl AdwDialogImpl for CreatePullRequestDialog {
        /// Closed by Escape or Cancel: the model closes Create pull request, which creates
        /// nothing.
        fn closed(&self) {
            self.parent_closed();
            self.is_closed.set(true);
            let (Some(model), Some(create_pull_request)) =
                (self.model.get(), self.create_pull_request.get())
            else {
                return;
            };
            if model.create_pull_request().as_ref() == Some(create_pull_request) {
                model.close_dialog();
            }
        }
    }
}

glib::wrapper! {
    pub struct CreatePullRequestDialog(ObjectSubclass<imp::CreatePullRequestDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl CreatePullRequestDialog {
    /// The dialog showing `create_pull_request`, which `model` creates.
    pub fn new(model: &HostModel, create_pull_request: &CreatePullRequest) -> Self {
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        imp.model.set(model.clone()).expect("set once");
        imp.create_pull_request
            .set(create_pull_request.clone())
            .expect("set once");
        dialog.bind(create_pull_request);
        dialog
    }

    /// Closes the dialog, as the model did, unless the user closed it already.
    pub fn dismiss(&self) {
        if !self.imp().is_closed.get() {
            self.force_close();
        }
    }

    /// Calls `handler` with what to tell the user once the core created the pull request.
    pub fn connect_created<F: Fn(&Self, &str) + 'static>(
        &self,
        handler: F,
    ) -> glib::SignalHandlerId {
        self.connect_closure(
            "created",
            false,
            glib::closure_local!(move |dialog: &Self, done: String| handler(dialog, &done)),
        )
    }

    /// Binds the fields to `create_pull_request`, and the rest to what it shows. Both live
    /// as long as the dialog, so the bindings and handlers need no disconnecting.
    fn bind(&self, create_pull_request: &CreatePullRequest) {
        let imp = self.imp();
        imp.subtitle.set_label(&create_pull_request.subtitle());
        create_pull_request
            .bind_property("title", &*imp.title_row, "text")
            .bidirectional()
            .sync_create()
            .build();
        create_pull_request
            .bind_property("body", &imp.body.buffer(), "text")
            .bidirectional()
            .sync_create()
            .build();
        create_pull_request
            .bind_property("is-draft", &*imp.draft_check, "active")
            .bidirectional()
            .sync_create()
            .build();
        create_pull_request
            .bind_property("can-create", &*imp.create_button, "sensitive")
            .sync_create()
            .build();
        create_pull_request
            .bind_property("is-creating", self, "can-close")
            .invert_boolean()
            .sync_create()
            .build();
        create_pull_request
            .bind_property("is-creating", &*imp.cancel_button, "sensitive")
            .invert_boolean()
            .sync_create()
            .build();
        create_pull_request
            .bind_property("is-creating", &*imp.working, "visible")
            .sync_create()
            .build();
        create_pull_request
            .bind_property("is-creating", &*imp.working_spinner, "spinning")
            .sync_create()
            .build();
        create_pull_request.connect_problem_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |create_pull_request| dialog.show_problem(create_pull_request)
        ));
        show(&imp.problem, create_pull_request.problem().as_deref());
    }

    /// Shows why the core or the code host refused the last create.
    fn show_problem(&self, create_pull_request: &CreatePullRequest) {
        let problem = create_pull_request.problem();
        show(&self.imp().problem, problem.as_deref());
        // Nothing has the focus on it: a screen reader says it now.
        if let Some(problem) = problem {
            self.announce(&problem, gtk::AccessibleAnnouncementPriority::High);
        }
    }

    /// Creates the pull request through the model, which closes the dialog once the core
    /// created it.
    fn create(&self) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[strong(rename_to = dialog)]
            self,
            async move {
                if let Some(done) = model.confirm_create_pull_request().await {
                    dialog.emit_by_name::<()>("created", &[&done]);
                }
            }
        ));
    }
}
