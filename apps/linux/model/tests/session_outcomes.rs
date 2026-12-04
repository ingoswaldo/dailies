//! The selected session's header against a fake core, with sessions and events built by
//! hand: where the session sits and its mode, the outcomes it offers, what Stop and End ask
//! first, what Stop, Start and End do, the setup progress the core's events report, and a
//! single session's info bar.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;
use std::time::Duration;

use dailies_core::view_models::{EventView, SessionStatus};
use dailies_linux_model::{
    HostModel, OutcomeConfirmation, Selection, SessionHeader, SessionOutcome, SidebarItem,
};
use gio::prelude::*;

use crate::fake::{FakeCore, invalid, project, single_session, with_agent, worktree_session};

/// Long enough for an event to reach the model and its refresh to read the core.
const SETTLE: Duration = Duration::from_millis(400);

/// A model running on a core with the project `shop`, its running worktree session
/// `feat-cart`, whose agent Claude Code runs, and its single session `Claude Code on
/// main`, with `selected` selected.
async fn running(selected: &str) -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let mut session = with_agent(
        worktree_session("shop", "feat-cart", SessionStatus::Running),
        "Claude Code",
    );
    session.url = Some("https://feat-cart.shop.localhost:7443".to_owned());
    core.add_session(session);
    core.add_session(single_session("shop", "Claude Code"));
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session(selected.to_owned()));
    (core, model)
}

/// The header of the selected session.
fn header(model: &HostModel) -> SessionHeader {
    model.session_header().expect("a session is selected")
}

/// The header's outcomes, as `<title>` or `<title> (disabled)`, with their tooltips.
fn outcomes(model: &HostModel) -> Vec<String> {
    header(model)
        .outcomes
        .iter()
        .map(|offered| {
            let disabled = if offered.is_enabled {
                ""
            } else {
                " (disabled)"
            };
            format!("{}{disabled}: {}", offered.title, offered.tooltip)
        })
        .collect()
}

/// Answers every confirmation with `answer`, and keeps what they asked.
fn answering(
    answer: bool,
) -> (
    Rc<RefCell<Vec<OutcomeConfirmation>>>,
    impl Fn(OutcomeConfirmation) -> std::future::Ready<bool>,
) {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let kept = Rc::clone(&asked);
    (asked, move |confirmation| {
        kept.borrow_mut().push(confirmation);
        ready(answer)
    })
}

/// The sidebar's session rows, as `<session>: <state>`.
fn sessions(model: &HostModel) -> Vec<String> {
    model
        .sidebar()
        .iter::<SidebarItem>()
        .map(|item| item.expect("the sidebar lists sidebar items"))
        .filter_map(|item| Some(format!("{}: {}", item.session()?, item.state()?)))
        .collect()
}

#[glib::async_test]
async fn a_running_worktree_sessions_header_offers_keep_stop_and_cut() {
    let (_core, model) = running("shop/feat-cart").await;

    let header = header(&model);
    assert_eq!(header.name, "feat-cart");
    assert_eq!(header.state, "Running");
    assert_eq!(header.setup, None);
    assert_eq!(
        outcomes(&model),
        [
            "Keep\u{2026}: Merge the branch into its base branch, then clean up",
            "Stop\u{2026}: Stop the agent and the environment, keeping the worktree, branch and \
          session database",
            "Cut\u{2026}: Remove the session and everything Dailies created for it, without \
             merging"
        ]
    );
}

#[glib::async_test]
async fn home_has_no_session_header() {
    let (_core, model) = running("shop/feat-cart").await;

    model.select(&Selection::Home);

    assert_eq!(model.session_header(), None);
}

#[glib::async_test]
async fn stop_asks_with_what_stops_then_the_session_offers_start() {
    let (core, model) = running("shop/feat-cart").await;
    let (asked, ask) = answering(true);

    let done = model.choose(SessionOutcome::Stop, ask).await;

    assert_eq!(done.as_deref(), Some("Stopped feat-cart"));
    let asked = asked.borrow();
    let [confirmation] = asked.as_slice() else {
        panic!("Stop asks once: {asked:?}");
    };
    assert_eq!(confirmation.heading, "Stop feat-cart?");
    assert_eq!(confirmation.body, "This stops:");
    assert_eq!(
        confirmation.lines,
        [
            "Its agent, Claude Code, and its terminal output is lost",
            "Its processes: web",
            "Its session URL feat-cart.shop.localhost:7443, which stops answering",
        ]
    );
    assert_eq!(
        confirmation.note.as_deref(),
        Some(
            "The worktree, branch and session database are kept. Start brings the \
             environment back; the agent starts from its Agent tab."
        )
    );
    assert_eq!(confirmation.confirm, "Stop");
    assert!(!confirmation.is_destructive);
    assert_eq!(*core.calls.borrow(), ["stop shop/feat-cart"]);
    assert_eq!(header(&model).state, "Stopped");
    assert_eq!(
        outcomes(&model),
        [
            "Keep\u{2026}: Merge the branch into its base branch, then clean up",
            "Start: Start the environment again; the agent starts from its Agent tab",
            "Cut\u{2026}: Remove the session and everything Dailies created for it, without \
             merging",
        ]
    );
    assert!(sessions(&model).contains(&"shop/feat-cart: Stopped".to_owned()));
}

#[glib::async_test]
async fn a_stop_the_user_cancels_stops_nothing() {
    let (core, model) = running("shop/feat-cart").await;
    let (_asked, ask) = answering(false);

    let done = model.choose(SessionOutcome::Stop, ask).await;

    assert_eq!(done, None);
    assert!(core.calls.borrow().is_empty());
    assert_eq!(header(&model).state, "Running");
}

#[glib::async_test]
async fn start_starts_a_stopped_session_without_asking() {
    let (core, model) = running("shop/feat-cart").await;
    core.set_status("shop/feat-cart", SessionStatus::Stopped);
    model.refresh().await;
    let (asked, ask) = answering(false);

    let done = model.choose(SessionOutcome::Start, ask).await;

    assert_eq!(done.as_deref(), Some("Started feat-cart"));
    assert!(asked.borrow().is_empty());
    assert_eq!(*core.calls.borrow(), ["start shop/feat-cart"]);
    assert_eq!(header(&model).state, "Running");
    assert_eq!(outcomes(&model).len(), 3);
    assert!(outcomes(&model)[1].starts_with("Stop\u{2026}"));
}

#[glib::async_test]
async fn an_outcome_the_session_doesnt_offer_does_nothing() {
    let (core, model) = running("shop/feat-cart").await;
    let (asked, ask) = answering(true);

    let done = model.choose(SessionOutcome::Start, ask).await;

    assert_eq!(done, None);
    assert!(asked.borrow().is_empty());
    assert!(core.calls.borrow().is_empty());
}

#[glib::async_test]
async fn ending_a_single_session_asks_then_it_leaves_dailies() {
    let (core, model) = running("shop/claude-code-on-main").await;
    assert_eq!(
        outcomes(&model),
        ["End\u{2026}: Stop the agent and leave the main checkout exactly as it is"]
    );
    let (asked, ask) = answering(true);

    let done = model.choose(SessionOutcome::End, ask).await;

    assert_eq!(done.as_deref(), Some("Ended Claude Code on main"));
    let confirmation = asked.borrow()[0].clone();
    assert_eq!(confirmation.heading, "End Claude Code on main?");
    assert_eq!(
        confirmation.lines,
        [
            "Its agent stops and its terminal output is lost.",
            "The session leaves Dailies.",
            "The main checkout /code/shop stays exactly as it is: its files, branch and \
             uncommitted changes.",
        ]
    );
    assert_eq!(confirmation.confirm, "End");
    assert!(confirmation.is_destructive);
    assert_eq!(*core.calls.borrow(), ["end shop/claude-code-on-main"]);
    assert_eq!(model.selection(), Selection::Home);
    assert_eq!(sessions(&model), ["shop/feat-cart: Running"]);
}

#[glib::async_test]
async fn a_refused_outcome_shows_the_cores_refusal_on_the_header() {
    let (core, model) = running("shop/feat-cart").await;
    *core.outcome_refusal.borrow_mut() = Some(invalid("a before_start hook failed"));
    let (_asked, ask) = answering(true);

    let done = model.choose(SessionOutcome::Stop, ask).await;

    assert_eq!(done, None);
    let header = header(&model);
    assert_eq!(
        header.outcome_problem.as_deref(),
        Some("a before_start hook failed")
    );
    assert!(header.outcomes.iter().all(|offered| offered.is_enabled));
}

#[glib::async_test]
async fn a_session_being_set_up_shows_the_setup_step_the_core_reports() {
    let (core, model) = running("shop/feat-cart").await;
    core.add_session(with_agent(
        worktree_session("shop", "feat-search", SessionStatus::Creating),
        "Claude Code",
    ));
    model.refresh().await;
    model.select(&Selection::Session("shop/feat-search".to_owned()));
    assert_eq!(
        header(&model).setup.as_deref(),
        Some(
            "Setting up the environment: files, dependencies, database and processes. \
             Claude Code starts once it's ready."
        )
    );
    // Keep and Cut wait for the setup.
    assert_eq!(
        outcomes(&model),
        [
            "Keep\u{2026} (disabled): Still being set up",
            "Cut\u{2026} (disabled): Still being set up"
        ]
    );

    core.send(EventView::SetupStepStarted {
        session: "shop/feat-search".to_owned(),
        position: 0,
        label: "Copying and linking files".to_owned(),
        detail: String::new(),
    });
    glib::timeout_future(SETTLE).await;
    assert_eq!(
        header(&model).setup.as_deref(),
        Some(
            "Setting up the environment: Copying and linking files\u{2026} Claude Code \
             starts once it's ready."
        )
    );

    core.set_status("shop/feat-search", SessionStatus::Running);
    core.send(EventView::SessionStatusChanged {
        session: "shop/feat-search".to_owned(),
        status: SessionStatus::Running,
    });
    glib::timeout_future(SETTLE).await;
    let header = header(&model);
    assert_eq!(header.setup, None);
    assert_eq!(header.state, "Running");
    assert!(outcomes(&model)[1].starts_with("Stop\u{2026}"));
}

#[glib::async_test]
async fn a_worktree_sessions_header_says_where_it_sits_and_its_mode() {
    let (_core, model) = running("shop/feat-cart").await;

    let header = header(&model);
    assert_eq!(header.crumb, "shop / worktree session \u{b7} base branch");
    assert_eq!(header.crumb_branch.as_deref(), Some("main"));
    assert_eq!(header.mode, "Worktree");
    assert_eq!(header.detail, "Claude Code");
    assert_eq!(header.info, None);
}

#[glib::async_test]
async fn a_single_sessions_header_names_the_main_checkouts_branch() {
    let (_core, model) = running("shop/claude-code-on-main").await;

    let header = header(&model);
    assert_eq!(
        header.crumb,
        "shop / single session \u{b7} in the main checkout on"
    );
    assert_eq!(header.crumb_branch.as_deref(), Some("main"));
    assert_eq!(header.mode, "Single");
}

#[glib::async_test]
async fn a_single_session_says_it_has_no_environment_of_its_own_and_what_end_does() {
    let (_core, model) = running("shop/claude-code-on-main").await;

    assert_eq!(
        header(&model).info.as_deref(),
        Some(
            "No environment of its own: the agent works in /code/shop, which you run \
             yourself. End stops the agent and leaves the main checkout exactly as it is."
        )
    );
}

#[glib::async_test]
async fn a_failed_setup_shows_on_the_agent_tab_not_the_header() {
    let (core, model) = running("shop/feat-cart").await;
    let mut failed = worktree_session("shop", "feat-search", SessionStatus::Failed);
    failed.problem = Some("composer install exited with 1".to_owned());
    core.add_session(failed);
    let mut broken = worktree_session("shop", "fix-tax", SessionStatus::Running);
    broken.problem = Some("web crashed (exit status: 1); it starts again on its own".to_owned());
    core.add_session(broken);
    model.refresh().await;

    model.select(&Selection::Session("shop/feat-search".to_owned()));
    assert_eq!(header(&model).problem, None);

    // Other problems keep showing on the header.
    model.select(&Selection::Session("shop/fix-tax".to_owned()));
    assert_eq!(
        header(&model).problem.as_deref(),
        Some("web crashed (exit status: 1); it starts again on its own")
    );
}
