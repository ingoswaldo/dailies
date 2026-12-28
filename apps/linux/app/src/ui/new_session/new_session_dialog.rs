//! New session: the model's [`NewSession`], its fields bound to it and the core's session
//! preview and refusals shown as it reports them. Creating goes through the model; once the
//! core created the session, the dialog emits `created` for the window to say so.

use std::sync::LazyLock;

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{HostModel, NewSession, SessionCreated, SessionPreview};
use glib::subclass::Signal;
use gtk::glib;

use crate::ui::shared::text::{describe, show};

/// A worktree session's database modes, in the order the database row lists them.
const DATABASES: [&str; 3] = ["shared", "clone", "empty"];

/// The agent row's choice for a worktree session without an agent.
const NO_AGENT: &str = "No agent";

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};

    use adw::prelude::*;
    use adw::subclass::prelude::*;
    use dailies_linux_model::{HostModel, NewSession};
    use gtk::glib;

    use super::{LazyLock, SessionCreated, Signal};

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/new_session/new_session_dialog.ui")]
    pub struct NewSessionDialog {
        #[template_child]
        pub(super) create_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) previewing: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) project_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub(super) worktree_check: TemplateChild<gtk::CheckButton>,
        #[template_child]
        pub(super) single_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) single_check: TemplateChild<gtk::CheckButton>,
        #[template_child]
        pub(super) worktree_fields: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) branch_row: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub(super) base_branch_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub(super) database_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub(super) branch_check: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) base_branch_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) database_description: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) database_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) config_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) config_warning: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) config_warning_text: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) accept_config: TemplateChild<gtk::CheckButton>,
        #[template_child]
        pub(super) single_fields: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) works_in: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) single_warning: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) single_warning_text: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) acknowledge: TemplateChild<gtk::CheckButton>,
        #[template_child]
        pub(super) agent_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub(super) agent_hint: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) agent_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) prompt_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) prompt: TemplateChild<gtk::TextView>,
        #[template_child]
        pub(super) flow_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) flow: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) session_url: TemplateChild<gtk::Label>,
        pub(super) model: OnceCell<HostModel>,
        pub(super) new_session: OnceCell<NewSession>,
        /// The base branch row lists these branches, in order.
        pub(super) base_branches: RefCell<Vec<String>>,
        /// The agent row lists these agents' keys, in order; `None` for no agent.
        pub(super) agents: RefCell<Vec<Option<String>>>,
        /// A row is being set from the model, so its change isn't the user's pick.
        pub(super) is_syncing: Cell<bool>,
        pub(super) is_closed: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for NewSessionDialog {
        const NAME: &'static str = "DailiesNewSessionDialog";
        type Type = super::NewSessionDialog;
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
    impl NewSessionDialog {
        #[template_callback]
        fn cancel(&self) {
            self.obj().close();
        }

        #[template_callback]
        fn create(&self) {
            self.obj().create();
        }
    }

    impl ObjectImpl for NewSessionDialog {
        fn signals() -> &'static [Signal] {
            static SIGNALS: LazyLock<Vec<Signal>> = LazyLock::new(|| {
                // The core created the session.
                vec![
                    Signal::builder("created")
                        .param_types([SessionCreated::static_type()])
                        .build(),
                ]
            });
            SIGNALS.as_ref()
        }
    }

    impl WidgetImpl for NewSessionDialog {}

    impl AdwDialogImpl for NewSessionDialog {
        /// Closed by Escape or Cancel: the model closes New session, which creates nothing.
        fn closed(&self) {
            self.parent_closed();
            self.is_closed.set(true);
            let (Some(model), Some(new_session)) = (self.model.get(), self.new_session.get())
            else {
                return;
            };
            if model.new_session().as_ref() == Some(new_session) {
                model.close_dialog();
            }
        }
    }
}

glib::wrapper! {
    pub struct NewSessionDialog(ObjectSubclass<imp::NewSessionDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl NewSessionDialog {
    /// The dialog showing `new_session`, which `model` creates.
    pub fn new(model: &HostModel, new_session: &NewSession) -> Self {
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        imp.model.set(model.clone()).expect("set once");
        imp.new_session.set(new_session.clone()).expect("set once");
        dialog.list_projects(new_session);
        dialog.bind(new_session);
        dialog
    }

    /// Closes the dialog, as the model did, unless the user closed it already.
    pub fn dismiss(&self) {
        if !self.imp().is_closed.get() {
            self.force_close();
        }
    }

    /// Calls `handler` with the session once the core created it.
    pub fn connect_created<F: Fn(&Self, &SessionCreated) + 'static>(
        &self,
        handler: F,
    ) -> glib::SignalHandlerId {
        self.connect_closure(
            "created",
            false,
            glib::closure_local!(move |dialog: &Self, created: &SessionCreated| {
                handler(dialog, created);
            }),
        )
    }

    /// Lists the projects in the project row, the one chosen selected; picking another
    /// previews a session of it.
    fn list_projects(&self, new_session: &NewSession) {
        let imp = self.imp();
        let projects = new_session.projects();
        let labels: Vec<&str> = projects
            .iter()
            .map(|project| project.label.as_str())
            .collect();
        imp.project_row
            .set_model(Some(&gtk::StringList::new(&labels)));
        let chosen = new_session.project();
        if let Some(index) = projects.iter().position(|project| project.name == chosen) {
            self.syncing(|| imp.project_row.set_selected(position(index)));
        }
        imp.project_row.connect_selected_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            #[weak]
            new_session,
            move |row| {
                if dialog.imp().is_syncing.get() {
                    return;
                }
                let picked = usize::try_from(row.selected())
                    .ok()
                    .and_then(|index| projects.get(index));
                if let Some(project) = picked {
                    new_session.set_project(project.name.as_str());
                }
            }
        ));
    }

    /// Binds the fields to `new_session`, and the rest to what it shows. Both live as long
    /// as the dialog, so the bindings need no unbinding.
    fn bind(&self, new_session: &NewSession) {
        let imp = self.imp();
        new_session
            .bind_property("branch", &*imp.branch_row, "text")
            .bidirectional()
            .sync_create()
            .build();
        new_session
            .bind_property("prompt", &imp.prompt.buffer(), "text")
            .bidirectional()
            .sync_create()
            .build();
        new_session
            .bind_property("acknowledges-active", &*imp.acknowledge, "active")
            .bidirectional()
            .sync_create()
            .build();
        new_session
            .bind_property("accepts-config", &*imp.accept_config, "active")
            .bidirectional()
            .sync_create()
            .build();
        new_session
            .bind_property("database", &*imp.database_row, "selected")
            .transform_to(|_, database: Option<String>| {
                let index = DATABASES
                    .iter()
                    .position(|known| Some(*known) == database.as_deref())?;
                u32::try_from(index).ok()
            })
            .transform_from(|_, selected: u32| {
                let database = DATABASES.get(usize::try_from(selected).ok()?)?;
                Some(Some((*database).to_owned()))
            })
            .bidirectional()
            .sync_create()
            .build();
        new_session
            .bind_property("can-create", &*imp.create_button, "sensitive")
            .sync_create()
            .build();
        new_session
            .bind_property("is-creating", self, "can-close")
            .invert_boolean()
            .sync_create()
            .build();
        for property in ["visible", "spinning"] {
            new_session
                .bind_property("is-previewing", &*imp.previewing, property)
                .sync_create()
                .build();
        }
        new_session
            .bind_property("agent", &*imp.prompt_section, "visible")
            .transform_to(|_, agent: Option<String>| Some(agent.is_some()))
            .sync_create()
            .build();
        self.follow_picks(new_session);
        new_session.connect_problem_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |new_session| {
                let problem = new_session.problem();
                show(&dialog.imp().problem, problem.as_deref());
                // Nothing has the focus on it: a screen reader says it now.
                if let Some(problem) = problem {
                    dialog.announce(&problem, gtk::AccessibleAnnouncementPriority::High);
                }
            }
        ));
        new_session.connect_preview_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |new_session| dialog.show_preview(new_session)
        ));
        show(&imp.problem, new_session.problem().as_deref());
        self.show_mode(new_session);
        self.show_preview(new_session);
    }

    /// Follows the rows the user picks from (the mode, the base branch and the agent) both
    /// ways: the user's pick goes to the model, and the model's choice selects its row.
    fn follow_picks(&self, new_session: &NewSession) {
        let imp = self.imp();
        for (check, mode) in [
            (&*imp.worktree_check, "worktree"),
            (&*imp.single_check, "single"),
        ] {
            check.connect_toggled(glib::clone!(
                #[weak(rename_to = dialog)]
                self,
                #[weak]
                new_session,
                move |check| {
                    if check.is_active() && !dialog.imp().is_syncing.get() {
                        new_session.set_mode(mode);
                    }
                }
            ));
        }
        new_session.connect_mode_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |new_session| dialog.show_mode(new_session)
        ));
        imp.base_branch_row.connect_selected_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            #[weak]
            new_session,
            move |row| {
                let imp = dialog.imp();
                if imp.is_syncing.get() {
                    return;
                }
                let picked = usize::try_from(row.selected())
                    .ok()
                    .and_then(|index| imp.base_branches.borrow().get(index).cloned());
                if picked.is_some() {
                    new_session.set_base_branch(picked);
                }
            }
        ));
        new_session.connect_base_branch_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |new_session| dialog.select_base_branch(new_session)
        ));
        imp.agent_row.connect_selected_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            #[weak]
            new_session,
            move |row| {
                let imp = dialog.imp();
                if imp.is_syncing.get() {
                    return;
                }
                let picked = usize::try_from(row.selected())
                    .ok()
                    .and_then(|index| imp.agents.borrow().get(index).cloned());
                if let Some(agent) = picked {
                    new_session.set_agent(agent);
                }
            }
        ));
        new_session.connect_agent_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |new_session| dialog.select_agent(new_session)
        ));
    }

    /// Shows the fields of the mode chosen: a worktree session's or a single session's.
    fn show_mode(&self, new_session: &NewSession) {
        let imp = self.imp();
        let is_worktree = new_session.is_worktree();
        self.syncing(|| {
            let check = if is_worktree {
                &imp.worktree_check
            } else {
                &imp.single_check
            };
            check.set_active(true);
        });
        // The branch field is about to hide: the keyboard focus stays on the mode chosen,
        // such as when the project's default mode is single.
        if !is_worktree
            && imp
                .branch_row
                .state_flags()
                .contains(gtk::StateFlags::FOCUS_WITHIN)
        {
            imp.single_check.grab_focus();
        }
        imp.worktree_fields.set_visible(is_worktree);
        imp.single_fields.set_visible(!is_worktree);
    }

    /// Shows the core's preview: the base branches and agents it lists, what it says of
    /// the branch, the database and the agent, and what happens once the session is
    /// created.
    fn show_preview(&self, new_session: &NewSession) {
        let imp = self.imp();
        let Some(preview) = new_session.preview() else {
            imp.flow_section.set_visible(false);
            return;
        };
        self.list_base_branches(&preview, new_session);
        self.list_agents(&preview, new_session);
        let check = preview.branch_check.as_ref();
        show(&imp.branch_check, check.map(|check| check.message.as_str()));
        if check.is_some_and(|check| check.is_problem) {
            imp.branch_check.add_css_class("error");
            imp.branch_row.add_css_class("error");
        } else {
            imp.branch_check.remove_css_class("error");
            imp.branch_row.remove_css_class("error");
        }
        describe(&*imp.branch_row, check.map(|check| check.message.as_str()));
        show(
            &imp.base_branch_problem,
            preview.base_branch_problem.as_deref(),
        );
        describe(
            &*imp.base_branch_row,
            preview.base_branch_problem.as_deref(),
        );
        imp.database_row.set_visible(preview.database.is_some());
        let database = preview
            .database
            .as_ref()
            .map(|database| format!("{} {}", database.description, database.default_note));
        show(&imp.database_description, database.as_deref());
        show(&imp.database_problem, preview.database_problem.as_deref());
        show(&imp.config_problem, preview.config_problem.as_deref());
        imp.config_warning
            .set_visible(preview.config_warning.is_some());
        imp.config_warning_text
            .set_label(preview.config_warning.as_deref().unwrap_or_default());
        imp.single_row.set_subtitle(&preview.single_mode_hint);
        imp.works_in.set_label(&preview.works_in);
        imp.single_warning
            .set_visible(preview.single_warning.is_some());
        imp.single_warning_text
            .set_label(preview.single_warning.as_deref().unwrap_or_default());
        imp.agent_hint.set_label(&preview.agent_hint);
        show(&imp.agent_problem, preview.agent_problem.as_deref());
        describe(&*imp.agent_row, preview.agent_problem.as_deref());
        imp.flow.set_label(&preview.flow);
        show(&imp.session_url, preview.session_url.as_deref());
        imp.flow_section.set_visible(true);
    }

    /// Lists the base branches the preview has, unless they are listed already.
    fn list_base_branches(&self, preview: &SessionPreview, new_session: &NewSession) {
        let imp = self.imp();
        let names: Vec<String> = preview
            .base_branches
            .iter()
            .map(|base| base.name.clone())
            .collect();
        if *imp.base_branches.borrow() != names {
            let labels: Vec<&str> = preview
                .base_branches
                .iter()
                .map(|base| base.label.as_str())
                .collect();
            imp.base_branches.replace(names);
            self.syncing(|| {
                imp.base_branch_row
                    .set_model(Some(&gtk::StringList::new(&labels)));
            });
        }
        self.select_base_branch(new_session);
    }

    /// Selects the base branch the model has.
    fn select_base_branch(&self, new_session: &NewSession) {
        let imp = self.imp();
        let base_branch = new_session.base_branch();
        let index = imp
            .base_branches
            .borrow()
            .iter()
            .position(|name| Some(name) == base_branch.as_ref());
        let selected = index.map_or(gtk::INVALID_LIST_POSITION, position);
        self.syncing(|| imp.base_branch_row.set_selected(selected));
    }

    /// Lists the agents detected, and No agent for a worktree session, unless they are
    /// listed already.
    fn list_agents(&self, preview: &SessionPreview, new_session: &NewSession) {
        let imp = self.imp();
        let mut keys: Vec<Option<String>> = preview
            .agents
            .iter()
            .map(|agent| Some(agent.key.clone()))
            .collect();
        let mut labels: Vec<&str> = preview
            .agents
            .iter()
            .map(|agent| agent.name.as_str())
            .collect();
        if preview.allows_no_agent {
            keys.push(None);
            labels.push(NO_AGENT);
        }
        if *imp.agents.borrow() != keys {
            imp.agents.replace(keys);
            self.syncing(|| {
                imp.agent_row
                    .set_model(Some(&gtk::StringList::new(&labels)));
            });
        }
        imp.agent_row.set_sensitive(!labels.is_empty());
        self.select_agent(new_session);
    }

    /// Selects the agent the model has.
    fn select_agent(&self, new_session: &NewSession) {
        let imp = self.imp();
        let agent = new_session.agent();
        let index = imp.agents.borrow().iter().position(|key| *key == agent);
        let selected = index.map_or(gtk::INVALID_LIST_POSITION, position);
        self.syncing(|| imp.agent_row.set_selected(selected));
    }

    /// Runs `change`, which sets a row from the model, so the row doesn't pick it again.
    fn syncing(&self, change: impl FnOnce()) {
        let imp = self.imp();
        let was_syncing = imp.is_syncing.replace(true);
        change();
        imp.is_syncing.set(was_syncing);
    }

    /// Creates the session; the model closes the dialog once the core did.
    fn create(&self) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[strong(rename_to = dialog)]
            self,
            async move {
                if let Some(created) = model.confirm_new_session().await {
                    dialog.emit_by_name::<()>("created", &[&created]);
                }
            }
        ));
    }
}

/// A list position, from an index that came from a list.
fn position(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(gtk::INVALID_LIST_POSITION)
}
