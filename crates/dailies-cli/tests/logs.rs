//! `dailies logs` and `dailies session restart` through the real binary (issue #11): a
//! session's process logs, followed as they grow, and its processes restarted.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::io::{BufRead, BufReader};
use std::process::Stdio;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use support::{Sandbox, assert_success, stderr, stdout};

/// A project `fixture` with a `worker` that prints `started` each time it runs and a
/// `ticker` that prints `tick <n>` once a second, added to the running host, with the
/// session `fixture/feat-x` created.
fn session_with_logs(sandbox: &Sandbox) {
    let repo = sandbox.repo("fixture");
    support::write(
        &repo,
        ".dailies.toml",
        "[processes]\n\
         worker = \"echo started; exec sleep 60\"\n\
         ticker = \"n=0; while true; do n=$((n+1)); echo tick $n; sleep 1; done\"\n",
    );
    support::commit_all(&repo);
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "fixture", "feat-x"]));
}

#[test]
fn logs_of_one_process_print_its_lines_and_logs_of_a_session_name_each_lines_process() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    session_with_logs(&sandbox);

    let worker = sandbox.dailies(&["logs", "fixture/feat-x", "worker"]);
    let all = sandbox.dailies(&["logs", "fixture/feat-x"]);

    assert_success(&worker);
    assert_eq!(stdout(&worker), "started\n");
    assert_success(&all);
    let all = stdout(&all);
    assert!(all.contains("worker | started\n"), "{all}");
    assert!(all.contains("ticker | tick 1\n"), "{all}");
}

#[test]
fn logs_follow_prints_lines_as_the_process_writes_them() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    session_with_logs(&sandbox);
    let mut follow = sandbox
        .command(&["logs", "fixture/feat-x", "ticker", "--follow"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let (lines, received) = mpsc::channel();
    let stdout = follow.stdout.take().unwrap();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if lines.send(line.unwrap()).is_err() {
                break;
            }
        }
    });

    // `tick 3` is written about two seconds after the session starts, so following it means
    // printing lines written after `logs` started.
    let mut seen = Vec::new();
    while !seen.iter().any(|line| line == "tick 3") {
        let line = received
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| panic!("no tick 3 within ten seconds: {seen:?}"));
        seen.push(line);
    }
    follow.kill().unwrap();
    follow.wait().unwrap();

    let ticks: Vec<&str> = seen.iter().map(String::as_str).collect();
    assert_eq!(ticks[ticks.len() - 3..], ["tick 1", "tick 2", "tick 3"]);
}

#[test]
fn session_restart_starts_the_process_again_and_its_logs_say_so() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    session_with_logs(&sandbox);

    let restarted = sandbox.dailies(&["session", "restart", "fixture/feat-x", "worker"]);

    assert_success(&restarted);
    assert_eq!(stdout(&restarted), "Restarted worker of fixture/feat-x\n");
    let mut logs = String::new();
    for _ in 0..100 {
        logs = stdout(&sandbox.dailies(&["logs", "fixture/feat-x", "worker"]));
        if logs.matches("started\n").count() >= 2 {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(logs.starts_with("started\n[dailies] stopped ("), "{logs}");
    assert!(logs.contains("[dailies] started again (pid "), "{logs}");
    assert!(logs.ends_with("started\n"), "{logs}");
}

#[test]
fn session_restart_without_a_process_restarts_them_all() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    session_with_logs(&sandbox);

    let restarted = sandbox.dailies(&["session", "restart", "fixture/feat-x"]);

    assert_success(&restarted);
    assert_eq!(
        stdout(&restarted),
        "Restarted every process of fixture/feat-x\n"
    );
}

#[test]
fn logs_of_a_process_the_session_does_not_have_fail_and_say_so() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    session_with_logs(&sandbox);

    let logs = sandbox.dailies(&["logs", "fixture/feat-x", "web"]);

    assert!(!logs.status.success());
    assert!(
        stderr(&logs).contains("fixture/feat-x has no process web"),
        "{}",
        stderr(&logs)
    );
}
