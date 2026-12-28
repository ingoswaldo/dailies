//! [`NewSession`]: the New session dialog, as the macOS one: the project, the mode, a
//! worktree session's branch, base branch and database, the agent and its first prompt.
//! Every change previews again through the core, which checks the branch, picks the
//! defaults, builds the session URL and describes the database; the dialog shows what it
//! returns. Nothing is created until the user creates the session.

use std::rc::Rc;
use std::time::Duration;

use dailies_core::api::SessionChoices;
use dailies_core::view_models::{
    BranchOutcomeView, ProjectOverviewView, SessionModeView, SessionPreviewView, SessionView,
};
use glib::prelude::*;
use glib::subclass::prelude::*;
use tracing::warn;

use crate::core::CoreApi;
use crate::home::{capitalised, tilde};

/// How long typing pauses before the core previews again.
const DEBOUNCE: Duration = Duration::from_millis(250);

/// `worktree` or `single`, as the core names them.
const WORKTREE: &str = "worktree";
const SINGLE: &str = "single";

/// A project the dialog can create a session of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectChoice {
    pub name: String,
    /// `shop — Laravel · ~/code/shop`.
    pub label: String,
    /// Where the user's own setup serves the main checkout, named for a single session.
    main_checkout_url: Option<String>,
}

impl ProjectChoice {
    fn of(project: &ProjectOverviewView) -> Self {
        let preset = project
            .preset
            .as_deref()
            .map(|preset| format!("{} \u{b7} ", capitalised(preset)))
            .unwrap_or_default();
        Self {
            name: project.name.clone(),
            label: format!(
                "{} \u{2014} {preset}{}",
                project.name,
                tilde(&project.main_checkout.path, &glib::home_dir())
            ),
            main_checkout_url: project.main_checkout.url.clone(),
        }
    }
}

/// What the dialog shows of the core's session preview.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesSessionPreviewContents", nullable)]
pub struct SessionPreview {
    /// The preview is of a worktree session, not a single one.
    pub is_worktree: bool,
    /// The repository's local branches, a worktree session's base branch among them.
    pub base_branches: Vec<BaseBranch>,
    /// Why there is no base branch.
    pub base_branch_problem: Option<String>,
    /// What creating does with the branch typed, once one is typed.
    pub branch_check: Option<BranchCheck>,
    /// A worktree session's database; `None` when the config gives sessions none.
    pub database: Option<DatabaseChoice>,
    /// Why the database mode chosen can't be used.
    pub database_problem: Option<String>,
    /// Why a worktree session's setup would fail for its config.
    pub config_problem: Option<String>,
    /// The branch's own `.dailies.toml` differs from the main checkout's: running its
    /// commands needs the user's consent.
    pub config_warning: Option<String>,
    /// The agents detected, which the session can have.
    pub agents: Vec<AgentChoice>,
    /// A worktree session can have no agent; a single session can't.
    pub allows_no_agent: bool,
    /// Why the agent chosen can't be the session's.
    pub agent_problem: Option<String>,
    /// What the agent field says under it.
    pub agent_hint: String,
    /// What the single session mode means for this project.
    pub single_mode_hint: String,
    /// Where a single session's agent works: `Works in ~/code/shop, on main.`
    pub works_in: String,
    /// The warning while another single session of the project is active: creating one
    /// more needs the user's acknowledgement.
    pub single_warning: Option<String>,
    /// What happens once the session is created.
    pub flow: String,
    /// The session URL the worktree session gets, and what to know about it.
    pub session_url: Option<String>,
    /// The core would refuse creating the session for none of the problems here.
    pub can_create: bool,
}

impl SessionPreview {
    /// What the dialog shows of `preview`, with the agent `agent` chosen, for a project
    /// whose main checkout is served at `main_checkout_url`, if anywhere.
    fn of(
        preview: &SessionPreviewView,
        agent: Option<&str>,
        main_checkout_url: Option<&str>,
    ) -> Self {
        let is_worktree = preview.mode == SessionModeView::Worktree;
        let agents: Vec<_> = preview
            .agents
            .iter()
            .filter(|agent| agent.found.is_some())
            .map(|agent| AgentChoice {
                key: agent.key.clone(),
                name: agent.name.clone(),
            })
            .collect();
        let agent_name = agent.and_then(|key| {
            preview
                .agents
                .iter()
                .find(|agent| agent.key == key)
                .map(|agent| agent.name.clone())
        });
        let main_checkout = tilde(&preview.main_checkout, &glib::home_dir());
        // A single session with no agent to pick says so in its hint, not as a problem.
        let agent_problem = if agents.is_empty() && !is_worktree {
            None
        } else {
            preview.agent_problem.clone()
        };
        let agent_hint = match (is_worktree, agent) {
            (false, _) if agents.is_empty() => {
                "No agent was found on this computer. Agents are set up in Settings \u{203a} Agents."
            }
            (false, _) => {
                "A single session always has an agent. It works in the main checkout, on its current branch."
            }
            (true, None) => {
                "No agent: a running copy of the branch, for example to try a teammate's work. You can start an agent later."
            }
            (true, Some(_)) => "Optional for a worktree session.",
        };
        Self {
            is_worktree,
            base_branches: preview
                .base_branches
                .iter()
                .map(|base| BaseBranch {
                    name: base.name.clone(),
                    label: if base.is_default {
                        format!("{} (default)", base.name)
                    } else {
                        base.name.clone()
                    },
                })
                .collect(),
            base_branch_problem: preview.base_branch_problem.clone(),
            branch_check: preview.branch.as_ref().map(|check| BranchCheck {
                message: check.message.clone(),
                is_problem: check.outcome == BranchOutcomeView::Problem,
            }),
            database: preview.database.as_ref().map(|database| DatabaseChoice {
                description: database.description.clone(),
                default_note: format!(
                    "Default: {}, from the {}",
                    database.default_mode, database.default_origin
                ),
            }),
            database_problem: preview.database_problem.clone(),
            config_problem: preview.config_problem.clone(),
            config_warning: preview.config_warning.clone(),
            allows_no_agent: is_worktree,
            agents,
            agent_problem,
            agent_hint: agent_hint.to_owned(),
            single_mode_hint: format!(
                "An agent in the main checkout {main_checkout}, on its current branch. No setup."
            ),
            works_in: format!(
                "Works in {main_checkout}, on {}.",
                preview.main_checkout_branch
            ),
            single_warning: preview.single_warning.clone(),
            flow: flow(
                is_worktree,
                agent_name.as_deref(),
                &main_checkout,
                main_checkout_url,
            ),
            session_url: is_worktree
                .then(|| session_url(preview, agent_name.is_some()))
                .flatten(),
            can_create: preview.can_create,
        }
    }
}

/// What happens once the session is created: a worktree session's setup, then its agent;
/// a single session's agent at once.
fn flow(
    is_worktree: bool,
    agent: Option<&str>,
    main_checkout: &str,
    main_checkout_url: Option<&str>,
) -> String {
    if is_worktree {
        let then = agent
            .map(|agent| format!(" \u{2192} {agent} starts once it's ready"))
            .unwrap_or_default();
        return format!(
            "Worktree and branch \u{2192} Environment: files, dependencies, database, \
             processes{then}"
        );
    }
    let stays = main_checkout_url.map_or_else(
        || "Dailies doesn't change the main checkout.".to_owned(),
        |url| format!("Your app stays at {url}; Dailies doesn't run or change it."),
    );
    format!(
        "{} starts in {main_checkout} right away, with no setup. {stays}",
        agent.unwrap_or("The agent")
    )
}

/// `Live at <session URL>`, and what follows it: a slug suffix, and that the agent waits
/// for the setup.
fn session_url(preview: &SessionPreviewView, has_agent: bool) -> Option<String> {
    let check = preview.branch.as_ref()?;
    let mut line = format!("Live at {}", check.session_url.as_ref()?);
    if check.is_slug_suffixed {
        line.push_str(" \u{b7} another session has this name, so a suffix is added");
    }
    if has_agent {
        line.push_str(" \u{b7} the agent never races dependency installs or the database clone");
    }
    Some(line)
}

/// A local branch a worktree session can start from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseBranch {
    pub name: String,
    /// Its name, and `(default)` after the default one.
    pub label: String,
}

/// How a new worktree session gets the branch typed, or why it can't.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchCheck {
    pub message: String,
    pub is_problem: bool,
}

/// A worktree session's database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseChoice {
    /// What setup does for the database in the mode chosen.
    pub description: String,
    /// `Default: clone, from the stack preset`.
    pub default_note: String,
}

/// An agent detected on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentChoice {
    pub key: String,
    pub name: String,
}

/// What creating sends the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Creation {
    Worktree {
        project: String,
        branch: String,
        choices: SessionChoices,
    },
    Single {
        project: String,
        agent: String,
        first_prompt: Option<String>,
        acknowledge_active: bool,
    },
}

/// A session the user just created, and what to tell them.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesSessionCreated")]
pub struct SessionCreated {
    /// `<project>/<slug>`.
    pub session: String,
    /// Such as `Created the session feat-cart; setting it up`.
    pub message: String,
}

impl SessionCreated {
    pub(crate) fn of(session: &SessionView) -> Self {
        let message = match session.mode {
            SessionModeView::Worktree => {
                format!("Created the session {}; setting it up", session.name)
            }
            SessionModeView::Single => format!("Created the session {}", session.name),
        };
        Self {
            session: session.reference(),
            message,
        }
    }
}

mod imp {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use glib::prelude::*;
    use glib::subclass::prelude::*;

    use super::{ProjectChoice, SessionPreview};
    use crate::core::CoreApi;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::NewSession)]
    pub struct NewSession {
        /// The projects it can create a session of, in the sidebar's order.
        pub(super) projects: RefCell<Vec<ProjectChoice>>,
        /// The project's name.
        #[property(get, set = Self::pick_project)]
        pub(super) project: RefCell<String>,
        /// `worktree` or `single`: the project's default mode until the user picks one.
        #[property(get, set = Self::pick_mode)]
        pub(super) mode: RefCell<String>,
        pub(super) is_mode_picked: Cell<bool>,
        /// A worktree session's branch: new, or an existing one such as a teammate's.
        #[property(get, set = Self::edit_branch)]
        pub(super) branch: RefCell<String>,
        /// A worktree session's base branch: the default until the user picks one.
        #[property(get, set = Self::pick_base_branch, nullable)]
        pub(super) base_branch: RefCell<Option<String>>,
        pub(super) is_base_branch_picked: Cell<bool>,
        /// A worktree session's database mode, `shared`, `clone` or `empty`: the config's
        /// until the user picks one; `None` when the config gives sessions no database.
        #[property(get, set = Self::pick_database, nullable)]
        pub(super) database: RefCell<Option<String>>,
        pub(super) is_database_picked: Cell<bool>,
        /// The agent's key, or `None` for no agent: the first one detected until the user
        /// picks one.
        #[property(get, set = Self::pick_agent, nullable)]
        pub(super) agent: RefCell<Option<String>>,
        pub(super) is_agent_picked: Cell<bool>,
        /// The agent's first prompt; optional.
        #[property(get, set)]
        pub(super) prompt: RefCell<String>,
        /// The user knows another single session of the project is active, and starts one
        /// anyway.
        #[property(get, set = Self::acknowledge_active)]
        pub(super) acknowledges_active: Cell<bool>,
        /// The user lets the branch's own `.dailies.toml` run. Another branch or base
        /// branch needs it again.
        #[property(get, set = Self::accept_config)]
        pub(super) accepts_config: Cell<bool>,
        /// What the core's last preview of the form showed; `None` until it answered.
        #[property(get, nullable)]
        pub(super) preview: RefCell<Option<SessionPreview>>,
        /// Why the core refused to create the session, or couldn't preview it.
        #[property(get, nullable)]
        pub(super) problem: RefCell<Option<String>>,
        /// The core is previewing the form.
        #[property(get)]
        pub(super) is_previewing: Cell<bool>,
        /// The core is creating the session.
        #[property(get)]
        pub(super) is_creating: Cell<bool>,
        /// The preview is of what the form shows now, the core refuses none of it, and a
        /// single session beside an active one is acknowledged, or a branch's own config
        /// accepted.
        #[property(get)]
        pub(super) can_create: Cell<bool>,
        /// Counts the form's changes, so a preview of an older form is dropped.
        pub(super) generation: Cell<u64>,
        /// The change the shown preview is of.
        pub(super) previewed: Cell<Option<u64>>,
        pub(super) core: RefCell<Option<Rc<dyn CoreApi>>>,
    }

    impl std::fmt::Debug for NewSession {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("NewSession")
                .field("project", &self.project.borrow())
                .field("mode", &self.mode.borrow())
                .field("branch", &self.branch.borrow())
                .field("base_branch", &self.base_branch.borrow())
                .field("database", &self.database.borrow())
                .field("agent", &self.agent.borrow())
                .field("preview", &self.preview.borrow())
                .field("problem", &self.problem.borrow())
                .finish_non_exhaustive()
        }
    }

    impl NewSession {
        /// Another project: its own defaults, and nothing picked for it yet.
        fn pick_project(&self, project: String) {
            if *self.project.borrow() == project {
                return;
            }
            self.project.replace(project);
            self.is_mode_picked.set(false);
            self.is_base_branch_picked.set(false);
            self.is_database_picked.set(false);
            self.is_agent_picked.set(false);
            self.obj().set_acknowledges_active(false);
            self.obj().set_accepts_config(false);
            self.obj().form_changed();
        }

        /// A single session always has an agent, so switching to one without an agent
        /// picks the first detected again.
        fn pick_mode(&self, mode: String) {
            if *self.mode.borrow() == mode {
                return;
            }
            self.is_mode_picked.set(true);
            if mode == super::SINGLE && self.agent.borrow().is_none() {
                self.is_agent_picked.set(false);
            }
            self.mode.replace(mode);
            self.obj().form_changed();
        }

        fn edit_branch(&self, branch: String) {
            if *self.branch.borrow() == branch {
                return;
            }
            self.branch.replace(branch);
            self.obj().set_accepts_config(false);
            self.obj().form_changed();
        }

        fn pick_base_branch(&self, base_branch: Option<String>) {
            if *self.base_branch.borrow() == base_branch {
                return;
            }
            self.is_base_branch_picked.set(true);
            self.base_branch.replace(base_branch);
            self.obj().set_accepts_config(false);
            self.obj().form_changed();
        }

        fn pick_database(&self, database: Option<String>) {
            if *self.database.borrow() == database {
                return;
            }
            self.is_database_picked.set(true);
            self.database.replace(database);
            self.obj().form_changed();
        }

        fn pick_agent(&self, agent: Option<String>) {
            if *self.agent.borrow() == agent {
                return;
            }
            self.is_agent_picked.set(true);
            self.agent.replace(agent);
            self.obj().form_changed();
        }

        fn acknowledge_active(&self, is_acknowledged: bool) {
            if self.acknowledges_active.replace(is_acknowledged) != is_acknowledged {
                self.obj().notify_acknowledges_active();
                self.obj().update();
            }
        }

        fn accept_config(&self, is_accepted: bool) {
            if self.accepts_config.replace(is_accepted) != is_accepted {
                self.obj().notify_accepts_config();
                self.obj().update();
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for NewSession {
        const NAME: &'static str = "DailiesNewSession";
        type Type = super::NewSession;
    }

    #[glib::derived_properties]
    impl ObjectImpl for NewSession {}
}

glib::wrapper! {
    /// The New session dialog, while it is open.
    pub struct NewSession(ObjectSubclass<imp::NewSession>);
}

impl NewSession {
    /// The dialog for a session of `project`, one of `projects`, previewed through `core`.
    pub(crate) fn new(
        core: Rc<dyn CoreApi>,
        projects: &[ProjectOverviewView],
        project: &str,
    ) -> Self {
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        imp.core.replace(Some(core));
        imp.projects
            .replace(projects.iter().map(ProjectChoice::of).collect());
        imp.project.replace(project.to_owned());
        imp.mode.replace(WORKTREE.to_owned());
        dialog
    }

    /// The projects it can create a session of.
    pub fn projects(&self) -> Vec<ProjectChoice> {
        self.imp().projects.borrow().clone()
    }

    /// Whether the form is for a worktree session, rather than a single one.
    pub fn is_worktree(&self) -> bool {
        *self.imp().mode.borrow() != SINGLE
    }

    /// Previews the form through the core now, and shows what it returns, unless the form
    /// changed meanwhile: that change previews again. Takes the core's defaults for what
    /// the user didn't pick, and the first agent detected until the user picks one.
    pub async fn refresh_preview(&self) {
        let imp = self.imp();
        let core = imp.core.borrow().clone();
        let Some(core) = core else { return };
        loop {
            let generation = imp.generation.get();
            let project = imp.project.borrow().clone();
            let branch = imp.branch.borrow().clone();
            let mode = imp.is_mode_picked.get().then(|| imp.mode.borrow().clone());
            self.set_previewing(true);
            let result = core
                .preview_session(&project, mode.as_deref(), &branch, self.preview_choices())
                .await;
            self.set_previewing(false);
            if imp.generation.get() != generation {
                return;
            }
            let preview = match result {
                Ok(preview) => preview,
                Err(error) => {
                    warn!(%error, "could not preview the session");
                    imp.preview.replace(None);
                    imp.previewed.set(None);
                    self.notify_preview();
                    self.set_problem(Some(error.to_string()));
                    self.update();
                    return;
                }
            };
            self.take_defaults(&preview);
            if !imp.is_agent_picked.get() {
                let first = preview
                    .agents
                    .iter()
                    .find(|agent| agent.found.is_some())
                    .map(|agent| agent.key.clone());
                if *imp.agent.borrow() != first {
                    imp.agent.replace(first);
                    self.notify_agent();
                    imp.generation.set(generation + 1);
                    continue;
                }
            }
            let url = self.main_checkout_url();
            let shown = SessionPreview::of(&preview, imp.agent.borrow().as_deref(), url.as_deref());
            imp.preview.replace(Some(shown));
            imp.previewed.set(Some(generation));
            self.notify_preview();
            self.set_problem(None);
            self.update();
            return;
        }
    }

    /// The mode, base branch and database the core previewed, where the user picked none.
    fn take_defaults(&self, preview: &SessionPreviewView) {
        let imp = self.imp();
        if !imp.is_mode_picked.get() {
            let mode = preview.mode.as_str().to_owned();
            if imp.mode.replace(mode.clone()) != mode {
                self.notify_mode();
            }
        }
        if !imp.is_base_branch_picked.get()
            && imp.base_branch.replace(preview.base_branch.clone()) != preview.base_branch
        {
            self.notify_base_branch();
        }
        let database = preview
            .database
            .as_ref()
            .map(|database| database.mode.clone());
        if !imp.is_database_picked.get() && imp.database.replace(database.clone()) != database {
            self.notify_database();
        }
    }

    /// The main checkout URL of the project chosen, if the user set one.
    fn main_checkout_url(&self) -> Option<String> {
        let imp = self.imp();
        let project = imp.project.borrow();
        imp.projects
            .borrow()
            .iter()
            .find(|choice| choice.name == *project)
            .and_then(|choice| choice.main_checkout_url.clone())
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

    /// The choices the preview depends on: the agent, and a worktree session's base branch
    /// and database once the user picked them. The first prompt isn't previewed.
    fn preview_choices(&self) -> SessionChoices {
        let imp = self.imp();
        let is_worktree = self.is_worktree();
        let picked = |is_picked: bool, value: &Option<String>| {
            (is_worktree && is_picked).then(|| value.clone()).flatten()
        };
        SessionChoices {
            agent: imp.agent.borrow().clone(),
            first_prompt: None,
            base_branch: picked(imp.is_base_branch_picked.get(), &imp.base_branch.borrow()),
            database: picked(imp.is_database_picked.get(), &imp.database.borrow()),
            accepts_branch_config: false,
        }
    }

    /// Starts creating what the form shows, once it can: a worktree session with every
    /// choice the form shows, or a single session with its agent.
    pub(crate) fn start_creating(&self) -> Option<Creation> {
        if !self.can_create() {
            return None;
        }
        let imp = self.imp();
        let project = imp.project.borrow().clone();
        let prompt = imp.prompt.borrow().clone();
        let agent = imp.agent.borrow().clone();
        let first_prompt = agent
            .as_ref()
            .and((!prompt.trim().is_empty()).then_some(prompt));
        let creation = if self.is_worktree() {
            Creation::Worktree {
                project,
                branch: imp.branch.borrow().clone(),
                choices: SessionChoices {
                    agent,
                    first_prompt,
                    accepts_branch_config: imp.accepts_config.get(),
                    ..self.preview_choices()
                },
            }
        } else {
            let acknowledge_active = imp
                .preview
                .borrow()
                .as_ref()
                .is_some_and(|preview| preview.single_warning.is_some())
                && imp.acknowledges_active.get();
            Creation::Single {
                project,
                agent: agent?,
                first_prompt,
                acknowledge_active,
            }
        };
        self.set_creating(true);
        Some(creation)
    }

    /// Creating is over: refused with `problem`, or done.
    pub(crate) fn finish_creating(&self, problem: Option<String>) {
        self.set_creating(false);
        self.set_problem(problem);
    }

    fn set_creating(&self, is_creating: bool) {
        if self.imp().is_creating.replace(is_creating) != is_creating {
            self.notify_is_creating();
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
        let can_create = {
            let preview = imp.preview.borrow();
            let is_current = imp.previewed.get() == Some(imp.generation.get());
            preview.as_ref().is_some_and(|preview| {
                preview.can_create
                    && if preview.is_worktree {
                        preview.config_warning.is_none() || imp.accepts_config.get()
                    } else {
                        preview.single_warning.is_none() || imp.acknowledges_active.get()
                    }
            }) && is_current
                && !imp.is_creating.get()
        };
        if imp.can_create.replace(can_create) != can_create {
            self.notify_can_create();
        }
    }
}
