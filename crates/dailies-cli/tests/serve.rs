//! `dailies serve` is the one host (ADR-0001, NF-10); every other command is its client.

mod support;

use support::{Sandbox, Signal, stderr};

#[test]
fn a_second_serve_refuses_to_start_while_the_first_runs() {
    let sandbox = Sandbox::new();
    let first = sandbox.serve();

    let second = sandbox.dailies(&["serve", "--proxy-port", "0", "--http-port", "0"]);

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
    support::assert_signal_stops_serve_and_its_sessions(Signal::SIGTERM);
}

#[test]
fn closing_the_terminal_stops_serve_and_every_session_process() {
    support::assert_signal_stops_serve_and_its_sessions(Signal::SIGHUP);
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

#[test]
fn serve_keeps_process_commands_out_of_its_log() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("quiet");
    support::write(
        &repo,
        ".dailies.toml",
        "[processes]\nworker = \"API_KEY=hunter2 exec sleep 60\"\n",
    );
    support::commit_all(&repo);
    let mut serve = sandbox.serve();
    support::assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    support::assert_success(&sandbox.dailies(&["session", "create", "quiet", "feat-x"]));

    serve.stop();

    let log = serve.log();
    assert!(log.contains("started a process"), "{log}");
    assert!(
        !log.contains("hunter2"),
        "a process command reached the log:\n{log}"
    );
}
