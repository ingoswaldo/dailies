//! Stop and start a worktree session (SE-8), and restore the running ones when the host
//! starts again (SE-7, ADR-0001): the same ports and URL each time.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use dailies_core::api::{ProjectChoices, SessionChoices};
use std::time::Duration;

use dailies_core::host::{Host, HostOptions};
use dailies_core::view_models::{SessionOutcomeView, SessionStatus, SessionView};
use support::{TestHost, commit_config, pid_of};

/// How to run a host on `home` whose proxy port is `proxy_port`, so the session URLs of
/// one host and the next are comparable.
fn options_with_proxy_port(home: &std::path::Path, proxy_port: u16) -> HostOptions {
    HostOptions {
        proxy_port,
        ..support::options(home)
    }
}

/// A port nothing listens on right now.
fn free_port() -> u16 {
    std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Stops `host` and starts a new one on its home with the same proxy port, then waits
/// until it has restored the sessions that were running.
async fn restart_host(host: TestHost) -> TestHost {
    let TestHost { host, dir } = host;
    let proxy_port = host.proxy_addr().port();
    host.shutdown().await;
    let mut host = Host::start(options_with_proxy_port(
        &dir.path().join("home"),
        proxy_port,
    ))
    .await
    .unwrap();
    host.restored().await;
    TestHost { host, dir }
}

/// A host whose proxy listens on a port picked once, so it can be kept across
/// [`restart_host`].
async fn host_with_fixed_proxy_port() -> TestHost {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::start(options_with_proxy_port(
        &dir.path().join("home"),
        free_port(),
    ))
    .await
    .unwrap();
    TestHost { host, dir }
}

/// A project `name` whose only process, `worker`, writes its pid and port to `worker.txt`
/// each time it starts, then sleeps.
async fn worker_project(host: &TestHost, name: &str) {
    let repo = host.repo(name);
    commit_config(
        &repo,
        "[processes]\nworker = \"echo $$ $PORT >> worker.txt; exec sleep 60\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
}

/// Waits up to five seconds for the process `pid` to be gone.
async fn assert_gone(pid: i32) {
    for _ in 0..100 {
        if !support::process_exists(pid) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the process {pid} is still running");
}

/// The lines of `worker.txt` in `session`'s worktree once it has `count` of them: one
/// `<pid> <port>` per start of the worker.
async fn worker_runs(session: &SessionView, count: usize) -> Vec<String> {
    let file = session.worktree.as_deref().unwrap().join("worker.txt");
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
        "the worker never ran {count} times: {:?}",
        std::fs::read_to_string(&file)
    );
}

#[tokio::test]
async fn stopping_a_session_stops_its_processes_and_keeps_everything_else() {
    let host = TestHost::start().await;
    worker_project(&host, "stop").await;
    let created = host
        .core()
        .create_session("stop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let worker = pid_of(&created, "worker");

    let stopped = host.core().stop_session("stop/feat-x").await.unwrap();

    assert_gone(worker).await;
    assert_eq!(stopped.status, Some(SessionStatus::Stopped));
    assert!(!stopped.processes[0].is_running());
    assert_eq!(stopped.processes[0].port, created.processes[0].port);
    assert_eq!(stopped.owned, created.owned);
    assert!(created.worktree.as_deref().unwrap().is_dir());
    assert_eq!(
        host.core().session("stop/feat-x").await.unwrap(),
        stopped,
        "the session is still there, stopped"
    );
}

/// The outcomes `session` offers, each with whether it can be chosen now.
fn outcomes(session: &SessionView) -> Vec<(SessionOutcomeView, bool)> {
    session
        .outcomes
        .iter()
        .map(|offered| (offered.outcome, offered.disabled.is_none()))
        .collect()
}

#[tokio::test]
async fn a_running_session_offers_stop_and_a_stopped_one_start_besides_keep_and_cut() {
    use SessionOutcomeView::{Cut, Keep, Start, Stop};
    let host = TestHost::start().await;
    worker_project(&host, "offers").await;
    let created = host
        .core()
        .create_session("offers", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let stopped = host.core().stop_session("offers/feat-x").await.unwrap();

    assert_eq!(
        outcomes(&created),
        [(Keep, true), (Stop, true), (Cut, true)]
    );
    assert_eq!(
        outcomes(&stopped),
        [(Keep, true), (Start, true), (Cut, true)]
    );
    assert_eq!(
        host.core().sessions().await.unwrap()[0].outcomes,
        stopped.outcomes,
        "every session lists them"
    );
}

#[tokio::test]
async fn starting_a_stopped_session_runs_its_before_start_hooks_and_its_processes_on_the_same_ports()
 {
    let host = TestHost::start().await;
    let repo = host.repo("start");
    commit_config(
        &repo,
        "[processes]\nworker = \"echo $$ $PORT >> worker.txt; exec sleep 60\"\n\
         [hooks]\nbefore_start = [\"echo before_start $DAILIES_PORT_WORKER >> hooks.log\"]\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let created = host
        .core()
        .create_session("start", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let port = created.processes[0].port;
    worker_runs(&created, 1).await;
    host.core().stop_session("start/feat-x").await.unwrap();

    let started = host.core().start_session("start/feat-x").await.unwrap();

    assert_eq!(started.status, Some(SessionStatus::Running));
    assert!(started.processes[0].is_running());
    assert_eq!(started.processes[0].port, port);
    assert_ne!(pid_of(&started, "worker"), pid_of(&created, "worker"));
    let runs = worker_runs(&started, 2).await;
    assert_eq!(runs[1], format!("{} {port}", pid_of(&started, "worker")));
    let hooks =
        std::fs::read_to_string(started.worktree.as_deref().unwrap().join("hooks.log")).unwrap();
    assert_eq!(
        hooks,
        format!("before_start {port}\nbefore_start {port}\n"),
        "once at setup, once at start"
    );
}

#[tokio::test]
async fn the_session_url_stops_serving_while_stopped_and_serves_again_once_started() {
    let host = TestHost::start().await;
    let repo = host.repo("routed");
    support::add_php_app(&repo, "");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let created = host
        .core()
        .create_session("routed", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    host.core().stop_session("routed/feat-x").await.unwrap();
    let while_stopped = host.get("feat-x.routed.localhost").await;
    let started = host.core().start_session("routed/feat-x").await.unwrap();

    assert!(while_stopped.starts_with("HTTP/1.1 404"), "{while_stopped}");
    assert_eq!(started.url, created.url);
    assert_eq!(started.processes, {
        let mut processes = created.processes.clone();
        processes[0].pid = started.processes[0].pid;
        processes
    });
    let response = host.get("feat-x.routed.localhost").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
}

#[tokio::test]
async fn a_new_host_brings_back_the_sessions_that_were_running_on_the_same_ports_and_url() {
    let host = host_with_fixed_proxy_port().await;
    let repo = host.repo("restored");
    support::add_php_app(
        &repo,
        "worker = \"echo $$ $PORT >> worker.txt; exec sleep 60\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let created = host
        .core()
        .create_session("restored", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    worker_runs(&created, 1).await;

    let host = restart_host(host).await;

    let restored = host.core().session("restored/feat-x").await.unwrap();
    assert_eq!(restored.status, Some(SessionStatus::Running));
    assert_eq!(restored.url, created.url);
    let ports = |session: &SessionView| {
        session
            .processes
            .iter()
            .map(|process| (process.name.clone(), process.port, process.is_running()))
            .collect::<Vec<_>>()
    };
    assert_eq!(ports(&restored), ports(&created));
    let runs = worker_runs(&restored, 2).await;
    let port = created
        .processes
        .iter()
        .find(|p| p.name == "worker")
        .unwrap()
        .port;
    assert_eq!(runs[1], format!("{} {port}", pid_of(&restored, "worker")));
    let response = host.get("feat-x.restored.localhost").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
}

#[tokio::test]
async fn a_session_stopped_before_the_host_stopped_stays_stopped() {
    let host = TestHost::start().await;
    worker_project(&host, "kept-stopped").await;
    host.core()
        .create_session("kept-stopped", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    host.core()
        .stop_session("kept-stopped/feat-x")
        .await
        .unwrap();

    let host = restart_host(host).await;

    let session = host.core().session("kept-stopped/feat-x").await.unwrap();
    assert_eq!(session.status, Some(SessionStatus::Stopped));
    assert!(!session.processes[0].is_running());
}

#[tokio::test]
async fn a_session_whose_worktree_was_deleted_by_hand_is_broken_after_a_restore() {
    let host = TestHost::start().await;
    worker_project(&host, "deleted").await;
    let created = host
        .core()
        .create_session("deleted", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let TestHost { host, dir } = host;
    host.shutdown().await;
    std::fs::remove_dir_all(created.worktree.as_deref().unwrap()).unwrap();

    let mut host = Host::start(support::options(&dir.path().join("home")))
        .await
        .unwrap();
    host.restored().await;
    let host = TestHost { host, dir };

    let session = host.core().session("deleted/feat-x").await.unwrap();
    assert_eq!(session.status, Some(SessionStatus::Broken));
    let problem = session.problem.unwrap();
    assert!(
        problem.contains(&format!(
            "its worktree {} is gone",
            created.worktree.as_deref().unwrap().display()
        )),
        "{problem}"
    );
    assert_eq!(session.owned, created.owned, "it still owns everything");
}

#[tokio::test]
async fn stopping_the_host_stops_the_processes_it_restored() {
    let host = TestHost::start().await;
    worker_project(&host, "restored-stops").await;
    host.core()
        .create_session("restored-stops", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let host = restart_host(host).await;
    let restored = host.core().session("restored-stops/feat-x").await.unwrap();
    let worker = pid_of(&restored, "worker");

    host.host.shutdown().await;

    assert_gone(worker).await;
}

#[tokio::test]
async fn stopping_the_host_while_it_restores_a_session_does_not_wait_for_it() {
    let host = TestHost::start().await;
    let repo = host.repo("slow-restore");
    commit_config(
        &repo,
        "[processes]\nworker = \"exec sleep 60\"\n\
         [hooks]\nbefore_start = [\"if [ -f slow ]; then echo x > waiting; sleep 60; fi\"]\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let created = host
        .core()
        .create_session("slow-restore", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let TestHost { host, dir } = host;
    host.shutdown().await;
    std::fs::write(created.worktree.as_deref().unwrap().join("slow"), "").unwrap();
    let host = Host::start(support::options(&dir.path().join("home")))
        .await
        .unwrap();
    support::wait_for_file(&created.worktree.as_deref().unwrap().join("waiting")).await;
    let started = std::time::Instant::now();

    host.shutdown().await;

    assert!(
        started.elapsed() < Duration::from_secs(10),
        "shutdown waited out the restore"
    );
}

#[tokio::test]
async fn a_session_stopped_while_the_host_restores_another_stays_stopped() {
    let host = TestHost::start().await;
    let slow = host.repo("a-slow");
    commit_config(
        &slow,
        "[processes]\nworker = \"exec sleep 60\"\n\
         [hooks]\nbefore_start = [\"if [ -f slow ]; then echo x > waiting; fi; \
         while [ -f slow ]; do sleep 0.05; done\"]\n",
    );
    host.core()
        .add_project(&slow, ProjectChoices::default())
        .await
        .unwrap();
    let slow = host
        .core()
        .create_session("a-slow", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    worker_project(&host, "b-stopped").await;
    host.core()
        .create_session("b-stopped", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let TestHost { host, dir } = host;
    host.shutdown().await;
    std::fs::write(slow.worktree.as_deref().unwrap().join("slow"), "").unwrap();
    let mut host = Host::start(support::options(&dir.path().join("home")))
        .await
        .unwrap();
    support::wait_for_file(&slow.worktree.as_deref().unwrap().join("waiting")).await;

    // The stop waits behind the restore of a-slow; a-slow's hook ends once it waits.
    let release = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        std::fs::remove_file(slow.worktree.as_deref().unwrap().join("slow")).unwrap();
    };
    let (stopped, ()) = tokio::join!(host.core().stop_session("b-stopped/feat-x"), release);
    stopped.unwrap();
    host.restored().await;

    let session = host.core().session("b-stopped/feat-x").await.unwrap();
    assert_eq!(session.status, Some(SessionStatus::Stopped));
    let session = host.core().session("a-slow/feat-x").await.unwrap();
    assert_eq!(session.status, Some(SessionStatus::Running));
}

#[tokio::test]
async fn a_start_whose_web_process_fails_leaves_the_session_url_without_a_route() {
    let host = TestHost::start().await;
    let repo = host.repo("failed-start");
    support::add_php_app(&repo, "");
    commit_config(
        &repo,
        "[processes]\n\
         web = \"if [ -f fail ]; then exit 1; fi; exec php -S 127.0.0.1:{{ports.web}} -t public\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let created = host
        .core()
        .create_session("failed-start", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    host.core()
        .stop_session("failed-start/feat-x")
        .await
        .unwrap();
    std::fs::write(created.worktree.as_deref().unwrap().join("fail"), "").unwrap();

    let started = host.core().start_session("failed-start/feat-x").await;

    let error = started.unwrap_err();
    assert!(
        error
            .message
            .starts_with("starting failed-start/feat-x failed: "),
        "{error}"
    );
    let response = host.get("feat-x.failed-start.localhost").await;
    assert!(response.starts_with("HTTP/1.1 404"), "{response}");
    let session = host.core().session("failed-start/feat-x").await.unwrap();
    assert_eq!(session.status, Some(SessionStatus::Stopped));
}
