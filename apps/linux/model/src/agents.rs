//! [`Agents`]: Settings › Agents (AG-1, AG-3), as macOS's. It lists every agent definition
//! the core has, built in first then custom, with where each command was found, when
//! Settings opens and on Rescan, never by polling: the core detects them again on every
//! listing. It opens the [`AgentForm`] that adds a custom agent, or edits or removes one.

use std::rc::Rc;

use dailies_core::view_models::AgentView;
use glib::subclass::prelude::*;
use tracing::info;

use crate::agent_form::AgentForm;
use crate::core::{CoreApi, CoreError};
use crate::home::tilde;

/// What Settings › Agents shows of the agent definitions.
#[derive(Debug, Default, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesAgentList")]
pub enum AgentList {
    /// Not listed yet.
    #[default]
    Loading,
    /// Built in first, then custom in the order they were added.
    Loaded(Vec<AgentRow>),
    /// Why the core couldn't list them.
    Failed(String),
}

/// One agent definition, as its row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRow {
    /// How commands name it.
    pub key: String,
    pub name: String,
    /// Defined by Dailies and read-only, rather than added by the user.
    pub is_built_in: bool,
    /// The command, then its arguments, each as the core keeps it.
    pub command_line: String,
    /// Where its command was found, `~` for the home folder; `None` when it wasn't, so
    /// the agent isn't detected.
    pub found: Option<String>,
}

impl AgentRow {
    fn of(agent: &AgentView, home: &std::path::Path) -> Self {
        let mut command_line = agent.command.clone();
        for argument in &agent.arguments {
            command_line.push(' ');
            command_line.push_str(argument);
        }
        Self {
            key: agent.key.clone(),
            name: agent.name.clone(),
            is_built_in: agent.built_in,
            command_line,
            found: agent.found.as_deref().map(|found| tilde(found, home)),
        }
    }
}

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};
    use std::rc::Rc;

    use dailies_core::view_models::AgentView;
    use glib::prelude::*;
    use glib::subclass::prelude::*;

    use super::AgentList;
    use crate::agent_form::AgentForm;
    use crate::core::CoreApi;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::Agents)]
    pub struct Agents {
        #[property(get)]
        pub(super) list: RefCell<AgentList>,
        /// The core is listing the agents: on opening, on Rescan, and after a change.
        #[property(get)]
        pub(super) is_loading: Cell<bool>,
        /// An agent changed since the listing in flight was asked for, so it lists again.
        pub(super) is_stale: Cell<bool>,
        /// What waits for a listing made after its change, told once there is one.
        pub(super) waiting: RefCell<Vec<async_channel::Sender<()>>>,
        /// Add custom agent, or the edit form of a custom agent, while it is open.
        #[property(get, nullable)]
        pub(super) form: RefCell<Option<AgentForm>>,
        /// The agents as the core last listed them, which an edit form is filled from.
        pub(super) views: RefCell<Vec<AgentView>>,
        pub(super) core: OnceCell<Rc<dyn CoreApi>>,
    }

    impl std::fmt::Debug for Agents {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Agents")
                .field("list", &self.list.borrow())
                .field("is_loading", &self.is_loading.get())
                .finish_non_exhaustive()
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Agents {
        const NAME: &'static str = "DailiesAgents";
        type Type = super::Agents;
    }

    #[glib::derived_properties]
    impl ObjectImpl for Agents {}
}

glib::wrapper! {
    /// Settings › Agents: the agent definitions, and the form open on one.
    pub struct Agents(ObjectSubclass<imp::Agents>);
}

impl Agents {
    /// The agent definitions of `core`, not listed yet.
    pub(crate) fn new(core: Rc<dyn CoreApi>) -> Self {
        let agents: Self = glib::Object::new();
        if agents.imp().core.set(core).is_err() {
            unreachable!("a new object has no core yet");
        }
        agents
    }

    /// Lists the agent definitions again, which reruns detection, as opening Settings and
    /// Rescan do. Does nothing while it lists; the list shown stays until the core answers.
    pub async fn load(&self) {
        if !self.is_loading() {
            self.list_agents().await;
        }
    }

    /// Lists the agents once an agent changed: once more after the listing in flight,
    /// which was asked for before the change, and returns once that listing answered.
    pub(crate) async fn reload(&self) {
        if !self.is_loading() {
            self.list_agents().await;
            return;
        }
        let imp = self.imp();
        let (done, listed) = async_channel::bounded(1);
        imp.waiting.borrow_mut().push(done);
        imp.is_stale.set(true);
        let _ = listed.recv().await;
    }

    /// Lists the agents, and again for as long as one changed meanwhile, then tells what
    /// waits for it.
    async fn list_agents(&self) {
        let imp = self.imp();
        let Some(core) = imp.core.get().cloned() else {
            return;
        };
        imp.is_loading.set(true);
        self.notify_is_loading();
        loop {
            imp.is_stale.set(false);
            let listed = core.agents().await;
            self.show(listed);
            if !imp.is_stale.get() {
                break;
            }
        }
        imp.is_loading.set(false);
        self.notify_is_loading();
        let waiting = imp.waiting.take();
        for done in waiting {
            let _ = done.try_send(());
        }
    }

    /// Shows what listing the agents answered.
    fn show(&self, listed: Result<Vec<AgentView>, CoreError>) {
        let imp = self.imp();
        let list = match listed {
            Ok(views) => {
                let home = glib::home_dir();
                let rows = views.iter().map(|view| AgentRow::of(view, &home)).collect();
                imp.views.replace(views);
                AgentList::Loaded(rows)
            }
            Err(error) => {
                info!(%error, "could not list the agents");
                AgentList::Failed(error.to_string())
            }
        };
        if *imp.list.borrow() != list {
            imp.list.replace(list);
            self.notify_list();
        }
    }

    /// Opens Add custom agent, empty, unless a form is open.
    pub fn add(&self) {
        if self.form().is_none() {
            self.set_form(Some(AgentForm::new(self, None)));
        }
    }

    /// Opens the edit form of the custom agent `key` names, filled from it, unless a form
    /// is open. Built-in agents can't be edited, so they open none.
    pub fn edit(&self, key: &str) {
        if self.form().is_some() {
            return;
        }
        let agent = self
            .imp()
            .views
            .borrow()
            .iter()
            .find(|agent| agent.key == key && !agent.built_in)
            .cloned();
        if let Some(agent) = agent {
            self.set_form(Some(AgentForm::new(self, Some(&agent))));
        }
    }

    /// Closes the form without saving, unless it is saving.
    pub fn close_form(&self) {
        if self.form().is_some_and(|form| !form.is_saving()) {
            self.set_form(None);
        }
    }

    pub(crate) fn set_form(&self, form: Option<AgentForm>) {
        if *self.imp().form.borrow() != form {
            self.imp().form.replace(form);
            self.notify_form();
        }
    }

    pub(crate) fn core(&self) -> Option<Rc<dyn CoreApi>> {
        self.imp().core.get().cloned()
    }
}
