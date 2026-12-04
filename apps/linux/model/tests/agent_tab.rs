//! The selected session's Agent tab against a fake core, with agent states built by hand:
//! which terminal it is attached to, which of Stop agent, Start agent, Resume agent and
//! Start new conversation it offers, what they ask of the core, the session shell, a
//! worktree session's summary and a failed setup's box.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;
use std::time::Duration;

use dailies_core::view_models::{
    AgentStateView, EventView, OwnedView, ProcessStateView, ProcessView, SessionAgentView,
    SessionStatus, SessionView, SourcedStateView, StateSourceView, TerminalRunView,
};
use dailies_linux_model::{
    AgentAction, AgentCard, HostModel, Selection, ShellCard, StateColour, TerminalId,
    TerminalInput, TerminalKind,
};

use crate::fake::{FakeCore, invalid, project, single_session, with_agent, worktree_session};

/// Long enough for an event to reach the model and its refresh to read the core.
const SETTLE: Duration = Duration::from_millis(400);

/// A model running on a core with the project `shop` and its running worktree session
/// `feat-cart`, whose agent is `agent`, with the session selected.
async fn running(agent: impl Into<Option<SessionAgentView>>) -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let mut session = worktree_session("shop", "feat-cart", SessionStatus::Running);
    session.agent = agent.into();
    core.add_session(session);
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session("shop/feat-cart".to_owned()));
    (core, model)
}

/// Claude Code, as `run` says, in `state`.
fn agent(run: TerminalRunView, state: Option<AgentStateView>) -> SessionAgentView {
    let mut agent = with_agent(
        worktree_session("shop", "any", SessionStatus::Running),
        "Claude Code",
    )
    .agent
    .expect("with_agent gives the session an agent");
    agent.run = run;
    agent.state = state.map(|state| SourcedStateView {
        state,
        source: StateSourceView::Hooks,
    });
    agent
}

/// Claude Code, launched before and resumable, as `run` says, in `state`.
fn resumable(run: TerminalRunView, state: AgentStateView) -> SessionAgentView {
    let mut agent = agent(run, Some(state));
    agent.resumes = true;
    agent.can_start_new_conversation = true;
    agent
}

fn exited(code: i32) -> TerminalRunView {
    TerminalRunView::Exited {
        code: Some(code),
        status: format!("exit code {code}"),
    }
}

/// The Agent tab's agent card.
fn card(model: &HostModel) -> AgentCard {
    model
        .agent_tab()
        .expect("a session is selected")
        .agent
        .expect("the session has an agent")
}

/// The card's buttons, in order.
fn offered(model: &HostModel) -> Vec<&'static str> {
    card(model)
        .actions
        .iter()
        .map(|action| action.title())
        .collect()
}

fn agent_terminal(launch: u32) -> TerminalId {
    TerminalId {
        session: "shop/feat-cart".to_owned(),
        kind: TerminalKind::Agent,
        launch,
    }
}

#[glib::async_test]
async fn a_running_agents_tab_is_attached_to_its_terminal_and_offers_stop_agent() {
    let (_core, model) = running(agent(TerminalRunView::Running { pid: 4343 }, None)).await;

    let card = card(&model);
    assert_eq!(card.name, "Claude Code");
    assert!(
        card.working_directory
            .ends_with(".dailies/worktrees/shop/feat-cart"),
        "{}",
        card.working_directory
    );
    assert_eq!(card.terminal, Some(agent_terminal(0)));
    assert_eq!(card.notice, None);
    assert_eq!(card.actions, [AgentAction::Stop]);
    assert_eq!(offered(&model), ["Stop agent"]);
}

#[glib::async_test]
async fn an_agent_not_started_offers_start_agent_and_has_no_terminal_yet() {
    let (_core, model) = running(agent(TerminalRunView::NotStarted, None)).await;

    let card = card(&model);
    assert_eq!(card.terminal, None);
    assert_eq!(card.notice.as_deref(), Some("Agent not started"));
    assert_eq!(offered(&model), ["Start agent"]);
}

#[glib::async_test]
async fn an_agent_that_exited_with_an_error_offers_a_new_conversation_and_resume_agent() {
    let (_core, model) = running(resumable(exited(1), AgentStateView::Error)).await;

    let card = card(&model);
    // The terminal keeps the exited agent's output.
    assert_eq!(card.terminal, Some(agent_terminal(0)));
    assert_eq!(card.notice.as_deref(), Some("Agent exited (code 1)"));
    assert_eq!(
        card.state_source.as_deref(),
        Some("Agent state from its hooks")
    );
    assert_eq!(offered(&model), ["Start new conversation", "Resume agent"]);
}

#[glib::async_test]
async fn an_agent_that_finished_offers_a_new_conversation_beside_resume_agent() {
    let (_core, model) = running(resumable(exited(0), AgentStateView::Done)).await;

    assert_eq!(offered(&model), ["Start new conversation", "Resume agent"]);
}

#[glib::async_test]
async fn an_agent_stopped_by_hand_offers_a_new_conversation_beside_resume_agent() {
    let mut stopped = resumable(
        TerminalRunView::Exited {
            code: None,
            status: "signal 1 (SIGHUP)".to_owned(),
        },
        AgentStateView::Done,
    );
    // Stopped by Dailies, it has no agent state.
    stopped.state = None;
    let (_core, model) = running(stopped).await;

    assert_eq!(offered(&model), ["Start new conversation", "Resume agent"]);
}

#[glib::async_test]
async fn no_new_conversation_while_the_core_offers_none() {
    let mut finished = resumable(exited(0), AgentStateView::Done);
    finished.can_start_new_conversation = false;
    let (_core, model) = running(finished).await;

    assert_eq!(offered(&model), ["Resume agent"]);
}

#[glib::async_test]
async fn an_agent_that_never_launched_offers_start_agent_even_after_an_error() {
    // Its agent definition has no resume argument, and the core offers no new
    // conversation.
    let (_core, model) = running(agent(exited(1), Some(AgentStateView::Error))).await;

    assert_eq!(offered(&model), ["Start agent"]);
}

#[glib::async_test]
async fn a_session_without_an_agent_has_no_agent_card() {
    let (_core, model) = running(None).await;

    let tab = model.agent_tab().expect("a session is selected");
    assert_eq!(tab.session, "shop/feat-cart");
    assert_eq!(tab.agent, None);
}

#[glib::async_test]
async fn resume_agent_and_start_new_conversation_ask_the_core_then_show_the_running_agent() {
    for (action, call) in [
        (AgentAction::Resume, "start-agent shop/feat-cart"),
        (
            AgentAction::StartNewConversation,
            "new-conversation shop/feat-cart",
        ),
    ] {
        let (core, model) = running(resumable(exited(1), AgentStateView::Error)).await;

        model.act_on_agent(action).await;

        assert_eq!(*core.calls.borrow(), [call]);
        assert_eq!(offered(&model), ["Stop agent"]);
        assert_eq!(card(&model).problem, None);
    }
}

#[glib::async_test]
async fn stop_agent_asks_the_core_and_the_terminal_keeps_its_output() {
    let (core, model) = running(agent(TerminalRunView::Running { pid: 4343 }, None)).await;

    model.act_on_agent(AgentAction::Stop).await;

    assert_eq!(*core.calls.borrow(), ["stop-agent shop/feat-cart"]);
    let card = card(&model);
    assert_eq!(card.terminal, Some(agent_terminal(0)));
    // It launched, so the core offers a new conversation.
    assert_eq!(
        card.actions,
        [AgentAction::StartNewConversation, AgentAction::Start]
    );
}

#[glib::async_test]
async fn an_action_the_core_refuses_shows_why_until_the_next_one() {
    let (core, model) = running(agent(TerminalRunView::NotStarted, None)).await;
    *core.agent_refusal.borrow_mut() = Some(invalid("feat-cart is stopped"));

    model.act_on_agent(AgentAction::Start).await;

    assert_eq!(
        card(&model).problem.as_deref(),
        Some("feat-cart is stopped")
    );
    assert_eq!(offered(&model), ["Start agent"]);

    *core.agent_refusal.borrow_mut() = None;
    model.act_on_agent(AgentAction::Start).await;

    assert_eq!(card(&model).problem, None);
}

#[glib::async_test]
async fn the_agent_starting_again_attaches_the_tab_to_its_new_terminal() {
    let (core, model) = running(resumable(exited(0), AgentStateView::Done)).await;

    core.send(EventView::AgentStarted {
        session: "shop/other".to_owned(),
        pid: 4345,
    });
    glib::timeout_future(SETTLE).await;
    assert_eq!(card(&model).terminal, Some(agent_terminal(0)));

    core.send(EventView::AgentStarted {
        session: "shop/feat-cart".to_owned(),
        pid: 4344,
    });
    glib::timeout_future(SETTLE).await;
    assert_eq!(card(&model).terminal, Some(agent_terminal(1)));
}

#[glib::async_test]
async fn the_tab_attaches_to_its_terminal_through_the_core() {
    let (core, model) = running(agent(TerminalRunView::Running { pid: 4343 }, None)).await;
    let terminal = card(&model).terminal.expect("the agent runs");

    let stream = model
        .attach_terminal(&terminal)
        .await
        .expect("the core attaches it");

    assert_eq!(*core.calls.borrow(), ["attach shop/feat-cart agent"]);
    let attached = core.terminal(0);
    // The agent's own colours come as it wrote them.
    let output = b"\x1b[32m\xe2\x9c\xbb Claude Code\x1b[0m\r\n".to_vec();
    attached
        .output
        .send(output.clone())
        .await
        .expect("the stream reads");
    assert_eq!(stream.output().recv().await, Ok(output));
    for input in [
        TerminalInput::Typed(b"fix the tests\r".to_vec()),
        TerminalInput::Resize {
            cols: 120,
            rows: 40,
        },
    ] {
        stream
            .input()
            .send(input.clone())
            .await
            .expect("the core reads");
        assert_eq!(attached.input.recv().await, Ok(input));
    }

    drop(stream);
    assert!(attached.is_detached.get());
}

/// The Agent tab's shell card.
fn shell(model: &HostModel) -> ShellCard {
    model.agent_tab().expect("a session is selected").shell
}

fn shell_terminal(launch: u32) -> TerminalId {
    TerminalId {
        session: "shop/feat-cart".to_owned(),
        kind: TerminalKind::Shell,
        launch,
    }
}

#[glib::async_test]
async fn opening_the_shell_starts_it_once_in_this_host_run() {
    let (core, model) = running(None).await;
    let shell_card = shell(&model);
    assert_eq!(shell_card.state, "not started");
    assert_eq!(shell_card.terminal, None);

    model.open_shell().await;
    model.open_shell().await;

    assert_eq!(*core.calls.borrow(), ["start-shell shop/feat-cart"]);
    let shell_card = shell(&model);
    assert_eq!(shell_card.state, "running");
    assert!(shell_card.is_running);
    assert_eq!(shell_card.notice, None);
    assert!(!shell_card.offers_new_shell);
    assert_eq!(shell_card.terminal, Some(shell_terminal(0)));
}

#[glib::async_test]
async fn a_shell_that_exited_stays_exited_until_new_shell() {
    let (core, model) = running(None).await;
    model.open_shell().await;
    let mut session = core.session("shop/feat-cart").expect("the core has it");
    session.shell = exited(0);
    *core.sessions.borrow_mut() = vec![session];
    model.refresh().await;

    model.open_shell().await;

    let shell_card = shell(&model);
    assert_eq!(shell_card.notice.as_deref(), Some("Shell exited (code 0)"));
    assert!(shell_card.offers_new_shell);
    assert_eq!(shell_card.terminal, Some(shell_terminal(0)));

    model.new_shell().await;
    core.send(EventView::ShellStarted {
        session: "shop/feat-cart".to_owned(),
        pid: 4401,
    });
    glib::timeout_future(SETTLE).await;

    assert_eq!(
        *core.calls.borrow(),
        ["start-shell shop/feat-cart", "new-shell shop/feat-cart"]
    );
    assert_eq!(shell(&model).terminal, Some(shell_terminal(1)));
}

#[glib::async_test]
async fn a_shell_the_core_refuses_shows_why_and_starts_once_the_status_changes() {
    let (core, model) = running(None).await;
    core.set_status("shop/feat-cart", SessionStatus::Creating);
    model.refresh().await;
    *core.shell_refusal.borrow_mut() = Some(invalid("feat-cart is still being set up"));

    model.open_shell().await;
    // The open panel, as the core reports changes: nothing changed the session's status.
    model.retry_shell().await;

    assert_eq!(
        shell(&model).problem.as_deref(),
        Some("feat-cart is still being set up")
    );
    assert_eq!(*core.calls.borrow(), ["start-shell shop/feat-cart"]);

    *core.shell_refusal.borrow_mut() = None;
    core.set_status("shop/feat-cart", SessionStatus::Running);
    model.refresh().await;
    model.retry_shell().await;

    assert_eq!(
        *core.calls.borrow(),
        ["start-shell shop/feat-cart", "start-shell shop/feat-cart"]
    );
    assert_eq!(shell(&model).problem, None);
    assert_eq!(shell(&model).terminal, Some(shell_terminal(0)));
}

#[glib::async_test]
async fn opening_the_shell_again_tries_again_after_a_refusal() {
    let (core, model) = running(None).await;
    *core.shell_refusal.borrow_mut() = Some(invalid("the checkout folder is missing"));
    model.open_shell().await;

    *core.shell_refusal.borrow_mut() = None;
    model.open_shell().await;

    assert_eq!(
        *core.calls.borrow(),
        ["start-shell shop/feat-cart", "start-shell shop/feat-cart"]
    );
    assert_eq!(shell(&model).problem, None);
}

#[glib::async_test]
async fn the_tab_attaches_to_the_shell_through_the_core() {
    let (core, model) = running(None).await;
    model.open_shell().await;
    let terminal = shell(&model).terminal.expect("the shell runs");

    let _stream = model
        .attach_terminal(&terminal)
        .await
        .expect("the core attaches it");

    assert_eq!(
        core.calls.borrow().last().map(String::as_str),
        Some("attach shop/feat-cart shell")
    );
}

#[glib::async_test]
async fn an_action_the_card_doesnt_offer_does_nothing() {
    let (core, model) = running(agent(TerminalRunView::Running { pid: 4343 }, None)).await;

    model.act_on_agent(AgentAction::Resume).await;

    assert!(core.calls.borrow().is_empty());
}

/// The model of `running`, with the session `feat-cart` as `change` makes it.
async fn running_with(
    agent: impl Into<Option<SessionAgentView>>,
    change: impl FnOnce(&mut SessionView),
) -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let mut session = worktree_session("shop", "feat-cart", SessionStatus::Running);
    session.agent = agent.into();
    change(&mut session);
    core.add_session(session);
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session("shop/feat-cart".to_owned()));
    (core, model)
}

#[glib::async_test]
async fn a_worktree_sessions_summary_lists_its_processes_and_its_session_database() {
    let (_core, model) = running_with(None, |session| {
        session.processes.push(ProcessView {
            name: "queue".to_owned(),
            port: 41001,
            command: None,
            state: ProcessStateView::Stopped,
            pid: None,
        });
        session.owned.push(OwnedView {
            kind: "database".to_owned(),
            name: "/home/dev/.dailies/databases/shop/feat-cart.sqlite".to_owned(),
        });
    })
    .await;

    let summary = model
        .agent_tab()
        .and_then(|tab| tab.summary)
        .expect("a worktree session has a summary");
    let processes: Vec<_> = summary
        .processes
        .iter()
        .map(|process| {
            (
                process.name.as_str(),
                process.port,
                process.state.as_str(),
                process.colour,
            )
        })
        .collect();
    assert_eq!(
        processes,
        [
            ("web", 41000, "Running", StateColour::Green),
            ("queue", 41001, "Stopped", StateColour::Grey),
        ]
    );
    assert_eq!(summary.processes[0].label(), "web, Running, port 41000");
    let database = summary
        .database
        .expect("the session has a session database");
    assert_eq!(database.name, "feat-cart.sqlite");
    assert_eq!(
        database.path,
        "/home/dev/.dailies/databases/shop/feat-cart.sqlite"
    );
}

#[glib::async_test]
async fn a_summary_without_a_session_database_lists_only_its_processes() {
    let (_core, model) = running(None).await;

    let summary = model
        .agent_tab()
        .and_then(|tab| tab.summary)
        .expect("a worktree session has a summary");
    assert_eq!(summary.processes.len(), 1);
    assert_eq!(summary.database, None);
}

#[glib::async_test]
async fn a_single_session_has_no_summary() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    core.add_session(single_session("shop", "Claude Code"));
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session("shop/claude-code-on-main".to_owned()));

    let tab = model.agent_tab().expect("a session is selected");
    assert_eq!(tab.summary, None);
}

/// A worktree session whose setup failed with `composer install exited with 1`.
fn failed(session: &mut SessionView) {
    session.status = Some(SessionStatus::Failed);
    session.problem = Some("composer install exited with 1".to_owned());
}

#[glib::async_test]
async fn a_failed_setup_shows_why_and_offers_start_agent_anyway_while_the_agent_hasnt_started() {
    let (core, model) = running_with(agent(TerminalRunView::NotStarted, None), failed).await;

    let failure = model
        .agent_tab()
        .and_then(|tab| tab.setup_failure)
        .expect("its setup failed");
    assert_eq!(
        failure.message.as_deref(),
        Some("composer install exited with 1")
    );
    assert!(failure.offers_start);
    assert_eq!(failure.problem, None);
    // Once, in the box: the card offers no Start agent of its own.
    let card = model
        .agent_tab()
        .and_then(|tab| tab.agent)
        .expect("the session has an agent");
    assert_eq!(card.actions, []);

    model.act_on_agent(AgentAction::Start).await;

    assert_eq!(*core.calls.borrow(), ["start-agent shop/feat-cart"]);
    let failure = model
        .agent_tab()
        .and_then(|tab| tab.setup_failure)
        .expect("its setup failed");
    assert!(!failure.offers_start);
}

#[glib::async_test]
async fn a_refused_start_shows_in_the_setup_failed_box() {
    let (core, model) = running_with(agent(TerminalRunView::NotStarted, None), failed).await;
    core.agent_refusal
        .replace(Some(invalid("the worktree is missing")));

    model.act_on_agent(AgentAction::Start).await;

    let tab = model.agent_tab().expect("a session is selected");
    let failure = tab.setup_failure.expect("its setup failed");
    assert_eq!(failure.problem.as_deref(), Some("the worktree is missing"));
    assert!(failure.offers_start);
    // Once, in the box.
    assert_eq!(tab.agent.expect("the session has an agent").problem, None);
}

#[glib::async_test]
async fn a_session_whose_setup_didnt_fail_has_no_setup_failed_box() {
    let (_core, model) = running_with(agent(TerminalRunView::NotStarted, None), |session| {
        session.problem =
            Some("web crashed (exit status: 1); it starts again on its own".to_owned());
    })
    .await;

    let tab = model.agent_tab().expect("a session is selected");
    assert_eq!(tab.setup_failure, None);
}
