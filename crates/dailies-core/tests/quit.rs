//! What quitting the host stops (ADR-0001), for the shell to confirm before it quits: each
//! session whose environment is running, with its processes, and each session whose setup
//! is still running.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use dailies_core::DailiesHome;
use dailies_core::api::{ProjectChoices, SessionChoices};
use dailies_core::client::ControlClient;
use dailies_core::view_models::SessionStatus;
use support::{TestHost, commit_config};

/// A project `name` whose processes, `queue` and `worker`, run until they are stopped.
async fn sleeping_project(host: &TestHost, name: &str) {
    let repo = host.repo(name);
    commit_config(
        &repo,
        "[processes]\nqueue = \"exec sleep 60\"\nworker = \"exec sleep 60\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
}

#[tokio::test]
async fn quitting_stops_each_running_session_with_its_processes() {
    let host = TestHost::start().await;
    sleeping_project(&host, "shop").await;
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let stops = host.core().quit_stops().await.unwrap();

    let listed: Vec<(String, Vec<&str>)> = stops
        .sessions
        .iter()
        .map(|session| {
            let processes = session.processes.iter().map(|p| p.name.as_str()).collect();
            (session.reference(), processes)
        })
        .collect();
    assert_eq!(
        listed,
        [("shop/feat-x".to_owned(), vec!["queue", "worker"])]
    );
}

#[tokio::test]
async fn quitting_stops_nothing_on_a_host_without_sessions() {
    let host = TestHost::start().await;

    let stops = host.core().quit_stops().await.unwrap();

    assert_eq!(stops.sessions, []);
}

#[tokio::test]
async fn quitting_leaves_out_a_stopped_session() {
    let host = TestHost::start().await;
    sleeping_project(&host, "shop").await;
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    host.core().stop_session("shop/feat-x").await.unwrap();

    let stops = host.core().quit_stops().await.unwrap();

    assert_eq!(stops.sessions, []);
}

#[tokio::test]
async fn quitting_leaves_out_a_session_whose_environment_has_no_processes() {
    let host = TestHost::start().await;
    // No `.dailies.toml` and no stack preset: an environment with no processes.
    let bare = host.repo("bare");
    host.core()
        .add_project(&bare, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .create_session("bare", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let stops = host.core().quit_stops().await.unwrap();

    assert_eq!(stops.sessions, []);
}

/// Quitting interrupts a setup, and the session fails, so it is listed too.
#[tokio::test]
async fn quitting_stops_a_session_whose_setup_is_running() {
    let host = TestHost::start().await;
    let repo = host.repo("slow");
    // The setup waits for web, which never listens.
    commit_config(
        &repo,
        "[processes]\nweb = \"exec sleep 60\"\nworker = \"echo $$ > worker.pid; exec sleep 60\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let home = DailiesHome::new(host.home());
    let _create = tokio::task::spawn_blocking(move || {
        ControlClient::connect(&home).unwrap().create_session(
            "slow",
            "feat-x",
            &SessionChoices::default(),
        )
    });
    support::wait_for_file(&host.home().join("worktrees/slow/feat-x/worker.pid")).await;

    let stops = host.core().quit_stops().await.unwrap();

    let listed: Vec<(String, Option<SessionStatus>)> = stops
        .sessions
        .iter()
        .map(|session| (session.reference(), session.status))
        .collect();
    assert_eq!(
        listed,
        [("slow/feat-x".to_owned(), Some(SessionStatus::Creating))]
    );
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_client_sees_what_quitting_the_host_stops() {
    let host = TestHost::start().await;
    sleeping_project(&host, "shop").await;
    let created = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let home = DailiesHome::new(host.home());

    let stops = tokio::task::spawn_blocking(move || {
        ControlClient::connect(&home).unwrap().quit_stops().unwrap()
    })
    .await
    .unwrap();

    assert_eq!(stops.sessions, [created]);
}
