//! A session's Agent tab: the model's [`AgentTab`] of the selected session, shown again
//! each time it changes, over one [`SessionTerminal`] per session and terminal, kept while
//! the session is, so switching sessions keeps what each showed. Its buttons are the tab's
//! actions (`agent.*`, `shell.*`); after one, the keyboard focus goes back to the terminal.
//! Showing a session gives its agent's terminal the focus, unless the focus is in the
//! sidebar, whose arrow keys move the selection. A failed setup shows in a box over the
//! terminals, and a worktree session's summary beside them.

use std::cell::RefCell;
use std::collections::HashMap;

use adw::subclass::prelude::*;
use dailies_linux_model::{AgentAction, AgentTab as AgentTabModel, HostModel, TerminalKind};
use gtk::prelude::*;
use gtk::{accessible, glib};

use crate::ui::shared::text;
use crate::ui::sidebar::Sidebar;
use crate::ui::terminal::SessionTerminal;

mod imp {
    use std::cell::{OnceCell, RefCell};
    use std::collections::{HashMap, HashSet};

    use adw::subclass::prelude::*;
    use dailies_linux_model::{AgentAction, HostModel};
    use gtk::glib;
    use gtk::prelude::*;

    use crate::ui::session::SessionSummaryCard;
    use crate::ui::shared::SideColumns;
    use crate::ui::shortcuts::{self, Binding};
    use crate::ui::terminal::SessionTerminal;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/session/agent_tab.ui")]
    pub struct AgentTab {
        #[template_child]
        pub(super) setup_failed: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) setup_failed_message: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) setup_failed_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) start_anyway_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) summary_column: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) summary: TemplateChild<SessionSummaryCard>,
        #[template_child]
        pub(super) agent_head: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) agent_title: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) state_source: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) agent_notice: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) new_conversation_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) start_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) stop_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) agent_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) agent_terminals: TemplateChild<gtk::Stack>,
        #[template_child]
        pub(super) no_agent: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) shell_bar: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) shell_bar_state: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) shell_bar_keys: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) hide_shell_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) shell_card: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) shell_notice: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) new_shell_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) shell_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) shell_terminals: TemplateChild<gtk::Stack>,
        pub(super) model: OnceCell<HostModel>,
        /// Each session's agent terminal, by `<project>/<slug>`.
        pub(super) agent_views: RefCell<HashMap<String, SessionTerminal>>,
        /// Each session's shell terminal, by `<project>/<slug>`.
        pub(super) shell_views: RefCell<HashMap<String, SessionTerminal>>,
        /// The sessions whose shell panel is expanded. Each starts collapsed, so the
        /// agent's terminal keeps the height.
        pub(super) expanded_shells: RefCell<HashSet<String>>,
        /// The session it showed last, so showing another gives its agent the focus.
        pub(super) shown_session: RefCell<Option<String>>,
        /// Connected to the model, which outlives the tab's widgets.
        pub(super) handlers: RefCell<Vec<(glib::Object, glib::SignalHandlerId)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AgentTab {
        const NAME: &'static str = "DailiesAgentTab";
        type Type = super::AgentTab;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            SideColumns::ensure_type();
            SessionSummaryCard::ensure_type();
            klass.bind_template();
            klass.install_action("agent.stop", None, |tab, _, _| {
                tab.act(AgentAction::Stop);
            });
            // Start agent or Resume agent, whichever the agent offers.
            klass.install_action("agent.start", None, |tab, _, _| {
                let card = tab.imp().model.get().and_then(HostModel::agent_tab);
                if let Some(action) = card.and_then(|tab| tab.agent?.start_action()) {
                    tab.act(action);
                }
            });
            // The Setup failed box's Start agent anyway.
            klass.install_action("agent.start-anyway", None, |tab, _, _| {
                tab.act(AgentAction::Start);
            });
            klass.install_action("agent.new-conversation", None, |tab, _, _| {
                tab.act(AgentAction::StartNewConversation);
            });
            klass.install_action("shell.toggle", None, |tab, _, _| tab.toggle_shell());
            klass.install_action("shell.new", None, |tab, _, _| tab.new_shell());
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for AgentTab {
        fn constructed(&self) {
            self.parent_constructed();
            // Ctrl+` toggles the shell even from inside a terminal, which would take the
            // key otherwise: caught on the way down to it.
            self.obj()
                .add_controller(shortcuts::capture_controller(Binding::AgentTab));
            // The shell's buttons name its shortcut.
            shortcuts::show_shortcut(&*self.shell_bar, "Show the shell", "shell.toggle");
            shortcuts::show_shortcut(&*self.hide_shell_button, "Hide the shell", "shell.toggle");
            if let Some(shortcut) = shortcuts::find("shell.toggle", None) {
                self.shell_bar_keys.set_label(&shortcut.label());
            }
        }

        fn dispose(&self) {
            for (object, handler) in self.handlers.take() {
                object.disconnect(handler);
            }
        }
    }

    impl WidgetImpl for AgentTab {}
    impl BinImpl for AgentTab {}
}

glib::wrapper! {
    pub struct AgentTab(ObjectSubclass<imp::AgentTab>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl AgentTab {
    /// Shows the Agent tab of the session `model` selects, as the core reports it.
    pub fn set_model(&self, model: &HostModel) {
        let imp = self.imp();
        imp.model
            .set(model.clone())
            .expect("the tab shows one model");
        let changed = model.connect_agent_tab_notify(glib::clone!(
            #[weak(rename_to = tab)]
            self,
            move |model| tab.show(model.agent_tab().as_ref())
        ));
        imp.handlers
            .borrow_mut()
            .push((model.clone().upcast(), changed));
        self.show(model.agent_tab().as_ref());
    }

    /// Shows `tab`; nothing to show on Home.
    fn show(&self, tab: Option<&AgentTabModel>) {
        self.forget_gone_sessions();
        let Some(tab) = tab else { return };
        self.show_setup_failure(tab);
        self.show_agent(tab);
        self.show_shell(tab);
        self.show_summary(tab);
        let shown = self.imp().shown_session.replace(Some(tab.session.clone()));
        if shown.as_deref() != Some(tab.session.as_str()) {
            self.focus_agent_when_shown();
        }
    }

    /// Gives the agent's terminal the focus once the window shows the session's screen,
    /// unless the keyboard is moving through the sidebar: a click on a row hands it over,
    /// an arrow key keeps it there.
    fn focus_agent_when_shown(&self) {
        glib::idle_add_local_once(glib::clone!(
            #[weak(rename_to = tab)]
            self,
            move || {
                let Some(window) = tab.root().and_downcast::<gtk::Window>() else {
                    return;
                };
                let is_in_sidebar = GtkWindowExt::focus(&window)
                    .is_some_and(|focus| focus.ancestor(Sidebar::static_type()).is_some());
                if !(is_in_sidebar && window.gets_focus_visible()) {
                    tab.focus(TerminalKind::Agent);
                }
            }
        ));
    }

    /// Why its setup failed, and Start agent anyway while its agent hasn't started; nothing
    /// unless it failed.
    fn show_setup_failure(&self, tab: &AgentTabModel) {
        let imp = self.imp();
        let failure = tab.setup_failure.as_ref();
        imp.setup_failed.set_visible(failure.is_some());
        let Some(failure) = failure else { return };
        text::show(&imp.setup_failed_message, failure.message.as_deref());
        imp.start_anyway_button.set_visible(failure.offers_start);
        let was = imp.setup_failed_problem.label();
        text::show(&imp.setup_failed_problem, failure.problem.as_deref());
        if let Some(problem) = &failure.problem
            && was != *problem
        {
            self.announce(problem, gtk::AccessibleAnnouncementPriority::High);
        }
    }

    /// A worktree session's summary beside its terminals; none for a single session.
    fn show_summary(&self, tab: &AgentTabModel) {
        let imp = self.imp();
        imp.summary_column.set_visible(tab.summary.is_some());
        if let Some(summary) = &tab.summary {
            imp.summary.show(summary);
        }
    }

    fn show_agent(&self, tab: &AgentTabModel) {
        let imp = self.imp();
        let card = tab.agent.as_ref();
        imp.agent_head.set_visible(card.is_some());
        imp.agent_terminals.set_visible(card.is_some());
        imp.no_agent.set_visible(card.is_none());
        let Some(card) = card else {
            text::show(&imp.agent_problem, None);
            return;
        };
        imp.agent_title
            .set_label(&format!("{} \u{b7} {}", card.name, card.working_directory));
        imp.agent_title
            .set_tooltip_text(Some(&card.working_directory));
        text::show(&imp.state_source, card.state_source.as_deref());
        text::show(&imp.agent_notice, card.notice.as_deref());
        let offered = |action| card.actions.contains(&action).then_some(action);
        show_action(&imp.stop_button, offered(AgentAction::Stop));
        show_action(
            &imp.new_conversation_button,
            offered(AgentAction::StartNewConversation),
        );
        show_action(&imp.start_button, card.start_action());
        for action in [
            "agent.stop",
            "agent.start",
            "agent.start-anyway",
            "agent.new-conversation",
        ] {
            self.action_set_enabled(action, !card.is_busy);
        }
        let was = imp.agent_problem.label();
        text::show(&imp.agent_problem, card.problem.as_deref());
        // The focus is back on the terminal: a screen reader says it now.
        if let Some(problem) = &card.problem
            && was != *problem
        {
            self.announce(problem, gtk::AccessibleAnnouncementPriority::High);
        }
        let terminal = self.terminal(TerminalKind::Agent, &tab.session);
        terminal.show(card.terminal.as_ref());
        imp.agent_terminals.set_visible_child(&terminal);
    }

    fn show_shell(&self, tab: &AgentTabModel) {
        let imp = self.imp();
        let shell = &tab.shell;
        let is_expanded = imp.expanded_shells.borrow().contains(&tab.session);
        imp.shell_bar.set_visible(!is_expanded);
        imp.shell_card.set_visible(is_expanded);
        imp.shell_bar_state.set_label(&shell.state);
        if shell.is_running {
            imp.shell_bar_state.add_css_class("running");
        } else {
            imp.shell_bar_state.remove_css_class("running");
        }
        text::show(&imp.shell_notice, shell.notice.as_deref());
        imp.new_shell_button.set_visible(shell.offers_new_shell);
        // Why the core refused to start it, instead of its terminal.
        text::show(&imp.shell_problem, shell.problem.as_deref());
        imp.shell_terminals.set_visible(shell.problem.is_none());
        let terminal = self.terminal(TerminalKind::Shell, &tab.session);
        terminal.show(shell.terminal.as_ref());
        imp.shell_terminals.set_visible_child(&terminal);
        if is_expanded {
            // Refused, it starts once the session's status changed. The model decides.
            self.with_model(|model| async move { model.retry_shell().await });
        }
    }

    /// The terminals of `kind`, by `<project>/<slug>`, and the stack that shows them.
    fn views(
        &self,
        kind: TerminalKind,
    ) -> (&RefCell<HashMap<String, SessionTerminal>>, &gtk::Stack) {
        let imp = self.imp();
        match kind {
            TerminalKind::Agent => (&imp.agent_views, &imp.agent_terminals),
            TerminalKind::Shell => (&imp.shell_views, &imp.shell_terminals),
        }
    }

    /// The terminal `kind` of `session`, made the first time it is asked for.
    fn terminal(&self, kind: TerminalKind, session: &str) -> SessionTerminal {
        let (views, stack) = self.views(kind);
        if let Some(terminal) = views.borrow().get(session) {
            return terminal.clone();
        }
        let label = match kind {
            TerminalKind::Agent => "Agent terminal",
            TerminalKind::Shell => "Session shell",
        };
        let model = self.imp().model.get().expect("the tab has its model");
        let terminal = SessionTerminal::new(model, label);
        stack.add_child(&terminal);
        views
            .borrow_mut()
            .insert(session.to_owned(), terminal.clone());
        terminal
    }

    /// Drops the terminals of the sessions the core no longer has, which detaches them.
    fn forget_gone_sessions(&self) {
        let imp = self.imp();
        let Some(snapshot) = imp.model.get().and_then(HostModel::snapshot) else {
            return;
        };
        let is_gone = |session: &str| snapshot.session(session).is_none();
        for kind in [TerminalKind::Agent, TerminalKind::Shell] {
            let (views, stack) = self.views(kind);
            let gone: Vec<SessionTerminal> = {
                let mut views = views.borrow_mut();
                let sessions: Vec<String> = views
                    .keys()
                    .filter(|session| is_gone(session))
                    .cloned()
                    .collect();
                sessions
                    .iter()
                    .filter_map(|session| views.remove(session))
                    .collect()
            };
            for terminal in gone {
                stack.remove(&terminal);
            }
        }
        imp.expanded_shells
            .borrow_mut()
            .retain(|session| !is_gone(session));
    }

    /// Runs `call` with the model on the main loop.
    fn with_model<F, Call>(&self, call: F)
    where
        F: FnOnce(HostModel) -> Call,
        Call: Future<Output = ()> + 'static,
    {
        if let Some(model) = self.imp().model.get().cloned() {
            glib::spawn_future_local(call(model));
        }
    }

    /// Chooses `action` for the agent, then gives its terminal the keyboard focus: the
    /// button that had it may have gone.
    fn act(&self, action: AgentAction) {
        let tab = self.downgrade();
        self.with_model(|model| async move {
            model.act_on_agent(action).await;
            if let Some(tab) = tab.upgrade() {
                tab.focus(TerminalKind::Agent);
            }
        });
    }

    /// Expands the selected session's shell panel, which starts its shell the first time,
    /// or collapses it; the shell keeps running. The terminal shown gets the focus.
    fn toggle_shell(&self) {
        let imp = self.imp();
        let Some(tab) = imp.model.get().and_then(HostModel::agent_tab) else {
            return;
        };
        let is_expanded = {
            let mut expanded = imp.expanded_shells.borrow_mut();
            if expanded.remove(&tab.session) {
                false
            } else {
                expanded.insert(tab.session.clone());
                true
            }
        };
        self.show_shell(&tab);
        if is_expanded {
            // Started the first time; refused before, it tries again.
            self.with_model(|model| async move { model.open_shell().await });
        }
        self.focus(if is_expanded {
            TerminalKind::Shell
        } else {
            TerminalKind::Agent
        });
    }

    fn new_shell(&self) {
        let tab = self.downgrade();
        self.with_model(|model| async move {
            model.new_shell().await;
            if let Some(tab) = tab.upgrade() {
                tab.focus(TerminalKind::Shell);
            }
        });
    }

    /// Gives the selected session's terminal `kind` the keyboard focus.
    fn focus(&self, kind: TerminalKind) {
        let Some(tab) = self.imp().model.get().and_then(HostModel::agent_tab) else {
            return;
        };
        let terminal = self.views(kind).0.borrow().get(&tab.session).cloned();
        if let Some(terminal) = terminal
            && terminal.is_drawable()
        {
            terminal.grab_focus();
        }
    }
}

/// Shows `button` when the card offers `action`, with its title and what it does.
fn show_action(button: &gtk::Button, action: Option<AgentAction>) {
    button.set_visible(action.is_some());
    let Some(action) = action else { return };
    button.set_label(action.title());
    button.set_tooltip_text(Some(action.help()));
    button.update_property(&[accessible::Property::Description(action.help())]);
}
