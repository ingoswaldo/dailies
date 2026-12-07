//! The selected session's Environment tab against a fake core, with process states built
//! by hand: the processes it lists and their process states as events change them, which
//! of Restart, Stop and Start each state offers, what they ask of the core, and the logs
//! it follows.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;
use std::time::Duration;

use dailies_core::view_models::{
    EventView, LogLineView, LogSource, ProcessStateView, ProcessView, SessionStatus,
};
use dailies_linux_model::{
    EnvironmentAction, EnvironmentTab, HostModel, LogLine, ProcessAction, ProcessRow, Selection,
    StateColour,
};

use crate::fake::{FakeCore, invalid, project, single_session, worktree_session};

/// Long enough for an event to reach the model and its refresh to read the core.
const SETTLE: Duration = Duration::from_millis(400);

fn process(name: &str, port: u16, state: ProcessStateView) -> ProcessView {
    ProcessView {
        name: name.to_owned(),
        port,
        command: Some(format!("php artisan {name} --port={port}")),
        pid: (state == ProcessStateView::Running).then_some(4242),
        state,
    }
}

/// A model running on a core with the project `shop` and its worktree session `feat-cart`
/// in `status`, with `processes`, and the session selected.
async fn selected(status: SessionStatus, processes: Vec<ProcessView>) -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let mut session = worktree_session("shop", "feat-cart", status);
    session.processes = processes;
    core.add_session(session);
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session("shop/feat-cart".to_owned()));
    glib::timeout_future(SETTLE).await;
    (core, model)
}

fn tab(model: &HostModel) -> EnvironmentTab {
    model
        .environment_tab()
        .expect("a worktree session is selected")
}

fn row(model: &HostModel, name: &str) -> ProcessRow {
    tab(model)
        .processes
        .into_iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("the tab lists {name}"))
}

#[glib::async_test]
async fn a_running_sessions_tab_lists_its_processes_with_their_states() {
    let (_core, model) = selected(
        SessionStatus::Running,
        vec![
            process("web", 41000, ProcessStateView::Running),
            process("queue", 41001, ProcessStateView::Stopped),
        ],
    )
    .await;

    let tab = tab(&model);
    assert_eq!(tab.session, "shop/feat-cart");
    let names: Vec<&str> = tab.processes.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["web", "queue"]);
    let web = row(&model, "web");
    assert_eq!(web.state, "Running");
    assert_eq!(web.colour, StateColour::Green);
    assert_eq!(web.command, "php artisan web --port=41000");
    assert_eq!(web.port, 41000);
    assert_eq!(web.note, None);
    let queue = row(&model, "queue");
    assert_eq!(queue.state, "Stopped");
    assert_eq!(queue.colour, StateColour::Grey);
}

fn crashed() -> ProcessStateView {
    ProcessStateView::Crashed {
        status: "exit status: 1".to_owned(),
        crashes: 3,
        restart_in_ms: 4000,
        last_line: Some("PHP Fatal error".to_owned()),
    }
}

fn gave_up() -> ProcessStateView {
    ProcessStateView::GaveUp {
        status: "command not found".to_owned(),
        last_line: None,
    }
}

#[glib::async_test]
async fn events_change_the_process_states_it_shows() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![
            process("web", 41000, ProcessStateView::Running),
            process("vite", 41001, ProcessStateView::Running),
        ],
    )
    .await;

    core.set_process("shop/feat-cart", "web", crashed());
    core.send(EventView::ProcessCrashed {
        session: "shop/feat-cart".to_owned(),
        process: "web".to_owned(),
        status: "exit status: 1".to_owned(),
        crashes: 3,
        restart_in_ms: 4000,
    });
    core.set_process("shop/feat-cart", "vite", gave_up());
    core.send(EventView::ProcessGaveUp {
        session: "shop/feat-cart".to_owned(),
        process: "vite".to_owned(),
        status: "command not found".to_owned(),
    });
    glib::timeout_future(SETTLE).await;

    let web = row(&model, "web");
    assert_eq!(web.state, "Crashed");
    assert_eq!(web.colour, StateColour::Red);
    assert_eq!(
        web.note.as_deref(),
        Some("Crashed 3 times in a row (exit status: 1) \u{b7} starts again on its own")
    );
    let vite = row(&model, "vite");
    assert_eq!(vite.state, "Gave up");
    assert_eq!(vite.colour, StateColour::Red);
    assert_eq!(
        vite.note.as_deref(),
        Some("Gave up (command not found) \u{b7} Start to try again")
    );

    core.set_process("shop/feat-cart", "web", ProcessStateView::Running);
    core.send(EventView::ProcessStarted {
        session: "shop/feat-cart".to_owned(),
        process: "web".to_owned(),
        pid: 4243,
    });
    glib::timeout_future(SETTLE).await;

    let web = row(&model, "web");
    assert_eq!(web.state, "Running");
    assert_eq!(web.note, None);
}

#[glib::async_test]
async fn events_of_another_session_dont_read_its_environment_again() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![process("web", 41000, ProcessStateView::Running)],
    )
    .await;
    core.add_session(worktree_session(
        "shop",
        "feat-search",
        SessionStatus::Running,
    ));
    let reads = core.environment_reads();

    core.send(EventView::ProcessStarted {
        session: "shop/feat-search".to_owned(),
        process: "web".to_owned(),
        pid: 4300,
    });
    glib::timeout_future(SETTLE).await;

    assert_eq!(core.environment_reads(), reads);
    assert_eq!(row(&model, "web").state, "Running");
}

/// The actions the row of `name` offers, by title.
fn offered(model: &HostModel, name: &str) -> Vec<String> {
    let row = row(model, name);
    row.actions
        .iter()
        .map(|action| action.title(&row.name))
        .collect()
}

#[glib::async_test]
async fn each_process_state_offers_restart_and_stop_or_start() {
    let (_core, model) = selected(
        SessionStatus::Crashing,
        vec![
            process("web", 41000, ProcessStateView::Running),
            process("queue", 41001, crashed()),
            process("vite", 41002, gave_up()),
            process("worker", 41003, ProcessStateView::Stopped),
        ],
    )
    .await;

    assert_eq!(
        row(&model, "web").actions,
        [ProcessAction::Restart, ProcessAction::Stop]
    );
    assert_eq!(offered(&model, "web"), ["Restart web", "Stop web"]);
    // A crashed process starts again on its own: Stop keeps it down.
    assert_eq!(offered(&model, "queue"), ["Restart queue", "Stop queue"]);
    assert_eq!(offered(&model, "vite"), ["Restart vite", "Start vite"]);
    assert_eq!(
        offered(&model, "worker"),
        ["Restart worker", "Start worker"]
    );
    assert!(tab(&model).processes.iter().all(|row| row.can_act));
    assert!(tab(&model).is_up);
}

#[glib::async_test]
async fn a_stopped_environments_processes_cant_be_acted_on_and_have_no_logs() {
    let mut web = process("web", 41000, ProcessStateView::Stopped);
    web.command = None;
    let (_core, model) = selected(SessionStatus::Stopped, vec![web]).await;

    let tab = tab(&model);
    assert!(!tab.is_up);
    assert_eq!(
        tab.logs_notice.as_deref(),
        Some("Logs are kept only while the environment runs.")
    );
    let web = row(&model, "web");
    assert_eq!(web.command, "\u{2014}");
    assert_eq!(offered(&model, "web"), ["Restart web", "Start web"]);
    assert!(!web.can_act);
}

#[glib::async_test]
async fn a_tab_without_processes_says_why() {
    let (core, model) = selected(SessionStatus::NoProcesses, Vec::new()).await;
    assert_eq!(
        tab(&model).empty_notice.as_deref(),
        Some("No processes: the config names none.")
    );

    let mut creating = worktree_session("shop", "feat-new", SessionStatus::Creating);
    creating.processes.clear();
    core.add_session(creating);
    model.refresh().await;
    model.select(&Selection::Session("shop/feat-new".to_owned()));
    glib::timeout_future(SETTLE).await;
    assert_eq!(
        tab(&model).empty_notice.as_deref(),
        Some("No processes yet.")
    );
}

#[glib::async_test]
async fn a_single_session_has_no_environment_tab() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    core.add_session(single_session("shop", "Claude Code"));
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");

    model.select(&Selection::Session("shop/claude-code-on-main".to_owned()));
    glib::timeout_future(SETTLE).await;

    assert_eq!(model.environment_tab(), None);
    assert_eq!(core.environment_reads(), 0);
    // Its screen has no Environment tab to switch to.
    let header = model.session_header().expect("the session is selected");
    assert!(!header.has_environment);
}

#[glib::async_test]
async fn a_worktree_sessions_header_says_it_has_an_environment_tab() {
    let (_core, model) = selected(SessionStatus::Creating, Vec::new()).await;

    let header = model.session_header().expect("the session is selected");
    assert!(header.has_environment);
}

fn line(number: u64, source: LogSource, text: &str) -> LogLine {
    LogLine::from(LogLineView {
        number,
        process: "web".to_owned(),
        source,
        text: text.to_owned(),
    })
}

#[glib::async_test]
async fn restarting_a_process_shows_it_starting_until_it_runs_and_its_logs_keep_streaming() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![process("web", 41000, ProcessStateView::Running)],
    )
    .await;
    let logs = tab(&model).logs.expect("a running environment has logs");
    assert_eq!(logs.process, "web");
    let stream = model.attach_logs(&logs).await.expect("the fake has logs");
    let fake_logs = core.logs(0);
    fake_logs
        .lines
        .send(vec![line(1, LogSource::Process, "GET / 200")])
        .await
        .expect("the stream reads");
    assert_eq!(
        stream.lines().recv().await,
        Ok(vec![line(1, LogSource::Process, "GET / 200")])
    );

    let release = core.hold_process_calls();
    let restarting = glib::spawn_future_local({
        let model = model.clone();
        async move { model.act_on_process("web", ProcessAction::Restart).await }
    });
    glib::timeout_future(Duration::from_millis(20)).await;

    let web = row(&model, "web");
    assert_eq!(web.state, "Starting");
    assert_eq!(web.colour, StateColour::Blue);
    assert!(!web.can_act);
    // The core stops it first; the row says where the restart is going.
    core.send(EventView::ProcessStopped {
        session: "shop/feat-cart".to_owned(),
        process: "web".to_owned(),
        status: "signal 15 (SIGTERM)".to_owned(),
    });
    fake_logs
        .lines
        .send(vec![line(2, LogSource::Dailies, "stopped to restart")])
        .await
        .expect("the stream reads");
    glib::timeout_future(SETTLE).await;
    assert_eq!(row(&model, "web").state, "Starting");
    assert_eq!(
        stream.lines().recv().await,
        Ok(vec![line(2, LogSource::Dailies, "stopped to restart")])
    );

    core.send(EventView::ProcessStarted {
        session: "shop/feat-cart".to_owned(),
        process: "web".to_owned(),
        pid: 4243,
    });
    release.send(()).await.expect("the restart waits");
    restarting.await.expect("the restart finishes");

    let web = row(&model, "web");
    assert_eq!(web.state, "Running");
    assert_eq!(web.colour, StateColour::Green);
    assert!(web.can_act);
    assert!(
        core.calls
            .borrow()
            .contains(&"restart shop/feat-cart web".to_owned())
    );
    // Still the same logs: the widget stays attached, and they keep coming.
    assert_eq!(tab(&model).logs, Some(logs));
    assert!(!fake_logs.is_detached.get());
    fake_logs
        .lines
        .send(vec![line(
            3,
            LogSource::Process,
            "Server running on :41000",
        )])
        .await
        .expect("the stream reads");
    assert_eq!(
        stream.lines().recv().await,
        Ok(vec![line(
            3,
            LogSource::Process,
            "Server running on :41000"
        )])
    );
    drop(stream);
    assert!(fake_logs.is_detached.get());
}

#[glib::async_test]
async fn a_restart_never_shows_the_stopped_state_the_core_passed_through() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![process("web", 41000, ProcessStateView::Running)],
    )
    .await;
    let release_restart = core.hold_process_calls();
    let restarting = glib::spawn_future_local({
        let model = model.clone();
        async move { model.act_on_process("web", ProcessAction::Restart).await }
    });
    glib::timeout_future(Duration::from_millis(20)).await;
    // Midway, the core stopped it, and the model read it stopped.
    let release_read = core.hold_environment_reads();
    core.set_process("shop/feat-cart", "web", ProcessStateView::Stopped);
    core.send(EventView::ProcessStopped {
        session: "shop/feat-cart".to_owned(),
        process: "web".to_owned(),
        status: "signal 15 (SIGTERM)".to_owned(),
    });
    glib::timeout_future(SETTLE).await;
    release_read.send(()).await.expect("the read waits");
    glib::timeout_future(Duration::from_millis(20)).await;
    // Started again: the model is reading the core when the restart returns.
    core.set_process("shop/feat-cart", "web", ProcessStateView::Running);
    core.send(EventView::ProcessStarted {
        session: "shop/feat-cart".to_owned(),
        process: "web".to_owned(),
        pid: 4243,
    });
    glib::timeout_future(SETTLE).await;

    release_restart.send(()).await.expect("the restart waits");
    glib::timeout_future(Duration::from_millis(20)).await;

    assert_ne!(row(&model, "web").state, "Stopped");
    for _ in 0..2 {
        release_read.send(()).await.expect("a read waits");
    }
    restarting.await.expect("the restart finishes");
    glib::timeout_future(SETTLE).await;
    assert_eq!(row(&model, "web").state, "Running");
}

#[glib::async_test]
async fn stopping_a_process_shows_it_stopping_then_start_brings_it_back() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![process("web", 41000, ProcessStateView::Running)],
    )
    .await;

    let release = core.hold_process_calls();
    let stopping = glib::spawn_future_local({
        let model = model.clone();
        async move { model.act_on_process("web", ProcessAction::Stop).await }
    });
    glib::timeout_future(Duration::from_millis(20)).await;
    assert_eq!(row(&model, "web").state, "Stopping");
    assert_eq!(row(&model, "web").colour, StateColour::Blue);
    release.send(()).await.expect("the stop waits");
    stopping.await.expect("the stop finishes");
    assert_eq!(row(&model, "web").state, "Stopped");
    assert_eq!(offered(&model, "web"), ["Restart web", "Start web"]);

    release.send(()).await.expect("the start waits");
    model.act_on_process("web", ProcessAction::Start).await;

    assert_eq!(row(&model, "web").state, "Running");
    let calls = core.calls.borrow();
    let process_calls: Vec<&String> = calls
        .iter()
        .filter(|call| call.contains("-process "))
        .collect();
    assert_eq!(
        process_calls,
        [
            "stop-process shop/feat-cart web",
            "start-process shop/feat-cart web"
        ]
    );
}

#[glib::async_test]
async fn an_action_the_row_doesnt_offer_asks_nothing_of_the_core() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![process("web", 41000, ProcessStateView::Running)],
    )
    .await;

    model.act_on_process("web", ProcessAction::Start).await;
    model.act_on_process("queue", ProcessAction::Restart).await;

    assert!(!core.calls.borrow().iter().any(|call| call.contains("web")));
}

#[glib::async_test]
async fn a_refused_action_shows_why_until_the_next_one() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![process("web", 41000, ProcessStateView::Running)],
    )
    .await;
    core.process_refusal
        .replace(Some(invalid("shop/feat-cart isn't running")));

    model.act_on_process("web", ProcessAction::Restart).await;

    assert_eq!(
        tab(&model).problem.as_deref(),
        Some("shop/feat-cart isn't running")
    );
    assert_eq!(row(&model, "web").state, "Running");
    assert!(row(&model, "web").can_act);

    core.process_refusal.replace(None);
    model.act_on_process("web", ProcessAction::Restart).await;
    assert_eq!(tab(&model).problem, None);
}

#[glib::async_test]
async fn the_logs_follow_the_routed_process_until_another_is_chosen() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![
            process("vite", 41001, ProcessStateView::Running),
            process("web", 41000, ProcessStateView::Running),
        ],
    )
    .await;
    assert_eq!(tab(&model).shown_process.as_deref(), Some("web"));

    model.show_logs_of("vite");
    assert_eq!(tab(&model).shown_process.as_deref(), Some("vite"));
    assert_eq!(
        tab(&model).logs.map(|logs| logs.process).as_deref(),
        Some("vite")
    );

    // Kept through reads of the core, and for the session when another was selected.
    core.add_session(worktree_session(
        "shop",
        "feat-search",
        SessionStatus::Running,
    ));
    model.refresh().await;
    model.select(&Selection::Session("shop/feat-search".to_owned()));
    glib::timeout_future(SETTLE).await;
    assert_eq!(tab(&model).shown_process.as_deref(), Some("web"));
    model.select(&Selection::Session("shop/feat-cart".to_owned()));
    glib::timeout_future(SETTLE).await;
    assert_eq!(tab(&model).shown_process.as_deref(), Some("vite"));

    model.show_logs_of("nginx");
    assert_eq!(tab(&model).shown_process.as_deref(), Some("vite"));
}

#[glib::async_test]
async fn an_environment_that_stopped_and_started_again_has_new_logs() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![process("web", 41000, ProcessStateView::Running)],
    )
    .await;
    let before = tab(&model).logs.expect("a running environment has logs");

    core.set_status("shop/feat-cart", SessionStatus::Stopped);
    core.set_process("shop/feat-cart", "web", ProcessStateView::Stopped);
    core.send(EventView::SessionStatusChanged {
        session: "shop/feat-cart".to_owned(),
        status: SessionStatus::Stopped,
    });
    glib::timeout_future(SETTLE).await;
    assert_eq!(tab(&model).logs, None);

    core.set_status("shop/feat-cart", SessionStatus::Running);
    core.set_process("shop/feat-cart", "web", ProcessStateView::Running);
    core.send(EventView::SessionStatusChanged {
        session: "shop/feat-cart".to_owned(),
        status: SessionStatus::Running,
    });
    glib::timeout_future(SETTLE).await;

    let after = tab(&model).logs.expect("it runs again");
    assert_eq!(after.process, "web");
    assert_ne!(after, before);
}

#[glib::async_test]
async fn a_screen_reader_reads_each_processs_name_state_and_port() {
    let (_core, model) = selected(
        SessionStatus::Crashing,
        vec![
            process("web", 41000, ProcessStateView::Running),
            process("queue", 41001, crashed()),
        ],
    )
    .await;

    assert_eq!(row(&model, "web").label(), "web, Running, port 41000");
    assert_eq!(
        row(&model, "queue").label(),
        "queue, Crashed, port 41001, Crashed 3 times in a row (exit status: 1) \u{b7} starts \
         again on its own"
    );
}

#[glib::async_test]
async fn its_status_bar_says_how_the_environment_runs_and_where_it_comes_from() {
    let (_core, model) = selected(
        SessionStatus::Running,
        vec![process("web", 41000, ProcessStateView::Running)],
    )
    .await;

    let status = tab(&model).status;
    assert_eq!(status.headline, "Environment running \u{b7} ready in 21 s");
    assert_eq!(status.colour, StateColour::Green);
    assert_eq!(
        status.origin,
        "laravel preset \u{b7} .dailies.toml \u{b7} processes from php artisan dev"
    );
    assert_eq!(status.problem, None);
}

#[glib::async_test]
async fn its_status_bar_counts_the_running_processes_when_some_dont_run() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![
            process("web", 41000, ProcessStateView::Running),
            process("queue", 41001, ProcessStateView::Stopped),
            process("vite", 41002, ProcessStateView::Running),
        ],
    )
    .await;
    assert_eq!(
        tab(&model).status.headline,
        "Environment running \u{b7} ready in 21 s \u{b7} 2 of 3 processes running"
    );

    // Stopped, it says neither how long setup took nor how many run.
    core.set_status("shop/feat-cart", SessionStatus::Stopped);
    for name in ["web", "vite"] {
        core.set_process("shop/feat-cart", name, ProcessStateView::Stopped);
    }
    core.send(EventView::SessionStatusChanged {
        session: "shop/feat-cart".to_owned(),
        status: SessionStatus::Stopped,
    });
    glib::timeout_future(SETTLE).await;
    let status = tab(&model).status;
    assert_eq!(status.headline, "Environment stopped");
    assert_eq!(status.colour, StateColour::Grey);
}

#[glib::async_test]
async fn a_crashing_environment_says_why() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let mut session = worktree_session("shop", "feat-cart", SessionStatus::Crashing);
    session.problem = Some("queue crashed (exit status: 1); it starts again on its own".to_owned());
    core.add_session(session);
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session("shop/feat-cart".to_owned()));
    glib::timeout_future(SETTLE).await;

    let status = tab(&model).status;
    assert!(status.headline.starts_with("Environment crashing"));
    assert_eq!(status.colour, StateColour::Red);
    assert_eq!(
        status.problem.as_deref(),
        Some("queue crashed (exit status: 1); it starts again on its own")
    );
}

/// The status bar's buttons, by title.
fn environment_actions(model: &HostModel) -> Vec<&'static str> {
    tab(model)
        .status
        .actions
        .iter()
        .map(|action| action.title())
        .collect()
}

#[glib::async_test]
async fn its_status_bar_offers_what_the_core_allows() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![process("web", 41000, ProcessStateView::Running)],
    )
    .await;
    assert_eq!(
        tab(&model).status.actions,
        [EnvironmentAction::RestartAll, EnvironmentAction::Stop]
    );
    assert_eq!(
        environment_actions(&model),
        ["Restart all", "Stop environment"]
    );
    assert!(tab(&model).status.can_act);

    core.set_status("shop/feat-cart", SessionStatus::Stopped);
    core.send(EventView::SessionStatusChanged {
        session: "shop/feat-cart".to_owned(),
        status: SessionStatus::Stopped,
    });
    glib::timeout_future(SETTLE).await;
    assert_eq!(environment_actions(&model), ["Start environment"]);

    core.set_status("shop/feat-cart", SessionStatus::Failed);
    core.send(EventView::SessionStatusChanged {
        session: "shop/feat-cart".to_owned(),
        status: SessionStatus::Failed,
    });
    glib::timeout_future(SETTLE).await;
    assert_eq!(environment_actions(&model), Vec::<&str>::new());
}

#[glib::async_test]
async fn restart_all_shows_every_process_starting_until_the_core_restarted_them() {
    let (core, model) = selected(
        SessionStatus::Crashing,
        vec![
            process("web", 41000, ProcessStateView::Running),
            process("queue", 41001, crashed()),
        ],
    )
    .await;

    let release = core.hold_process_calls();
    let restarting = glib::spawn_future_local({
        let model = model.clone();
        async move {
            model
                .act_on_environment(EnvironmentAction::RestartAll)
                .await;
        }
    });
    glib::timeout_future(Duration::from_millis(20)).await;

    let restarting_tab = tab(&model);
    assert!(!restarting_tab.status.can_act);
    for row in &restarting_tab.processes {
        assert_eq!(row.state, "Starting");
        assert!(!row.can_act);
    }
    release.send(()).await.expect("the restart waits");
    restarting.await.expect("the restart finishes");

    assert_eq!(row(&model, "web").state, "Running");
    assert_eq!(row(&model, "queue").state, "Running");
    assert!(row(&model, "queue").can_act);
    assert!(tab(&model).status.can_act);
    assert!(
        tab(&model)
            .status
            .headline
            .starts_with("Environment running")
    );
    assert!(
        core.calls
            .borrow()
            .contains(&"restart-environment shop/feat-cart".to_owned())
    );
}

#[glib::async_test]
async fn stop_environment_shows_its_processes_stopping_then_start_brings_it_back() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![
            process("web", 41000, ProcessStateView::Running),
            process("queue", 41001, ProcessStateView::Running),
        ],
    )
    .await;

    let release = core.hold_process_calls();
    let stopping = glib::spawn_future_local({
        let model = model.clone();
        async move { model.act_on_environment(EnvironmentAction::Stop).await }
    });
    glib::timeout_future(Duration::from_millis(20)).await;
    assert_eq!(row(&model, "web").state, "Stopping");
    assert_eq!(row(&model, "queue").state, "Stopping");
    release.send(()).await.expect("the stop waits");
    stopping.await.expect("the stop finishes");

    let stopped = tab(&model);
    assert!(!stopped.is_up);
    assert_eq!(stopped.status.headline, "Environment stopped");
    assert_eq!(environment_actions(&model), ["Start environment"]);
    assert_eq!(row(&model, "web").state, "Stopped");

    release.send(()).await.expect("the start waits");
    model.act_on_environment(EnvironmentAction::Start).await;

    let started = tab(&model);
    assert!(started.is_up);
    assert!(started.status.headline.starts_with("Environment running"));
    assert_eq!(row(&model, "web").state, "Running");
    assert_eq!(row(&model, "queue").state, "Running");
    let calls = core.calls.borrow();
    let environment_calls: Vec<&String> = calls
        .iter()
        .filter(|call| call.contains("-environment "))
        .collect();
    assert_eq!(
        environment_calls,
        [
            "stop-environment shop/feat-cart",
            "start-environment shop/feat-cart"
        ]
    );
    // Neither stopped nor started the session itself, with its agent.
    assert!(
        !calls
            .iter()
            .any(|call| call.starts_with("stop ") || call.starts_with("start "))
    );
}

#[glib::async_test]
async fn an_environment_action_the_status_bar_doesnt_offer_asks_nothing_of_the_core() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![process("web", 41000, ProcessStateView::Running)],
    )
    .await;

    model.act_on_environment(EnvironmentAction::Start).await;

    assert!(
        !core
            .calls
            .borrow()
            .iter()
            .any(|call| call.contains("-environment "))
    );
}

#[glib::async_test]
async fn a_refused_environment_action_shows_why_until_the_next_one() {
    let (core, model) = selected(
        SessionStatus::Running,
        vec![process("web", 41000, ProcessStateView::Running)],
    )
    .await;
    core.process_refusal
        .replace(Some(invalid("a before_start hook failed")));

    model
        .act_on_environment(EnvironmentAction::RestartAll)
        .await;

    assert_eq!(
        tab(&model).problem.as_deref(),
        Some("a before_start hook failed")
    );
    assert!(tab(&model).status.can_act);
    assert_eq!(row(&model, "web").state, "Running");

    core.process_refusal.replace(None);
    model.act_on_environment(EnvironmentAction::Stop).await;
    assert_eq!(tab(&model).problem, None);
}

#[glib::async_test]
async fn home_has_no_environment_tab() {
    let (_core, model) = selected(
        SessionStatus::Running,
        vec![process("web", 41000, ProcessStateView::Running)],
    )
    .await;

    model.select(&Selection::Home);

    assert_eq!(model.environment_tab(), None);
}
