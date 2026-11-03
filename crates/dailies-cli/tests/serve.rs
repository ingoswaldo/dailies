//! `dailies serve` is the one host (ADR-0001, NF-10); every other command is its client.

mod support;

use std::time::{Duration, Instant};

use support::{Sandbox, assert_success, stderr};

#[test]
fn a_second_serve_refuses_to_start_while_the_first_runs() {
    let sandbox = Sandbox::new();
    let first = sandbox.serve();

    let second = sandbox.dailies(&["serve", "--proxy-port", "0"]);

    assert!(!second.status.success());
    let message = stderr(&second);
    assert!(
        message.contains("another Dailies host is already running"),
        "{message}"
    );
    assert!(
        message.contains(&format!("pid {}", first.pid())),
        "{message}"
    );
}

#[test]
fn commands_say_to_run_serve_first_when_no_host_runs() {
    let sandbox = Sandbox::new();

    let listed = sandbox.dailies(&["session", "list"]);

    assert!(!listed.status.success());
    assert!(
        stderr(&listed).contains("run `dailies serve` first"),
        "{}",
        stderr(&listed)
    );
}

#[test]
fn sigterm_stops_serve_and_every_session_process_and_frees_the_host_lock() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("signal");
    support::write(
        &repo,
        ".dailies.toml",
        "[processes]\nworker = \"echo $$ > worker.pid; exec sleep 60\"\n",
    );
    support::commit_all(&repo);
    let mut serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "signal", "feat-x"]));
    let worktree = sandbox
        .home()
        .canonicalize()
        .unwrap()
        .join("worktrees/signal/feat-x");
    let worker: i32 = support::wait_for_file(&worktree.join("worker.pid"))
        .trim()
        .parse()
        .unwrap();

    let status = serve.stop();

    assert!(status.success(), "{status}\n{}", serve.log());
    let deadline = Instant::now() + Duration::from_secs(5);
    while support::process_exists(worker) {
        assert!(Instant::now() < deadline, "the worker outlived serve");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(stderr(&sandbox.dailies(&["session", "list"])).contains("run `dailies serve` first"));
    let _restarted = sandbox.serve();
}

#[test]
fn serve_logs_without_colour_codes_when_stderr_is_not_a_terminal() {
    let sandbox = Sandbox::new();
    let mut serve = sandbox.serve();

    serve.stop();

    let log = serve.log();
    assert!(log.contains("the Dailies host is running"), "{log}");
    assert!(
        !log.contains('\u{1b}'),
        "colour codes in a log file: {log:?}"
    );
}
