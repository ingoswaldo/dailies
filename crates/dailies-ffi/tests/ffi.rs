//! The exports, called as Swift calls them: a host started on a temporary `DAILIES_HOME`,
//! its core, and a listener.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use dailies_ffi::{DailiesHost, EventListener, EventView, HostError};
use tempfile::TempDir;

/// Starts a host on `home` with every port picked free.
async fn start(home: &Path) -> Result<Arc<DailiesHost>, HostError> {
    DailiesHost::start(Some(home.display().to_string()), Some(0), Some(0), false).await
}

#[tokio::test]
async fn a_second_host_fails_while_the_first_runs_and_starts_once_it_shut_down() {
    let dir = TempDir::new().unwrap();
    let home = dir.path().join("home");
    let first = start(&home).await.unwrap();

    let second = start(&home).await;
    assert!(
        matches!(second, Err(HostError::AlreadyRunning { pid: Some(pid), .. }) if pid == std::process::id()),
        "{second:?}"
    );

    assert_eq!(first.core().sessions().await.unwrap(), []);
    first.shutdown().await.unwrap();
    first.shutdown().await.unwrap();
    let third = start(&home).await.unwrap();
    third.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_core_fails_once_the_host_shut_down() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    host.shutdown().await.unwrap();
    assert!(core.sessions().await.is_err());
}

#[tokio::test]
async fn the_core_lists_what_quitting_stops() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    let repo = repo(&dir.path().join("worker"));
    core.add_project(repo.display().to_string()).await.unwrap();
    core.create_session("worker".to_owned(), "feat-x".to_owned())
        .await
        .unwrap();

    let stops = core.quit_stops().await.unwrap();

    let listed: Vec<_> = stops
        .sessions
        .iter()
        .map(|session| (session.project.as_str(), session.slug.as_str()))
        .collect();
    assert_eq!(listed, [("worker", "feat-x")]);
    assert_eq!(stops.sessions[0].processes[0].name, "worker");
    host.shutdown().await.unwrap();
}

/// Sends what it receives down a channel.
struct Forward(mpsc::Sender<EventView>);

impl EventListener for Forward {
    fn on_event(&self, event: EventView) {
        let _ = self.0.send(event);
    }
}

#[tokio::test]
async fn a_listener_receives_the_events_of_a_session_whose_process_prints_and_exits() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    let repo = repo(&dir.path().join("worker"));
    core.add_project(repo.display().to_string()).await.unwrap();
    let (sender, events) = mpsc::channel();
    let subscription = core.subscribe(Arc::new(Forward(sender))).await.unwrap();

    core.create_session("worker".to_owned(), "feat-x".to_owned())
        .await
        .unwrap();

    let event = tokio::task::spawn_blocking(move || events.recv_timeout(Duration::from_secs(10)))
        .await
        .unwrap()
        .expect("no event within ten seconds");
    let (EventView::ProcessStarted {
        session, process, ..
    }
    | EventView::ProcessCrashed {
        session, process, ..
    }) = event
    else {
        panic!("unexpected first event {event:?}");
    };
    assert_eq!(
        (session.as_str(), process.as_str()),
        ("worker/feat-x", "worker")
    );
    subscription.cancel();
    host.shutdown().await.unwrap();
}

/// A git repository at `path` whose only process, `worker`, prints a line and exits.
fn repo(path: &Path) -> std::path::PathBuf {
    fs::create_dir_all(path).unwrap();
    fs::write(
        path.join(".dailies.toml"),
        "[processes]\nworker = \"echo hello\"\n",
    )
    .unwrap();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "initial commit"]);
    path.canonicalize().unwrap()
}

/// Runs git in `repo` without the user's or system's config.
fn git(repo: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Dailies Tests",
            "-c",
            "user.email=tests@dailies.invalid",
        ])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed");
}
