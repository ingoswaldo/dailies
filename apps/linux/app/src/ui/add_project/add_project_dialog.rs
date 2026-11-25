//! Add project: the model's [`AddProject`], its fields bound both ways and the core's
//! project preview and refusals shown as it reports them. Adding goes through the model;
//! once the core added the project, the dialog emits `added` for the window to say so.

use std::sync::LazyLock;

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{AddProject, HostModel, ProjectAdded};
use glib::subclass::Signal;
use gtk::glib;

use super::choose_folder;

/// The stack presets, in the order the stack row lists them: Laravel, then none.
const STACKS: [Option<&str>; 2] = [Some("laravel"), None];

/// The default session modes, in the order the mode row lists them.
const MODES: [&str; 2] = ["worktree", "single"];

mod imp {
    use std::cell::{Cell, OnceCell};

    use adw::prelude::*;
    use adw::subclass::prelude::*;
    use dailies_linux_model::{AddProject, HostModel};
    use gtk::glib;

    use super::{LazyLock, ProjectAdded, Signal};
    use crate::ui::add_project::ProjectPreview;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/add_project/add_project_dialog.ui")]
    pub struct AddProjectDialog {
        #[template_child]
        pub(super) add_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) previewing: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) folder_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) choose_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) name_row: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub(super) stack_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub(super) mode_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub(super) url_row: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub(super) folder_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) name_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) existing_file: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) preview: TemplateChild<ProjectPreview>,
        pub(super) model: OnceCell<HostModel>,
        pub(super) add_project: OnceCell<AddProject>,
        pub(super) is_closed: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AddProjectDialog {
        const NAME: &'static str = "DailiesAddProjectDialog";
        type Type = super::AddProjectDialog;
        type ParentType = adw::Dialog;

        fn class_init(klass: &mut Self::Class) {
            ProjectPreview::ensure_type();
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[gtk::template_callbacks]
    impl AddProjectDialog {
        #[template_callback]
        fn cancel(&self) {
            self.obj().close();
        }

        #[template_callback]
        fn add(&self) {
            self.obj().add();
        }

        #[template_callback]
        fn choose_folder(&self) {
            self.obj().choose_folder();
        }
    }

    impl ObjectImpl for AddProjectDialog {
        fn signals() -> &'static [Signal] {
            static SIGNALS: LazyLock<Vec<Signal>> = LazyLock::new(|| {
                // The core added the project.
                vec![
                    Signal::builder("added")
                        .param_types([ProjectAdded::static_type()])
                        .build(),
                ]
            });
            SIGNALS.as_ref()
        }
    }

    impl WidgetImpl for AddProjectDialog {}

    impl AdwDialogImpl for AddProjectDialog {
        /// Closed by Escape or Cancel: the model closes Add project, which writes nothing.
        fn closed(&self) {
            self.parent_closed();
            self.is_closed.set(true);
            let (Some(model), Some(add_project)) = (self.model.get(), self.add_project.get())
            else {
                return;
            };
            if model.add_project().as_ref() == Some(add_project) {
                model.close_dialog();
            }
        }
    }
}

glib::wrapper! {
    pub struct AddProjectDialog(ObjectSubclass<imp::AddProjectDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl AddProjectDialog {
    /// The dialog showing `add_project`, which `model` adds.
    pub fn new(model: &HostModel, add_project: &AddProject) -> Self {
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        imp.model.set(model.clone()).expect("set once");
        imp.add_project.set(add_project.clone()).expect("set once");
        dialog.bind(add_project);
        dialog
    }

    /// Closes the dialog, as the model did, unless the user closed it already.
    pub fn dismiss(&self) {
        if !self.imp().is_closed.get() {
            self.force_close();
        }
    }

    /// Calls `handler` with the project once the core added it.
    pub fn connect_added<F: Fn(&Self, &ProjectAdded) + 'static>(
        &self,
        handler: F,
    ) -> glib::SignalHandlerId {
        self.connect_closure(
            "added",
            false,
            glib::closure_local!(move |dialog: &Self, added: &ProjectAdded| {
                handler(dialog, added);
            }),
        )
    }

    /// Binds the fields to `add_project` both ways, and the rest to what it shows. Both
    /// live as long as the dialog, so the bindings need no unbinding.
    fn bind(&self, add_project: &AddProject) {
        let imp = self.imp();
        add_project
            .bind_property("folder", &*imp.folder_row, "subtitle")
            .sync_create()
            .build();
        add_project
            .bind_property("name", &*imp.name_row, "text")
            .bidirectional()
            .sync_create()
            .build();
        add_project
            .bind_property("url", &*imp.url_row, "text")
            .bidirectional()
            .sync_create()
            .build();
        add_project
            .bind_property("stack", &*imp.stack_row, "selected")
            .transform_to(|_, stack: Option<String>| {
                let index = STACKS.iter().position(|known| *known == stack.as_deref());
                index.and_then(|index| u32::try_from(index).ok())
            })
            .transform_from(|_, selected: u32| {
                let stack = STACKS.get(usize::try_from(selected).ok()?)?;
                Some(stack.map(str::to_owned))
            })
            .bidirectional()
            .sync_create()
            .build();
        add_project
            .bind_property("mode", &*imp.mode_row, "selected")
            .transform_to(|_, mode: String| {
                let index = MODES.iter().position(|known| *known == mode)?;
                u32::try_from(index).ok()
            })
            .transform_from(|_, selected: u32| {
                let mode = MODES.get(usize::try_from(selected).ok()?)?;
                Some((*mode).to_owned())
            })
            .bidirectional()
            .sync_create()
            .build();
        for row in [
            imp.stack_row.upcast_ref::<gtk::Widget>(),
            imp.mode_row.upcast_ref(),
        ] {
            add_project
                .bind_property("uses-existing-file", row, "sensitive")
                .invert_boolean()
                .sync_create()
                .build();
        }
        add_project
            .bind_property("uses-existing-file", &*imp.existing_file, "visible")
            .sync_create()
            .build();
        add_project
            .bind_property("can-add", &*imp.add_button, "sensitive")
            .sync_create()
            .build();
        add_project
            .bind_property("is-adding", self, "can-close")
            .invert_boolean()
            .sync_create()
            .build();
        add_project
            .bind_property("is-adding", &*imp.choose_button, "sensitive")
            .invert_boolean()
            .sync_create()
            .build();
        for property in ["visible", "spinning"] {
            add_project
                .bind_property("is-previewing", &*imp.previewing, property)
                .sync_create()
                .build();
        }
        add_project.connect_problem_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |add_project| {
                let problem = add_project.problem();
                show(&dialog.imp().problem, problem.as_deref());
                // Nothing has the focus on it: a screen reader says it now.
                if let Some(problem) = problem {
                    dialog.announce(&problem, gtk::AccessibleAnnouncementPriority::High);
                }
            }
        ));
        add_project.connect_preview_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |add_project| dialog.show_preview(add_project)
        ));
        show(&imp.problem, add_project.problem().as_deref());
        self.show_preview(add_project);
    }

    /// Shows the core's preview: its refusals of the folder and the name under the
    /// fields, the rest below them.
    fn show_preview(&self, add_project: &AddProject) {
        let imp = self.imp();
        let preview = add_project.preview();
        let folder_problem = preview.as_ref().and_then(|p| p.folder_problem.clone());
        let name_problem = preview.as_ref().and_then(|p| p.name_problem.clone());
        show(&imp.folder_problem, folder_problem.as_deref());
        show(&imp.name_problem, name_problem.as_deref());
        describe(imp.folder_row.upcast_ref(), folder_problem.as_deref());
        describe(imp.name_row.upcast_ref(), name_problem.as_deref());
        if name_problem.is_some() {
            imp.name_row.add_css_class("error");
        } else {
            imp.name_row.remove_css_class("error");
        }
        imp.preview.show(preview.as_ref());
    }

    /// Adds the project; the model closes the dialog once the core did.
    fn add(&self) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[strong(rename_to = dialog)]
            self,
            async move {
                if let Some(added) = model.confirm_add_project().await {
                    dialog.emit_by_name::<()>("added", &[&added]);
                }
            }
        ));
    }

    /// Shows another folder the user chooses.
    fn choose_folder(&self) {
        let Some(add_project) = self.imp().add_project.get().cloned() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            async move {
                if let Some(folder) = choose_folder(&dialog).await {
                    add_project.set_folder(&folder);
                }
            }
        ));
    }
}

/// Shows `text` in `label`, or hides it.
fn show(label: &gtk::Label, text: Option<&str>) {
    label.set_label(text.unwrap_or_default());
    label.set_visible(text.is_some());
}

/// Gives `widget` `problem` as its accessible description, so a screen reader reads why
/// the core refused what it shows.
fn describe(widget: &gtk::Widget, problem: Option<&str>) {
    match problem {
        Some(problem) => {
            widget.update_property(&[gtk::accessible::Property::Description(problem)]);
        }
        None => widget.reset_property(gtk::AccessibleProperty::Description),
    }
}
