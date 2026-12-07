//! `HostModel` against a fake core, with view models and events built by hand: what the
//! sidebar lists, where the selection goes, and what the quit confirmation says.

#[allow(
    dead_code,
    reason = "the fake is shared with tests/home.rs, which uses what this file doesn't"
)]
mod fake;

use std::cell::Cell;
use std::rc::Rc;

use dailies_core::view_models::{
    AgentStateView, ColourFamily, EventView, QuitView, SessionStatus, SourcedStateView,
    StateSourceView,
};
use dailies_linux_model::{
    CoreError, HostModel, HostState, QuitOutcome, QuitState, QuitWhileStarting, Selection,
    SidebarItem, SidebarItemKind, StateColour,
};
use gio::prelude::*;

use crate::fake::{FakeCore, project, with_agent, with_row_state, worktree_session};

/// The sidebar's rows, as `<kind> <title> | <subtitle>`.
fn sidebar(model: &HostModel) -> Vec<String> {
    model
        .sidebar()
        .iter::<SidebarItem>()
        .map(|item| {
            let item = item.expect("the sidebar lists sidebar items");
            let kind = match item.kind() {
                SidebarItemKind::Home => "home",
                SidebarItemKind::Project => "project",
                SidebarItemKind::MainCheckout => "main",
                SidebarItemKind::Session => "session",
            };
            let row = format!("{kind} {}", item.title());
            match item.subtitle() {
                Some(subtitle) => format!("{} | {subtitle}", row.trim_end()),
                None => row.trim_end().to_owned(),
            }
        })
        .collect()
}

#[glib::async_test]
async fn the_sidebar_lists_home_then_each_project_with_its_main_checkout_and_sessions() {
    let core = FakeCore::new(vec![
        project("shop", "main", &["checkout", "cart"]),
        project("blog", "develop", &[]),
    ]);
    let model = HostModel::new();

    model.run(core).await.unwrap();

    assert_eq!(model.state(), HostState::Running);
    assert_eq!(
        sidebar(&model),
        [
            "home",
            "project shop | laravel",
            "main main",
            "session checkout | Claude Code",
            "session cart | Claude Code",
            "project blog | laravel",
            "main develop",
        ]
    );
}

#[glib::async_test]
async fn only_home_and_sessions_can_be_selected() {
    let model = HostModel::new();
    model
        .run(FakeCore::new(vec![project("shop", "main", &["checkout"])]))
        .await
        .unwrap();

    let selectable: Vec<_> = model
        .sidebar()
        .iter::<SidebarItem>()
        .map(|item| item.unwrap())
        .filter(SidebarItem::is_selectable)
        .map(|item| item.session())
        .collect();

    assert_eq!(selectable, [None, Some("shop/checkout".to_owned())]);
}

#[glib::async_test]
async fn the_sidebar_follows_the_core_once_an_event_comes_in() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();

    core.set_projects(vec![project("shop", "main", &["checkout"])]);
    core.send(EventView::SessionCreated {
        session: "shop/checkout".to_owned(),
    });
    // The event loop hands it over, then the refresh waits out the coalescing time.
    glib::timeout_future(std::time::Duration::from_millis(400)).await;

    assert_eq!(
        sidebar(&model).last().unwrap(),
        "session checkout | Claude Code"
    );
}

/// Each session row's state, as `<title>: <state> (<colour>), <mode>`, and `merged` once
/// its pull request is.
fn session_states(model: &HostModel) -> Vec<String> {
    model
        .sidebar()
        .iter::<SidebarItem>()
        .map(|item| item.expect("the sidebar lists sidebar items"))
        .filter(|item| item.kind() == SidebarItemKind::Session)
        .map(|item| {
            let colour = match item.state_colour() {
                StateColour::Red => "red",
                StateColour::Amber => "amber",
                StateColour::Green => "green",
                StateColour::Blue => "blue",
                StateColour::Grey => "grey",
            };
            let merged = if item.is_pull_request_merged() {
                ", merged"
            } else {
                ""
            };
            format!(
                "{}: {} ({colour}), {}{merged}",
                item.title(),
                item.state().unwrap_or_default(),
                item.mode().unwrap_or_default()
            )
        })
        .collect()
}

/// The agent of `session` is now in `state`, as the host says.
fn agent_state_changed(session: &str, state: AgentStateView) -> EventView {
    EventView::AgentStateChanged {
        session: session.to_owned(),
        state: Some(SourcedStateView {
            state,
            source: StateSourceView::Hooks,
        }),
    }
}

#[glib::async_test]
async fn each_session_row_shows_the_state_the_core_gives_it() {
    let shop = project("shop", "main", &["checkout", "cart", "search", "login"]);
    let shop = with_row_state(shop, "cart", "Setting up", ColourFamily::Grey);
    let shop = with_row_state(shop, "search", "Crashing", ColourFamily::Red);
    let mut shop = with_row_state(shop, "login", "Needs input (guess)", ColourFamily::Amber);
    shop.sessions[0].is_pull_request_merged = true;
    let model = HostModel::new();

    model.run(FakeCore::new(vec![shop])).await.unwrap();

    assert_eq!(
        session_states(&model),
        [
            "checkout: Running (green), worktree, merged",
            "cart: Setting up (grey), worktree",
            "search: Crashing (red), worktree",
            "login: Needs input (guess) (amber), worktree",
        ]
    );
}

#[glib::async_test]
async fn a_session_row_follows_its_agent_state_once_the_event_comes_in() {
    let core = FakeCore::new(vec![project("shop", "main", &["checkout", "cart"])]);
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();

    let working = with_row_state(
        project("shop", "main", &["checkout", "cart"]),
        "checkout",
        "Working",
        ColourFamily::Blue,
    );
    core.set_projects(vec![working]);
    core.send(agent_state_changed(
        "shop/checkout",
        AgentStateView::Working,
    ));
    glib::timeout_future(std::time::Duration::from_millis(400)).await;
    assert_eq!(
        session_states(&model),
        [
            "checkout: Working (blue), worktree",
            "cart: Running (green), worktree"
        ]
    );

    let needs_input = with_row_state(
        project("shop", "main", &["checkout", "cart"]),
        "checkout",
        "Needs input",
        ColourFamily::Amber,
    );
    core.set_projects(vec![needs_input]);
    core.send(agent_state_changed(
        "shop/checkout",
        AgentStateView::NeedsInput,
    ));
    glib::timeout_future(std::time::Duration::from_millis(400)).await;
    assert_eq!(
        session_states(&model),
        [
            "checkout: Needs input (amber), worktree",
            "cart: Running (green), worktree"
        ]
    );
}

#[glib::async_test]
async fn a_session_row_follows_its_session_status_once_the_event_comes_in() {
    let core = FakeCore::new(vec![project("shop", "main", &["checkout"])]);
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();

    core.set_projects(vec![with_row_state(
        project("shop", "main", &["checkout"]),
        "checkout",
        "Crashing",
        ColourFamily::Red,
    )]);
    core.send(EventView::SessionStatusChanged {
        session: "shop/checkout".to_owned(),
        status: SessionStatus::Crashing,
    });
    glib::timeout_future(std::time::Duration::from_millis(400)).await;

    assert_eq!(
        session_states(&model),
        ["checkout: Crashing (red), worktree"]
    );
}

#[glib::async_test]
async fn a_screen_reader_reads_each_rows_name_and_a_sessions_state() {
    let shop = with_row_state(
        project("shop", "main", &["checkout", "cart"]),
        "checkout",
        "Needs input",
        ColourFamily::Amber,
    );
    let mut shop = with_row_state(shop, "cart", "Crashing", ColourFamily::Red);
    shop.sessions[1].is_pull_request_merged = true;
    let model = HostModel::new();

    model.run(FakeCore::new(vec![shop])).await.unwrap();

    let labels: Vec<String> = model
        .sidebar()
        .iter::<SidebarItem>()
        .map(|item| item.unwrap().accessible_label())
        .collect();
    assert_eq!(
        labels,
        [
            "Dailies, Home",
            "Project shop, laravel",
            "Main checkout main",
            "checkout, Needs input, Claude Code, worktree",
            "cart, Crashing, Claude Code, worktree, pull request merged, ready to Keep",
        ]
    );
}

#[glib::async_test]
async fn a_refresh_that_changes_nothing_keeps_the_sidebar_rows() {
    let core = FakeCore::new(vec![project("shop", "main", &["checkout"])]);
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();
    let changes = Rc::new(Cell::new(0));
    let counting = Rc::clone(&changes);
    model
        .sidebar()
        .connect_items_changed(move |_, _, _, _| counting.set(counting.get() + 1));

    model.refresh().await;
    assert_eq!(changes.get(), 0);

    core.set_projects(vec![with_row_state(
        project("shop", "main", &["checkout"]),
        "checkout",
        "Stopped",
        ColourFamily::Grey,
    )]);
    model.refresh().await;
    assert_eq!(changes.get(), 1);
}

#[glib::async_test]
async fn a_selected_session_that_is_cut_goes_back_home() {
    let core = FakeCore::new(vec![project("shop", "main", &["checkout", "cart"])]);
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();
    model.select(&Selection::Session("shop/checkout".to_owned()));

    core.set_projects(vec![project("shop", "main", &["cart"])]);
    model.refresh().await;

    assert_eq!(model.selection(), Selection::Home);
    assert_eq!(model.selected_session(), None);
}

#[glib::async_test]
async fn a_selected_session_stays_selected_while_another_is_cut() {
    let core = FakeCore::new(vec![project("shop", "main", &["checkout", "cart"])]);
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();
    model.select(&Selection::Session("shop/checkout".to_owned()));

    core.set_projects(vec![project("shop", "main", &["checkout"])]);
    model.refresh().await;

    assert_eq!(
        model.selection(),
        Selection::Session("shop/checkout".to_owned())
    );
}

#[glib::async_test]
async fn a_session_selected_before_the_core_lists_it_stays_selected() {
    // Just created: the read that follows may still be older than the session.
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();
    model.select(&Selection::Session("shop/checkout".to_owned()));

    model.refresh().await;

    assert_eq!(
        model.selection(),
        Selection::Session("shop/checkout".to_owned())
    );
}

#[glib::async_test]
async fn quitting_while_nothing_runs_doesnt_ask() {
    let model = HostModel::new();
    model.run(FakeCore::new(Vec::new())).await.unwrap();

    assert_eq!(model.quit_confirmation().await, None);
}

#[glib::async_test]
async fn the_quit_confirmation_lists_each_session_and_what_of_it_stops() {
    let core = FakeCore::new(Vec::new());
    *core.quit_stops.borrow_mut() = Ok(QuitView {
        sessions: vec![
            with_agent(
                worktree_session("shop", "checkout", SessionStatus::Running),
                "Claude Code",
            ),
            worktree_session("shop", "cart", SessionStatus::Creating),
            worktree_session("blog", "drafts", SessionStatus::Stopped),
        ],
    });
    let model = HostModel::new();
    model.run(core).await.unwrap();

    let confirmation = model.quit_confirmation().await.unwrap();

    assert_eq!(confirmation.heading, "Quit Dailies and stop 3 sessions?");
    assert_eq!(
        confirmation.body,
        "Their processes stop now and start again when you open Dailies. Their agents stop \
         and don't start again on their own. A setup still running stops, and its session \
         fails."
    );
    assert_eq!(
        confirmation.sessions,
        [
            "shop/checkout: web, agent Claude Code",
            "shop/cart: its setup",
            "blog/drafts",
        ]
    );
}

#[glib::async_test]
async fn the_quit_confirmation_of_one_session_without_an_agent_says_only_its_processes_stop() {
    let core = FakeCore::new(Vec::new());
    *core.quit_stops.borrow_mut() = Ok(QuitView {
        sessions: vec![worktree_session(
            "shop",
            "checkout",
            SessionStatus::Crashing,
        )],
    });
    let model = HostModel::new();
    model.run(core).await.unwrap();

    let confirmation = model.quit_confirmation().await.unwrap();

    assert_eq!(confirmation.heading, "Quit Dailies and stop 1 session?");
    assert_eq!(
        confirmation.body,
        "Their processes stop now and start again when you open Dailies."
    );
    assert_eq!(confirmation.sessions, ["shop/checkout: web"]);
}

#[glib::async_test]
async fn when_the_core_cant_say_what_runs_quitting_still_asks() {
    let core = FakeCore::new(Vec::new());
    *core.quit_stops.borrow_mut() = Err(CoreError::Stopped);
    let model = HostModel::new();
    model.run(core).await.unwrap();

    let confirmation = model.quit_confirmation().await.unwrap();

    assert_eq!(confirmation.heading, "Quit Dailies?");
    assert_eq!(
        confirmation.body,
        "Dailies couldn't list what is running (the Dailies host has stopped). Quitting stops \
         every session."
    );
}

/// A core with one running session, so quitting asks.
fn core_with_a_running_session() -> Rc<FakeCore> {
    let core = FakeCore::new(Vec::new());
    *core.quit_stops.borrow_mut() = Ok(QuitView {
        sessions: vec![worktree_session("shop", "checkout", SessionStatus::Running)],
    });
    core
}

#[glib::async_test]
async fn confirming_the_quit_stops_the_host() {
    let core = core_with_a_running_session();
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();

    let outcome = model
        .quit(|confirmation| async move {
            assert_eq!(confirmation.sessions, ["shop/checkout: web"]);
            true
        })
        .await;

    assert_eq!(outcome, QuitOutcome::Stopped);
    assert_eq!(model.quit_state(), QuitState::Stopped);
    assert_eq!(core.shutdowns.get(), 1);
}

#[glib::async_test]
async fn cancelling_the_quit_keeps_everything_running_and_the_next_quit_asks_again() {
    let core = core_with_a_running_session();
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();

    let outcome = model.quit(|_| async { false }).await;

    assert_eq!(outcome, QuitOutcome::Cancelled);
    assert_eq!(model.quit_state(), QuitState::NotAsked);
    assert_eq!(model.state(), HostState::Running);
    assert_eq!(core.shutdowns.get(), 0);
    let asked = Rc::new(Cell::new(false));
    let asking = Rc::clone(&asked);
    model
        .quit(|_| async move {
            asking.set(true);
            true
        })
        .await;
    assert!(asked.get());
}

#[glib::async_test]
async fn quitting_while_nothing_runs_stops_the_host_without_asking() {
    let core = FakeCore::new(Vec::new());
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();

    let outcome = model
        .quit(|_| async { panic!("asked although nothing runs") })
        .await;

    assert_eq!(outcome, QuitOutcome::Stopped);
    assert_eq!(core.shutdowns.get(), 1);
}

#[glib::async_test]
async fn a_second_quit_while_the_confirmation_is_up_doesnt_ask_again() {
    let core = core_with_a_running_session();
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();
    let (answer, answered) = async_channel::bounded::<bool>(1);
    let first = glib::spawn_future_local(glib::clone!(
        #[strong]
        model,
        async move {
            model
                .quit(|_| async move { answered.recv().await.unwrap() })
                .await
        }
    ));
    glib::timeout_future(std::time::Duration::from_millis(50)).await;
    assert_eq!(model.quit_state(), QuitState::Asking);

    let second = model
        .quit(|_| async { panic!("asked a second time") })
        .await;
    answer.send(true).await.unwrap();

    assert_eq!(second, QuitOutcome::Pending);
    assert_eq!(first.await.unwrap(), QuitOutcome::Stopped);
    assert_eq!(core.shutdowns.get(), 1);
}

#[glib::async_test]
async fn quitting_without_asking_stops_the_host_even_while_the_confirmation_is_up() {
    let core = core_with_a_running_session();
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();
    let (_answer, answered) = async_channel::bounded::<bool>(1);
    let _asking = glib::spawn_future_local(glib::clone!(
        #[strong]
        model,
        async move {
            model
                .quit(|_| async move { answered.recv().await.unwrap_or(false) })
                .await
        }
    ));
    glib::timeout_future(std::time::Duration::from_millis(50)).await;

    assert_eq!(model.quit_without_asking().await, QuitOutcome::Stopped);
    assert_eq!(core.shutdowns.get(), 1);
}

#[glib::async_test]
async fn a_quit_while_the_host_starts_waits_until_it_has() {
    let model = HostModel::new();

    assert_eq!(model.quit(|_| async { true }).await, QuitOutcome::Pending);
    assert_eq!(
        model.take_quit_while_starting(),
        Some(QuitWhileStarting::Ask)
    );
    assert_eq!(model.take_quit_while_starting(), None);

    model.quit(|_| async { true }).await;
    assert_eq!(model.quit_without_asking().await, QuitOutcome::Pending);
    assert_eq!(
        model.take_quit_while_starting(),
        Some(QuitWhileStarting::WithoutAsking)
    );
}

#[glib::async_test]
async fn shutting_down_stops_the_host_once() {
    let core = FakeCore::new(Vec::new());
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();

    model.shutdown().await;
    model.shutdown().await;

    assert_eq!(core.shutdowns.get(), 1);
}
