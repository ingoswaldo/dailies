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
    assert!(
        message.contains("quit the Dailies app or stop `dailies serve`"),
        "{message}"
    );
}

#[test]
fn commands_say_to_open_the_app_or_run_serve_when_no_host_runs() {
    let sandbox = Sandbox::new();

    let listed = sandbox.dailies(&["session", "list"]);

    assert!(!listed.status.success());
    assert!(
        stderr(&listed).contains("open the Dailies app or run `dailies serve`"),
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

#[test]
fn serve_keeps_private_keys_out_of_its_log_even_at_trace_level() {
    let sandbox = Sandbox::new();
    let repo = support::php_fixture(&sandbox);
    let mut serve = sandbox.serve_with(|command| {
        command.env("RUST_LOG", "trace");
    });
    support::assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    let created = sandbox.dailies(&["session", "create", "fixture", "feat-x"]);
    support::assert_success(&created);
    let url = support::stdout(&created)
        .lines()
        .find_map(|line| line.trim().strip_prefix("url"))
        .map(|url| url.trim().to_owned())
        .unwrap();
    support::assert_success(&sandbox.curl(&url));

    serve.stop();

    let log = serve.log();
    assert!(log.contains("TRACE"), "nothing was logged at trace level");
    let home = sandbox.home().canonicalize().unwrap();
    for key in [
        home.join("ca/ca.key"),
        home.join("certs/feat-x.fixture.localhost.key"),
    ] {
        let pem = std::fs::read_to_string(&key).unwrap();
        // Each base64 line of the key; any of them in the log would be part of the key.
        for line in pem.lines().filter(|line| !line.starts_with("-----")) {
            assert!(
                !log.contains(line),
                "part of {} reached the log",
                key.display()
            );
        }
    }
}
