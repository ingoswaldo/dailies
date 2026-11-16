//! A worktree session's environment from the Environment tab (EN-9): stopping and starting
//! one process or the whole environment, leaving its agent alone, and each process's state.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::time::Duration;

use dailies_core::api::{ErrorKind, Events, ProjectChoices, SessionChoices};
use dailies_core::view_models::{
    EventView, ProcessStateView, ProcessView, SessionStatus, SessionView,
};
use support::{TestHost, commit_config, pid_of};

/// A project `name` whose processes are `worker` and `queue`, each of which writes its pid and
/// port to `<process>.txt` each time it starts, then sleeps.
async fn two_process_project(host: &TestHost, name: &str) {
    let repo = host.repo(name);
    commit_config(
        &repo,
        "[processes]\n\
         worker = \"echo $$ $PORT >> worker.txt; exec sleep 60\"\n\
         queue = \"echo $$ $PORT >> queue.txt; exec sleep 60\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
}

/// A host with `shop/feat-x`, whose `worker` and `queue` processes run.
async fn running_session() -> (TestHost, SessionView) {
    let host = TestHost::start().await;
    two_process_project(&host, "shop").await;
    let session = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    (host, session)
}

fn process<'a>(session: &'a SessionView, name: &str) -> &'a ProcessView {
    session
        .processes
        .iter()
        .find(|process| process.name == name)
        .unwrap_or_else(|| panic!("no process {name}: {:?}", session.processes))
}

/// The next event `pick` picks, within ten seconds.
async fn next_event<T>(events: &mut Events, pick: impl Fn(EventView) -> Option<T>) -> T {
    let wait = async {
        loop {
            let event = events.next().await.expect("the event stream ended");
            if let Some(picked) = pick(event) {
                return picked;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .expect("no such event within ten seconds")
}

/// Whether `pick` picks an event within `within`.
async fn any_event(
    events: &mut Events,
    within: Duration,
    pick: impl Fn(&EventView) -> bool,
) -> bool {
    let wait = async {
        loop {
            let event = events.next().await.expect("the event stream ended");
            if pick(&event) {
                return;
            }
        }
    };
    tokio::time::timeout(within, wait).await.is_ok()
}

/// The lines of `<process>.txt` in `session`'s worktree once it has `count` of them: one
/// `<pid> <port>` per start of the process.
async fn runs(session: &SessionView, process: &str, count: usize) -> Vec<String> {
    let file = session
        .worktree
        .as_deref()
        .unwrap()
        .join(format!("{process}.txt"));
    for _ in 0..200 {
        let runs: Vec<String> = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        if runs.len() >= count {
            return runs;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!(
        "{process} never ran {count} times: {:?}",
        std::fs::read_to_string(&file)
    );
}

#[tokio::test]
async fn stopping_one_process_leaves_the_other_running_and_it_stays_down() {
    let (host, session) = running_session().await;
    let worker = pid_of(&session, "worker");
    let mut events = host.core().subscribe();

    let stopped = host
        .core()
        .stop_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    assert_eq!(process(&stopped, "queue").state, ProcessStateView::Stopped);
    assert!(process(&stopped, "worker").is_running());
    assert_eq!(pid_of(&stopped, "worker"), worker);
    let process_name = next_event(&mut events, |event| match event {
        EventView::ProcessStopped { process, .. } => Some(process),
        _ => None,
    })
    .await;
    assert_eq!(process_name, "queue");
    let started_again = any_event(&mut events, Duration::from_secs(2), |event| {
        matches!(event, EventView::ProcessStarted { .. })
    })
    .await;
    assert!(
        !started_again,
        "the stopped process started again on its own"
    );
    let later = host.core().session("shop/feat-x").await.unwrap();
    assert_eq!(later.status, Some(SessionStatus::Running));
    assert_eq!(later.problem, None);
    assert_eq!(process(&later, "queue").state, ProcessStateView::Stopped);
}

#[tokio::test]
async fn starting_a_stopped_process_runs_it_on_the_same_port() {
    let (host, session) = running_session().await;
    let port = process(&session, "queue").port;
    runs(&session, "queue", 1).await;
    host.core()
        .stop_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    let started = host
        .core()
        .start_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    assert!(process(&started, "queue").is_running());
    let runs = runs(&started, "queue", 2).await;
    assert!(runs[1].ends_with(&format!(" {port}")), "{runs:?}");
}

#[tokio::test]
async fn starting_a_running_process_changes_nothing() {
    let (host, session) = running_session().await;
    let pid = pid_of(&session, "worker");

    let after = host
        .core()
        .start_environment("shop/feat-x", Some("worker"))
        .await
        .unwrap();

    assert_eq!(pid_of(&after, "worker"), pid);
    assert_eq!(runs(&after, "worker", 1).await.len(), 1);
}

#[tokio::test]
async fn restart_all_brings_back_a_process_stopped_by_hand() {
    let (host, _) = running_session().await;
    host.core()
        .stop_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    let restarted = host.core().restart("shop/feat-x", None).await.unwrap();

    assert!(
        restarted.processes.iter().all(ProcessView::is_running),
        "{restarted:?}"
    );
}

#[tokio::test]
async fn stopping_and_starting_the_environment_brings_every_process_back() {
    let (host, _) = running_session().await;
    host.core()
        .stop_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    let stopped = host
        .core()
        .stop_environment("shop/feat-x", None)
        .await
        .unwrap();
    assert_eq!(stopped.status, Some(SessionStatus::Stopped));
    assert!(
        stopped
            .processes
            .iter()
            .all(|process| !process.is_running())
    );

    let started = host
        .core()
        .start_environment("shop/feat-x", None)
        .await
        .unwrap();
    assert_eq!(started.status, Some(SessionStatus::Running));
    assert!(
        started.processes.iter().all(ProcessView::is_running),
        "{started:?}"
    );
}

#[tokio::test]
async fn processes_are_listed_with_their_commands_as_run() {
    let (_host, session) = running_session().await;

    let worker = process(&session, "worker");

    assert_eq!(
        worker.command.as_deref(),
        Some("echo $$ $PORT >> worker.txt; exec sleep 60")
    );
}

#[tokio::test]
async fn an_unknown_process_is_refused() {
    let (host, _) = running_session().await;

    let error = host
        .core()
        .stop_environment("shop/feat-x", Some("mailer"))
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::NotFound, "{error:?}");
    assert_eq!(error.message, "shop/feat-x has no process mailer");
}

#[tokio::test]
async fn a_stopped_environment_stays_stopped_after_a_host_restart() {
    let (host, _) = running_session().await;
    host.core()
        .stop_environment("shop/feat-x", None)
        .await
        .unwrap();

    let mut host = host.restart().await;
    host.host.restored().await;

    let session = host.core().session("shop/feat-x").await.unwrap();
    assert_eq!(session.status, Some(SessionStatus::Stopped));
}

#[tokio::test]
async fn a_process_stopped_by_hand_comes_back_after_a_host_restart() {
    let (host, _) = running_session().await;
    host.core()
        .stop_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    let mut host = host.restart().await;
    host.host.restored().await;

    let session = host.core().session("shop/feat-x").await.unwrap();
    assert!(
        session.processes.iter().all(ProcessView::is_running),
        "{session:?}"
    );
}

#[tokio::test]
async fn a_process_that_exits_non_zero_is_crashed_with_its_crash_count_and_last_line() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    commit_config(
        &repo,
        "[processes]\nworker = \"echo 'boom: no queue'; exit 3\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let mut events = host.core().subscribe();
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    next_event(&mut events, |event| {
        matches!(event, EventView::ProcessCrashed { .. }).then_some(())
    })
    .await;

    let session = host.core().session("shop/feat-x").await.unwrap();

    match &process(&session, "worker").state {
        ProcessStateView::Crashed {
            status,
            crashes,
            last_line,
            ..
        } => {
            assert_eq!(status, "exit status: 3");
            assert!(*crashes >= 1);
            assert_eq!(last_line.as_deref(), Some("boom: no queue"));
        }
        // It may be up again for a moment between crashes.
        ProcessStateView::Running => {}
        other => panic!("not crashed: {other:?}"),
    }
}

#[tokio::test]
async fn a_process_whose_command_is_not_found_gave_up() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    commit_config(&repo, "[processes]\nworker = \"no-such-command-here\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let mut events = host.core().subscribe();
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    next_event(&mut events, |event| {
        matches!(event, EventView::ProcessGaveUp { .. }).then_some(())
    })
    .await;

    let session = host.core().session("shop/feat-x").await.unwrap();

    match &process(&session, "worker").state {
        ProcessStateView::GaveUp { status, last_line } => {
            assert_eq!(status, "exit status: 127");
            assert!(
                last_line
                    .as_deref()
                    .is_some_and(|line| line.contains("not found")),
                "{last_line:?}"
            );
        }
        other => panic!("not given up on: {other:?}"),
    }
    assert_eq!(session.status, Some(SessionStatus::Crashing));
}
