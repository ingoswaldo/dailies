//! `dailies session create --single`, `dailies session end` and the other session commands
//! on single sessions, against a running host (SE-1, SE-5, SE-8).

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use support::{Sandbox, assert_success, stderr, stdout};

/// The project `shop` and the custom agent `fake`, which takes its first prompt after
/// `--prompt` and records each launch's arguments outside the main checkout. Returns the
/// launch log.
fn shop_with_fake_agent(sandbox: &Sandbox) -> PathBuf {
    let log = sandbox.path().join("agent.log");
    let agent = sandbox.path().join("bin/fake-agent");
    fs::create_dir_all(agent.parent().unwrap()).unwrap();
    fs::write(
        &agent,
        format!(
            "#!/bin/sh\nprintf 'launch:%s in %s\\n' \"$*\" \"$(pwd -P)\" >> '{}'\nexec sleep 600\n",
            log.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
    let repo = sandbox.repo("shop");
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&[
        "agent",
        "add",
        "Fake",
        "--prompt-flag",
        "--prompt",
        "--",
        agent.to_str().unwrap(),
    ]));
    log
}

/// Waits up to ten seconds for the agent's first launch, and returns it.
fn first_launch(log: &PathBuf) -> String {
    for _ in 0..200 {
        if let Some(line) = fs::read_to_string(log).unwrap_or_default().lines().next() {
            return line.to_owned();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the agent never launched");
}

fn create_single(sandbox: &Sandbox, extra: &[&str]) -> std::process::Output {
    let mut args = vec!["session", "create", "shop", "--single", "--agent", "fake"];
    args.extend_from_slice(extra);
    sandbox.dailies(&args)
}

#[test]
fn a_single_session_is_created_listed_and_ended() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let log = shop_with_fake_agent(&sandbox);
    let repo = sandbox.path().join("repos/shop").canonicalize().unwrap();

    let created = create_single(&sandbox, &["--prompt", "fix the cart"]);

    assert_success(&created);
    let printed = stdout(&created);
    assert!(
        printed.starts_with(
            "Created the single session shop/fake-on-main (Fake on main), in the main checkout\n  mode      single\n"
        ),
        "{printed}"
    );
    assert!(
        printed.contains(&format!("  in the main checkout, {}", repo.display())),
        "{printed}"
    );
    assert_eq!(
        first_launch(&log),
        format!("launch:--prompt fix the cart in {}", repo.display())
    );
    let listed = stdout(&sandbox.dailies(&["session", "list"]));
    let row = listed
        .lines()
        .find(|line| line.starts_with("shop/fake-on-main"))
        .unwrap_or_else(|| panic!("{listed}"));
    assert!(row.contains("  single  "), "{row}");
    assert!(row.contains("in the main checkout"), "{row}");

    let ended = sandbox.dailies(&["session", "end", "shop/fake-on-main"]);

    assert_success(&ended);
    assert_eq!(
        stdout(&ended),
        "Ended shop/fake-on-main (Fake on main); the main checkout is as its agent left it\n"
    );
    assert_eq!(
        stdout(&sandbox.dailies(&["session", "list"])),
        "No sessions.\n"
    );
}

#[test]
fn a_second_single_session_needs_anyway() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    shop_with_fake_agent(&sandbox);
    assert_success(&create_single(&sandbox, &[]));

    let refused = create_single(&sandbox, &[]);
    let anyway = create_single(&sandbox, &["--anyway"]);

    assert!(!refused.status.success());
    let message = stderr(&refused);
    assert!(
        message.contains("shop already has an active single session in its main checkout:"),
        "{message}"
    );
    assert!(
        message.contains("shop/fake-on-main  Fake on main"),
        "{message}"
    );
    assert!(
        message.contains("--anyway starts another one, working in the same main checkout"),
        "{message}"
    );
    assert_success(&anyway);
}

#[test]
fn an_undetected_agent_is_reported_as_such_even_while_a_single_session_is_active() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    shop_with_fake_agent(&sandbox);
    assert_success(&sandbox.dailies(&["agent", "add", "Gone", "--", "/nonexistent/gone-agent"]));
    assert_success(&create_single(&sandbox, &[]));

    let refused = sandbox.dailies(&["session", "create", "shop", "--single", "--agent", "gone"]);

    assert!(!refused.status.success());
    let message = stderr(&refused);
    assert!(message.contains("Gone isn't detected"), "{message}");
    assert!(!message.contains("--anyway"), "{message}");
}

#[test]
fn worktree_commands_on_a_single_session_fail_with_the_cores_message() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    shop_with_fake_agent(&sandbox);
    assert_success(&create_single(&sandbox, &[]));

    let stopped = sandbox.dailies(&["session", "stop", "shop/fake-on-main"]);

    assert!(!stopped.status.success());
    assert!(
        stderr(&stopped).contains(
            "shop/fake-on-main is a single session: it works in the main checkout, with no \
             environment of its own, so there is nothing to stop: stop its agent, or end the \
             session"
        ),
        "{}",
        stderr(&stopped)
    );
}

#[test]
fn single_takes_no_branch_and_needs_an_agent() {
    let sandbox = Sandbox::new();

    let with_branch = sandbox.dailies(&[
        "session", "create", "shop", "feat-x", "--single", "--agent", "fake",
    ]);
    let without_agent = sandbox.dailies(&["session", "create", "shop", "--single"]);

    assert!(!with_branch.status.success());
    assert!(
        stderr(&with_branch).contains("cannot be used with"),
        "{}",
        stderr(&with_branch)
    );
    assert!(!without_agent.status.success());
    assert!(
        stderr(&without_agent).contains("--agent"),
        "{}",
        stderr(&without_agent)
    );
}
