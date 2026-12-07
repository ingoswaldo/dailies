//! [`AddProject`]: the Add project dialog, as the macOS one: the chosen git repository, its
//! name, the stack preset and default session mode of the `.dailies.toml` draft, and the
//! main checkout URL. Every change previews again through the core, which checks the folder
//! and the name and builds the draft and the effective config; the dialog shows what it
//! returns, and its refusals. Nothing is stored or written until the user adds the project.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use dailies_core::api::ProjectChoices;
use dailies_core::view_models::{AddedProjectView, ProjectPreviewView};
use glib::prelude::*;
use glib::subclass::prelude::*;
use tracing::warn;

use crate::core::CoreApi;
use crate::home::tilde;

/// How long typing pauses before the core previews again.
const DEBOUNCE: Duration = Duration::from_millis(250);

/// The session mode a new project's sessions default to, until the user picks another.
const DEFAULT_MODE: &str = "worktree";

/// What the dialog shows of the core's project preview.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesProjectPreviewContents", nullable)]
pub struct ProjectPreview {
    /// Why the folder can't be added: not a git repository, inside another one, already a
    /// project. When set, nothing else is.
    pub folder_problem: Option<String>,
    /// Why the name the user typed can't be used: not a valid name, or taken.
    pub name_problem: Option<String>,
    /// What the folder showed: its stack, database, processes and dependencies.
    pub findings: Vec<PreviewFinding>,
    /// The repository's `.dailies.toml`, or the draft adding writes.
    pub config_file: Option<PreviewConfigFile>,
    /// The effective config as `dailies config show` prints it.
    pub effective_config: Option<String>,
    /// Why the config is invalid or unreadable.
    pub config_problem: Option<String>,
}

impl ProjectPreview {
    /// What the dialog shows of `preview`, asked with the stack preset `stack`.
    fn of(preview: &ProjectPreviewView, stack: Option<&str>) -> Self {
        Self {
            folder_problem: preview.folder_problem.clone(),
            name_problem: preview.name_problem.clone(),
            findings: preview
                .findings
                .iter()
                .map(|finding| PreviewFinding {
                    label: finding.label.clone(),
                    evidence: finding.evidence.clone(),
                })
                .collect(),
            config_file: preview
                .config_file
                .as_ref()
                .map(|file| PreviewConfigFile::of(file, stack)),
            effective_config: preview.effective_config.clone(),
            config_problem: preview.config_problem.clone(),
        }
    }

    /// Whether the core refuses the folder, the name or the config, so it can't be added.
    pub fn is_refused(&self) -> bool {
        self.folder_problem.is_some()
            || self.name_problem.is_some()
            || self.config_problem.is_some()
    }
}

/// One thing the folder showed, and the evidence for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewFinding {
    /// Such as `Laravel 13` or `MySQL on Sail`.
    pub label: String,
    /// What showed it, such as `.env DB_HOST=mysql → 127.0.0.1:3306`.
    pub evidence: String,
}

/// The `.dailies.toml` the preview shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewConfigFile {
    /// `.dailies.toml · draft`, or `.dailies.toml · existing, read-only`.
    pub heading: String,
    /// The file, or why there is none to write.
    pub text: String,
    /// What happens to the file, and where personal overrides go.
    pub note: String,
    /// The repository has it, so the stack preset and default mode aren't used.
    pub is_existing: bool,
}

impl PreviewConfigFile {
    fn of(file: &dailies_core::view_models::ConfigFileView, stack: Option<&str>) -> Self {
        const OVERRIDES: &str =
            "Commit it to share the setup; personal overrides go in .dailies.local.toml.";
        if file.is_existing {
            return Self {
                heading: ".dailies.toml · existing, read-only".to_owned(),
                text: file.text.clone(),
                note: "Dailies never changes this file. Edit it in your editor.".to_owned(),
                is_existing: true,
            };
        }
        let heading = ".dailies.toml · draft".to_owned();
        if !file.is_written() {
            return Self {
                heading,
                text: "Nothing differs from the defaults, so Dailies writes no file.".to_owned(),
                note: "Personal overrides go in .dailies.local.toml.".to_owned(),
                is_existing: false,
            };
        }
        let preset = stack
            .map(|stack| format!("The {stack} preset supplies the rest. "))
            .unwrap_or_default();
        Self {
            heading,
            text: file.text.clone(),
            note: format!("Dailies writes it when you add the project. {preset}{OVERRIDES}"),
            is_existing: false,
        }
    }
}

/// A project the user just added, and what to tell them.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesProjectAdded")]
pub struct ProjectAdded {
    pub name: String,
    /// Such as `Added the project shop`.
    pub message: String,
    /// Shown once when Dailies wrote a `.dailies.toml` that isn't committed: new worktree
    /// sessions won't read it until it is.
    pub note: Option<String>,
}

impl ProjectAdded {
    pub(crate) fn of(added: &AddedProjectView) -> Self {
        let name = added.project.name.clone();
        let message = if added.written_file.is_some() {
            format!("Added the project {name} and wrote its .dailies.toml")
        } else {
            format!("Added the project {name}")
        };
        Self {
            note: added.written_file.as_ref().and(added.note.clone()),
            name,
            message,
        }
    }
}

mod imp {
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;
    use std::rc::Rc;

    use glib::prelude::*;
    use glib::subclass::prelude::*;

    use super::ProjectPreview;
    use crate::core::CoreApi;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::AddProject)]
    pub struct AddProject {
        /// The repository folder, `~` for the home folder.
        #[property(get)]
        pub(super) folder: RefCell<String>,
        pub(super) path: RefCell<PathBuf>,
        /// The project's name: the core's suggestion until the user types one.
        #[property(get, set = Self::edit_name)]
        pub(super) name: RefCell<String>,
        pub(super) is_name_edited: Cell<bool>,
        /// The stack preset of the draft: `laravel`, or `None`. The core's suggestion
        /// until the user picks one.
        #[property(get, set = Self::pick_stack, nullable)]
        pub(super) stack: RefCell<Option<String>>,
        pub(super) is_stack_picked: Cell<bool>,
        /// The default session mode of the draft: `worktree` or `single`.
        #[property(get, set = Self::pick_mode)]
        pub(super) mode: RefCell<String>,
        /// Where the user's own setup serves the main checkout; optional.
        #[property(get, set = Self::edit_url)]
        pub(super) url: RefCell<String>,
        /// What the core's last preview of the form showed; `None` until it answered.
        #[property(get, nullable)]
        pub(super) preview: RefCell<Option<ProjectPreview>>,
        /// Why the core refused to add the project, or couldn't preview it.
        #[property(get, nullable)]
        pub(super) problem: RefCell<Option<String>>,
        /// The core is previewing the form.
        #[property(get)]
        pub(super) is_previewing: Cell<bool>,
        /// The core is adding the project.
        #[property(get)]
        pub(super) is_adding: Cell<bool>,
        /// The preview is of what the form shows now, and the core refuses none of it.
        #[property(get)]
        pub(super) can_add: Cell<bool>,
        /// The repository has its own `.dailies.toml`, so the stack preset and default mode
        /// aren't used.
        #[property(get)]
        pub(super) uses_existing_file: Cell<bool>,
        /// Counts the form's changes, so a preview of an older form is dropped.
        pub(super) generation: Cell<u64>,
        /// The change the shown preview is of.
        pub(super) previewed: Cell<Option<u64>>,
        pub(super) core: RefCell<Option<Rc<dyn CoreApi>>>,
    }

    impl std::fmt::Debug for AddProject {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("AddProject")
                .field("path", &self.path.borrow())
                .field("name", &self.name.borrow())
                .field("stack", &self.stack.borrow())
                .field("mode", &self.mode.borrow())
                .field("preview", &self.preview.borrow())
                .field("problem", &self.problem.borrow())
                .finish_non_exhaustive()
        }
    }

    impl AddProject {
        fn edit_name(&self, name: String) {
            if *self.name.borrow() == name {
                return;
            }
            self.name.replace(name);
            self.is_name_edited.set(true);
            self.obj().form_changed();
        }

        fn pick_stack(&self, stack: Option<String>) {
            if *self.stack.borrow() == stack {
                return;
            }
            self.stack.replace(stack);
            self.is_stack_picked.set(true);
            self.obj().form_changed();
        }

        fn pick_mode(&self, mode: String) {
            if *self.mode.borrow() == mode {
                return;
            }
            self.mode.replace(mode);
            self.obj().form_changed();
        }

        /// The URL isn't part of the preview: only the core's refusal of it goes.
        fn edit_url(&self, url: String) {
            if *self.url.borrow() == url {
                return;
            }
            self.url.replace(url);
            self.obj().set_problem(None);
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AddProject {
        const NAME: &'static str = "DailiesAddProject";
        type Type = super::AddProject;
    }

    #[glib::derived_properties]
    impl ObjectImpl for AddProject {}
}

glib::wrapper! {
    /// The Add project dialog, while it is open.
    pub struct AddProject(ObjectSubclass<imp::AddProject>);
}

impl AddProject {
    /// The dialog for the folder at `folder`, previewed through `core`.
    pub(crate) fn new(core: Rc<dyn CoreApi>, folder: &Path) -> Self {
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        imp.core.replace(Some(core));
        imp.mode.replace(DEFAULT_MODE.to_owned());
        dialog.show_folder(folder);
        dialog
    }

    /// Shows the folder at `folder` instead, as choosing another does: the core suggests
    /// its stack preset again, and its name unless the user typed one.
    pub fn set_folder(&self, folder: &Path) {
        if *self.imp().path.borrow() == folder {
            return;
        }
        self.show_folder(folder);
        self.imp().is_stack_picked.set(false);
        self.form_changed();
    }

    fn show_folder(&self, folder: &Path) {
        let imp = self.imp();
        imp.path.replace(folder.to_owned());
        imp.folder.replace(tilde(folder, &glib::home_dir()));
        self.notify_folder();
    }

    /// Previews the form through the core now, and shows what it returns, unless the form
    /// changed meanwhile: that change previews again. With the core's stack preset
    /// suggestion the user didn't override, previews again with it.
    pub async fn refresh_preview(&self) {
        let imp = self.imp();
        let core = imp.core.borrow().clone();
        let Some(core) = core else { return };
        loop {
            let generation = imp.generation.get();
            let path = imp.path.borrow().clone();
            self.set_previewing(true);
            let result = core.preview_project(&path, self.preview_choices()).await;
            self.set_previewing(false);
            if imp.generation.get() != generation {
                return;
            }
            let preview = match result {
                Ok(preview) => preview,
                Err(error) => {
                    warn!(%error, "could not preview the folder");
                    imp.preview.replace(None);
                    imp.previewed.set(None);
                    self.notify_preview();
                    self.set_problem(Some(error.to_string()));
                    self.update();
                    return;
                }
            };
            if !imp.is_name_edited.get() {
                let name = preview.suggested_name.clone().unwrap_or_default();
                if imp.name.replace(name.clone()) != name {
                    self.notify_name();
                }
            }
            let suggested = preview.suggested_stack.clone();
            if !imp.is_stack_picked.get()
                && preview.folder_problem.is_none()
                && *imp.stack.borrow() != suggested
            {
                imp.stack.replace(suggested);
                self.notify_stack();
                imp.generation.set(generation + 1);
                continue;
            }
            let shown = ProjectPreview::of(&preview, imp.stack.borrow().as_deref());
            imp.preview.replace(Some(shown));
            imp.previewed.set(Some(generation));
            self.notify_preview();
            self.set_problem(None);
            self.update();
            return;
        }
    }

    /// The form changed: the shown preview and refusal are of the old one, and the core
    /// previews the new one once typing pauses.
    fn form_changed(&self) {
        let imp = self.imp();
        imp.generation.set(imp.generation.get() + 1);
        self.set_problem(None);
        self.update();
        let generation = imp.generation.get();
        let dialog = self.downgrade();
        glib::spawn_future_local(async move {
            glib::timeout_future(DEBOUNCE).await;
            let Some(dialog) = dialog.upgrade() else {
                return;
            };
            if dialog.imp().generation.get() == generation {
                dialog.refresh_preview().await;
            }
        });
    }

    /// The choices the preview depends on: the name only once the user typed one.
    fn preview_choices(&self) -> ProjectChoices {
        let imp = self.imp();
        ProjectChoices {
            name: imp.is_name_edited.get().then(|| imp.name.borrow().clone()),
            stack: imp.stack.borrow().clone(),
            default_mode: Some(imp.mode.borrow().clone()),
            url: None,
        }
    }

    /// Starts adding: the folder and every choice the form shows, the URL only when given.
    pub(crate) fn start_adding(&self) -> (PathBuf, ProjectChoices) {
        let imp = self.imp();
        let url = imp.url.borrow().trim().to_owned();
        let choices = ProjectChoices {
            url: (!url.is_empty()).then_some(url),
            ..self.preview_choices()
        };
        self.set_adding(true);
        (imp.path.borrow().clone(), choices)
    }

    /// Adding is over: refused with `problem`, or done.
    pub(crate) fn finish_adding(&self, problem: Option<String>) {
        self.set_adding(false);
        self.set_problem(problem);
    }

    fn set_adding(&self, is_adding: bool) {
        if self.imp().is_adding.replace(is_adding) != is_adding {
            self.notify_is_adding();
        }
        self.update();
    }

    fn set_previewing(&self, is_previewing: bool) {
        if self.imp().is_previewing.replace(is_previewing) != is_previewing {
            self.notify_is_previewing();
        }
    }

    fn set_problem(&self, problem: Option<String>) {
        if *self.imp().problem.borrow() != problem {
            self.imp().problem.replace(problem);
            self.notify_problem();
        }
    }

    /// Sets what follows from the preview and the form.
    fn update(&self) {
        let imp = self.imp();
        let (can_add, uses_existing_file) = {
            let preview = imp.preview.borrow();
            let is_current = imp.previewed.get() == Some(imp.generation.get());
            let can_add = preview
                .as_ref()
                .is_some_and(|preview| !preview.is_refused())
                && is_current
                && !imp.is_adding.get();
            let uses_existing_file = preview
                .as_ref()
                .and_then(|preview| preview.config_file.as_ref())
                .is_some_and(|file| file.is_existing);
            (can_add, uses_existing_file)
        };
        if imp.can_add.replace(can_add) != can_add {
            self.notify_can_add();
        }
        if imp.uses_existing_file.replace(uses_existing_file) != uses_existing_file {
            self.notify_uses_existing_file();
        }
    }
}
