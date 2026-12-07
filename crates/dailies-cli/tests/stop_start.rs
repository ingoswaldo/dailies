//! `session stop`, `session start`, and `serve` bringing back the sessions that were running
//! when it was last stopped (the acceptance criteria of issue #14).

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use support::{Sandbox, Signal, assert_success, commit_all, stderr, stdout, write};

/// A project `name` whose only process, `worker`, writes its pid to `worker.pid` and
/// sleeps, added to the running host, with the session `<name>/feat-x` created. Returns
/// the session's worktree and what `session create` printed.
fn worker_session(sandbox: &Sandbox, name: &str) -> (PathBuf, String) {
    let repo = sandbox.repo(name);
    write(
        &repo,
        ".dailies.toml",
        "[processes]\nworker = \"echo $$ > worker.pid; exec sleep 60\"\n",
    );
    commit_all(&repo);
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    let created = sandbox.dailies(&["session", "create", name, "feat-x"]);
    assert_success(&created);
    let worktree = sandbox
        .home()
        .canonicalize()
        .unwrap()
        .join(format!("worktrees/{name}/feat-x"));
    (worktree, stdout(&created))
}

/// The row `session list` prints for `session`.
fn listed_row(sandbox: &Sandbox, session: &str) -> String {
    let listed = sandbox.dailies(&["session", "list"]);
    assert_success(&listed);
    stdout(&listed)
        .lines()
        .find(|line| line.starts_with(session))
        .map_or_else(
            || panic!("no {session} in:\n{}", stdout(&listed)),
            str::to_owned,
        )
}

/// `session list` once its row for `session` shows `status`, waiting up to ten seconds.
fn list_once(sandbox: &Sandbox, session: &str, status: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let row = listed_row(sandbox, session);
        if row.contains(status) {
            return stdout(&sandbox.dailies(&["session", "list"]));
        }
        assert!(Instant::now() < deadline, "never {status}: {row}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn pid_in(worktree: &std::path::Path) -> i32 {
    support::wait_for_file(&worktree.join("worker.pid"))
        .trim()
        .parse()
        .unwrap()
}

fn assert_gone(pid: i32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while support::process_exists(pid) {
        assert!(
            Instant::now() < deadline,
            "the process {pid} is still running"
        );
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn stop_and_start_say_what_they_did_and_keep_the_ports() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let (worktree, created) = worker_session(&sandbox, "stopping");
    let worker = pid_in(&worktree);

    let stopped = sandbox.dailies(&["session", "stop", "stopping/feat-x"]);

    assert_success(&stopped);
    assert_eq!(stdout(&stopped), "Stopped stopping/feat-x\n");
    assert_gone(worker);
    assert!(listed_row(&sandbox, "stopping/feat-x").contains("stopped"));

    std::fs::remove_file(worktree.join("worker.pid")).unwrap();
    let started = sandbox.dailies(&["session", "start", "stopping/feat-x"]);

    assert_success(&started);
    let started = stdout(&started);
    assert!(
        started.starts_with("Started stopping/feat-x\n  mode      worktree\n  status    running\n"),
        "{started}"
    );
    let port_line = |printed: &str| {
        printed
            .lines()
            .find(|line| line.starts_with("  worker    port "))
            .map(str::to_owned)
    };
    assert!(port_line(&started).is_some(), "{started}");
    assert_eq!(port_line(&started), port_line(&created));
    assert_ne!(pid_in(&worktree), worker);
    assert!(listed_row(&sandbox, "stopping/feat-x").contains("running"));
}

#[test]
fn ctrl_c_stops_every_process_and_the_next_serve_brings_the_session_back() {
    let sandbox = Sandbox::new();
    let mut serve = sandbox.serve();
    let (worktree, _) = worker_session(&sandbox, "restored");
    let worker = pid_in(&worktree);
    std::fs::remove_file(worktree.join("worker.pid")).unwrap();

    let status = serve.stop_with(Signal::SIGINT);

    assert!(status.success(), "{status}\n{}", serve.log());
    assert_gone(worker);
    let _serve = sandbox.serve();
    list_once(&sandbox, "restored/feat-x", "running");
    let restored = pid_in(&worktree);
    assert_ne!(restored, worker);
    assert!(support::process_exists(restored));
}

#[test]
fn a_session_whose_worktree_was_deleted_by_hand_is_listed_as_broken_with_why() {
    let sandbox = Sandbox::new();
    let mut serve = sandbox.serve();
    let (worktree, _) = worker_session(&sandbox, "deleted");
    serve.stop();
    std::fs::remove_dir_all(&worktree).unwrap();

    let _serve = sandbox.serve();

    let listed = list_once(&sandbox, "deleted/feat-x", "broken");
    assert!(
        listed.contains(&format!("its worktree {} is gone", worktree.display())),
        "{listed}"
    );
    let started = sandbox.dailies(&["session", "start", "deleted/feat-x"]);
    assert!(!started.status.success());
    assert!(stderr(&started).contains("is gone"), "{}", stderr(&started));
}
