//! [`AgentForm`]: Add custom agent, or the edit form of a custom agent, in Settings › Agents
//! (AG-3). It sends what the user typed, never splitting a string into arguments, and only
//! the prompt and resume arguments picked; the core is the only validator, and what it
//! refuses keeps the form open with why.

use std::rc::Rc;

use dailies_core::api::{AgentEdit, NewAgent};
use dailies_core::view_models::{AgentView, PromptArgumentView, ResumeArgumentView};
use gio::prelude::*;
use glib::subclass::prelude::*;
use tracing::info;

use crate::agents::Agents;
use crate::core::{CoreApi, CoreCall};

/// How the agent takes a session's first prompt, as the form offers it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, glib::Enum)]
#[enum_type(name = "DailiesPromptChoice")]
pub enum PromptChoice {
    /// It takes none.
    #[default]
    None,
    /// As its last argument.
    Positional,
    /// After the form's flag.
    Flag,
}

/// How the agent resumes its conversation (AG-7), as the form offers it. An agent whose
/// hooks report its conversation is built in, so never in the form.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, glib::Enum)]
#[enum_type(name = "DailiesResumeChoice")]
pub enum ResumeChoice {
    /// It can't: it starts fresh every time.
    #[default]
    None,
    /// The form's resume arguments resume the latest conversation in the checkout.
    Latest,
    /// Dailies picks the conversation's id: the start flag starts a conversation with it,
    /// the resume flag resumes it.
    Exact,
}

/// Which of the form's argument lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgumentList {
    /// The arguments the command always gets.
    Command,
    /// The arguments that resume the latest conversation.
    Resume,
}

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};

    use glib::prelude::*;
    use glib::subclass::prelude::*;

    use super::{PromptChoice, ResumeChoice};
    use crate::agents::Agents;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::AgentForm)]
    pub struct AgentForm {
        /// The key of the custom agent being edited, which stays; `None` when adding one.
        #[property(get, nullable)]
        pub(super) key: RefCell<Option<String>>,
        #[property(get, set = Self::edit_name)]
        pub(super) name: RefCell<String>,
        /// One program: a name found on `PATH` or in the folders agent installers use, or
        /// an absolute path.
        #[property(get, set = Self::edit_command)]
        pub(super) command: RefCell<String>,
        /// The arguments the command always gets, as [`super::AgentArgument`]s, passed as
        /// typed.
        #[property(get)]
        pub(super) arguments: OnceCell<gio::ListStore>,
        #[property(get, set = Self::pick_prompt, builder(PromptChoice::default()))]
        pub(super) prompt: Cell<PromptChoice>,
        /// The flag before the prompt; kept while another choice is picked.
        #[property(get, set = Self::edit_flag)]
        pub(super) flag: RefCell<String>,
        #[property(get, set = Self::pick_resume, builder(ResumeChoice::default()))]
        pub(super) resume: Cell<ResumeChoice>,
        /// The arguments that resume the latest conversation; kept while another choice is
        /// picked, as are the flags.
        #[property(get)]
        pub(super) resume_arguments: OnceCell<gio::ListStore>,
        #[property(get, set = Self::edit_start_flag)]
        pub(super) start_flag: RefCell<String>,
        #[property(get, set = Self::edit_resume_flag)]
        pub(super) resume_flag: RefCell<String>,
        /// Name and Command are filled in.
        #[property(get)]
        pub(super) can_save: Cell<bool>,
        /// The core is saving or removing the agent: the form waits, and can't be closed.
        #[property(get)]
        pub(super) is_saving: Cell<bool>,
        /// Why the core refused the last save or remove.
        #[property(get, nullable)]
        pub(super) problem: RefCell<Option<String>>,
        pub(super) agents: glib::WeakRef<Agents>,
    }

    impl std::fmt::Debug for AgentForm {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("AgentForm")
                .field("key", &self.key.borrow())
                .field("name", &self.name.borrow())
                .field("command", &self.command.borrow())
                .field("problem", &self.problem.borrow())
                .finish_non_exhaustive()
        }
    }

    /// Replaces `cell`'s text with `text`, and says whether it changed.
    fn replace(cell: &RefCell<String>, text: String) -> bool {
        if *cell.borrow() == text {
            return false;
        }
        cell.replace(text);
        true
    }

    impl AgentForm {
        fn edit_name(&self, name: String) {
            if replace(&self.name, name) {
                self.obj().notify_name();
                self.obj().update_can_save();
            }
        }

        fn edit_command(&self, command: String) {
            if replace(&self.command, command) {
                self.obj().notify_command();
                self.obj().update_can_save();
            }
        }

        fn pick_prompt(&self, prompt: PromptChoice) {
            if self.prompt.replace(prompt) != prompt {
                self.obj().notify_prompt();
            }
        }

        fn edit_flag(&self, flag: String) {
            if replace(&self.flag, flag) {
                self.obj().notify_flag();
            }
        }

        fn pick_resume(&self, resume: ResumeChoice) {
            if self.resume.replace(resume) != resume {
                self.obj().notify_resume();
            }
        }

        fn edit_start_flag(&self, flag: String) {
            if replace(&self.start_flag, flag) {
                self.obj().notify_start_flag();
            }
        }

        fn edit_resume_flag(&self, flag: String) {
            if replace(&self.resume_flag, flag) {
                self.obj().notify_resume_flag();
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AgentForm {
        const NAME: &'static str = "DailiesAgentForm";
        type Type = super::AgentForm;
    }

    #[glib::derived_properties]
    impl ObjectImpl for AgentForm {
        fn constructed(&self) {
            self.parent_constructed();
            for list in [&self.arguments, &self.resume_arguments] {
                list.set(gio::ListStore::new::<super::AgentArgument>())
                    .expect("set once");
            }
        }
    }
}

mod argument_imp {
    use std::cell::RefCell;

    use glib::prelude::*;
    use glib::subclass::prelude::*;

    #[derive(Debug, Default, glib::Properties)]
    #[properties(wrapper_type = super::AgentArgument)]
    pub struct AgentArgument {
        /// Passed as typed: the form never splits it.
        #[property(get, set)]
        pub(super) value: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AgentArgument {
        const NAME: &'static str = "DailiesAgentArgument";
        type Type = super::AgentArgument;
    }

    #[glib::derived_properties]
    impl ObjectImpl for AgentArgument {}
}

glib::wrapper! {
    /// Add custom agent, or the edit form of a custom agent, while it is open.
    pub struct AgentForm(ObjectSubclass<imp::AgentForm>);
}

glib::wrapper! {
    /// One argument row of the agent form.
    pub struct AgentArgument(ObjectSubclass<argument_imp::AgentArgument>);
}

impl AgentForm {
    /// The form of `agents`: empty to add one, or filled from `agent` to edit it.
    pub(crate) fn new(agents: &Agents, agent: Option<&AgentView>) -> Self {
        let form: Self = glib::Object::new();
        let imp = form.imp();
        imp.agents.set(Some(agents));
        if let Some(agent) = agent {
            imp.key.replace(Some(agent.key.clone()));
            imp.name.replace(agent.name.clone());
            imp.command.replace(agent.command.clone());
            fill(&form.arguments(), &agent.arguments);
            match &agent.prompt {
                PromptArgumentView::None => {}
                PromptArgumentView::Positional => imp.prompt.set(PromptChoice::Positional),
                PromptArgumentView::Flag { flag } => {
                    imp.prompt.set(PromptChoice::Flag);
                    imp.flag.replace(flag.clone());
                }
            }
            match &agent.resume {
                // Only a built-in agent has `Reported`, and the form never edits one.
                ResumeArgumentView::None | ResumeArgumentView::Reported { .. } => {}
                ResumeArgumentView::Latest { arguments } => {
                    imp.resume.set(ResumeChoice::Latest);
                    fill(&form.resume_arguments(), arguments);
                }
                ResumeArgumentView::Exact {
                    start_flag,
                    resume_flag,
                } => {
                    imp.resume.set(ResumeChoice::Exact);
                    imp.start_flag.replace(start_flag.clone());
                    imp.resume_flag.replace(resume_flag.clone());
                }
            }
            form.update_can_save();
        }
        form
    }

    /// Adds an empty argument at the end of `list`, and returns it.
    pub fn add_argument(&self, list: ArgumentList) -> AgentArgument {
        let argument: AgentArgument = glib::Object::new();
        self.list(list).append(&argument);
        argument
    }

    /// Removes `argument` from its list.
    pub fn remove_argument(&self, argument: &AgentArgument) {
        if let Some((list, index)) = self.find(argument) {
            list.remove(index);
        }
    }

    /// Moves `argument` `offset` rows within its list: -1 up, 1 down. Stays within the
    /// list.
    pub fn move_argument(&self, argument: &AgentArgument, offset: i32) {
        let Some((list, index)) = self.find(argument) else {
            return;
        };
        let Some(target) = index.checked_add_signed(offset) else {
            return;
        };
        if target >= list.n_items() {
            return;
        }
        list.remove(index);
        list.insert(target, argument);
    }

    /// Adds the agent the form describes, or saves the edit of the one it is open on, as
    /// Save does, then lists the agents again and closes the form. What the core refuses
    /// keeps the form open with why, and what was typed. Does nothing until Name and
    /// Command are filled in, or while it saves.
    pub async fn save(&self) {
        if !self.can_save() || self.is_saving() {
            return;
        }
        let call = if let Some(key) = self.key() {
            info!(key, "editing an agent");
            self.core()
                .map(|core| core.edit_agent(&key, self.agent_edit()))
        } else {
            info!(name = %self.name(), "adding an agent");
            self.core().map(|core| core.add_agent(self.new_agent()))
        };
        self.run(call).await;
    }

    /// Removes the custom agent the form is open on, as Remove does once confirmed, then
    /// lists the agents again and closes the form. Add custom agent has nothing to remove.
    pub async fn remove(&self) {
        let Some(key) = self.key().filter(|_| !self.is_saving()) else {
            return;
        };
        info!(key, "removing an agent");
        let call = self.core().map(|core| core.remove_agent(&key));
        self.run(call).await;
    }

    /// Awaits `call`, the form waiting meanwhile, then lists the agents again and closes
    /// the form, or shows why the core refused it.
    async fn run(&self, call: Option<CoreCall<AgentView>>) {
        let (Some(call), Some(agents)) = (call, self.imp().agents.upgrade()) else {
            return;
        };
        self.set_saving(true);
        self.set_problem(None);
        let outcome = call.await;
        if let Err(error) = outcome {
            info!(%error, "the core refused the agent");
            self.set_problem(Some(error.to_string()));
            self.set_saving(false);
            return;
        }
        agents.reload().await;
        self.set_saving(false);
        if agents.form().as_ref() == Some(self) {
            agents.set_form(None);
        }
    }

    /// The custom agent the form describes, with only the picked prompt and resume
    /// arguments.
    fn new_agent(&self) -> NewAgent {
        NewAgent {
            name: self.name(),
            command: self.command(),
            arguments: values(&self.arguments()),
            prompt: self.prompt_argument(),
            resume: self.resume_argument(),
        }
    }

    /// Every field, so an edit can change any of them, the prompt and resume arguments back
    /// to none too.
    fn agent_edit(&self) -> AgentEdit {
        let agent = self.new_agent();
        AgentEdit {
            name: Some(agent.name),
            command: Some(agent.command),
            arguments: Some(agent.arguments),
            prompt: Some(agent.prompt),
            resume: Some(agent.resume),
        }
    }

    fn prompt_argument(&self) -> PromptArgumentView {
        match self.prompt() {
            PromptChoice::None => PromptArgumentView::None,
            PromptChoice::Positional => PromptArgumentView::Positional,
            PromptChoice::Flag => PromptArgumentView::Flag { flag: self.flag() },
        }
    }

    fn resume_argument(&self) -> ResumeArgumentView {
        match self.resume() {
            ResumeChoice::None => ResumeArgumentView::None,
            ResumeChoice::Latest => ResumeArgumentView::Latest {
                arguments: values(&self.resume_arguments()),
            },
            ResumeChoice::Exact => ResumeArgumentView::Exact {
                start_flag: self.start_flag(),
                resume_flag: self.resume_flag(),
            },
        }
    }

    fn list(&self, list: ArgumentList) -> gio::ListStore {
        match list {
            ArgumentList::Command => self.arguments(),
            ArgumentList::Resume => self.resume_arguments(),
        }
    }

    /// The list `argument` is in, and where.
    fn find(&self, argument: &AgentArgument) -> Option<(gio::ListStore, u32)> {
        [ArgumentList::Command, ArgumentList::Resume]
            .into_iter()
            .map(|list| self.list(list))
            .find_map(|list| {
                let index = (0..list.n_items())
                    .find(|&index| list.item(index).as_ref() == Some(argument.upcast_ref()))?;
                Some((list, index))
            })
    }

    fn core(&self) -> Option<Rc<dyn CoreApi>> {
        self.imp().agents.upgrade().and_then(|agents| agents.core())
    }

    fn update_can_save(&self) {
        let can_save =
            !self.imp().name.borrow().is_empty() && !self.imp().command.borrow().is_empty();
        if self.imp().can_save.replace(can_save) != can_save {
            self.notify_can_save();
        }
    }

    fn set_saving(&self, is_saving: bool) {
        if self.imp().is_saving.replace(is_saving) != is_saving {
            self.notify_is_saving();
        }
    }

    fn set_problem(&self, problem: Option<String>) {
        if *self.imp().problem.borrow() != problem {
            self.imp().problem.replace(problem);
            self.notify_problem();
        }
    }
}

/// Appends an argument row to `list` for each of `arguments`.
fn fill(list: &gio::ListStore, arguments: &[String]) {
    for value in arguments {
        let argument: AgentArgument = glib::Object::new();
        argument.imp().value.replace(value.clone());
        list.append(&argument);
    }
}

/// The values of the arguments `list` holds, in order.
fn values(list: &gio::ListStore) -> Vec<String> {
    list.iter::<AgentArgument>()
        .filter_map(Result::ok)
        .map(|argument| argument.value())
        .collect()
}
