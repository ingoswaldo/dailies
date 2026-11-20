//! `dailies session create --agent … --prompt …` and `dailies session agent start|stop`
//! against a running host (SE-10, AG-2).

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use support::{Sandbox, assert_success, commit_all, stderr, stdout, write};

/// An agent that records each launch's arguments in `agent.log`, in the folder it starts
/// in, then waits until it is stopped.
const FAKE_AGENT: &str = "#!/bin/sh\nprintf 'launch:%s\\n' \"$*\" >> agent.log\nexec sleep 600\n";

/// A host with the project `shop`, whose one process runs until it is stopped, and the
/// custom agent `fake`, which takes its first prompt after `--prompt`.
fn shop_with_fake_agent(sandbox: &Sandbox) {
    let agent = sandbox.path().join("bin/fake-agent");
    fs::create_dir_all(agent.parent().unwrap()).unwrap();
    fs::write(&agent, FAKE_AGENT).unwrap();
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
    let repo = sandbox.repo("shop");
    write(
        &repo,
        ".dailies.toml",
        "[processes]\nworker = \"exec sleep 60\"\n",
    );
    commit_all(&repo);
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
}

/// Waits up to ten seconds for the agent to have launched `count` times, and returns its
/// launches.
fn launches(sandbox: &Sandbox, count: usize) -> Vec<String> {
    let log = sandbox.home().join("worktrees/shop/feat-x/agent.log");
    for _ in 0..200 {
        let launches: Vec<String> = fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        if launches.len() >= count {
            return launches;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the agent never launched {count} times");
}

/// The line `session list` prints for `shop/feat-x`.
fn listed(sandbox: &Sandbox) -> String {
    let list = sandbox.dailies(&["session", "list"]);
    assert_success(&list);
    let text = stdout(&list);
    assert!(text.lines().next().unwrap().contains("AGENT"), "{text}");
    text.lines()
        .find(|line| line.starts_with("shop/feat-x"))
        .unwrap_or_else(|| panic!("no shop/feat-x in:\n{text}"))
        .to_owned()
}

#[test]
fn a_session_created_with_an_agent_runs_it_and_its_agent_stops_and_starts() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    shop_with_fake_agent(&sandbox);

    let created = sandbox.dailies(&[
        "session",
        "create",
        "shop",
        "feat-x",
        "--agent",
        "fake",
        "--prompt",
        "fix the cart",
    ]);

    assert_success(&created);
    assert!(stdout(&created).contains("Fake"), "{}", stdout(&created));
    assert_eq!(launches(&sandbox, 1), ["launch:--prompt fix the cart"]);
    let row = listed(&sandbox);
    assert!(row.contains("fake running"), "{row}");

    let stopped = sandbox.dailies(&["session", "agent", "stop", "shop/feat-x"]);
    assert_success(&stopped);
    let row = listed(&sandbox);
    assert!(row.contains("fake exited"), "{row}");
    assert!(
        row.contains(" running "),
        "the environment should still run: {row}"
    );

    let started = sandbox.dailies(&["session", "agent", "start", "shop/feat-x"]);
    assert_success(&started);
    assert_eq!(
        launches(&sandbox, 2),
        ["launch:--prompt fix the cart", "launch:"]
    );
    assert!(listed(&sandbox).contains("fake running"));
}

#[test]
fn starting_the_agent_again_resumes_and_new_starts_a_new_conversation() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    shop_with_fake_agent(&sandbox);
    assert_success(&sandbox.dailies(&["agent", "edit", "fake", "--resume-arg", "--continue"]));
    assert_success(&sandbox.dailies(&[
        "session",
        "create",
        "shop",
        "feat-x",
        "--agent",
        "fake",
        "--prompt",
        "fix the cart",
    ]));
    launches(&sandbox, 1);
    let stop = || assert_success(&sandbox.dailies(&["session", "agent", "stop", "shop/feat-x"]));

    stop();
    let resumed = sandbox.dailies(&["session", "agent", "start", "shop/feat-x"]);
    assert_success(&resumed);
    launches(&sandbox, 2);
    stop();
    let fresh = sandbox.dailies(&["session", "agent", "start", "shop/feat-x", "--new"]);
    assert_success(&fresh);

    assert_eq!(
        launches(&sandbox, 3),
        [
            "launch:--prompt fix the cart",
            "launch:--continue",
            "launch:"
        ]
    );
    assert!(stdout(&resumed).contains("Resumed"), "{}", stdout(&resumed));
    assert!(
        stdout(&fresh).contains("new conversation"),
        "{}",
        stdout(&fresh)
    );
}

#[test]
fn a_first_prompt_without_an_agent_is_refused() {
    let sandbox = Sandbox::new();

    let refused = sandbox.dailies(&["session", "create", "shop", "feat-x", "--prompt", "hi"]);

    assert!(!refused.status.success());
    assert!(stderr(&refused).contains("--agent"), "{}", stderr(&refused));
}
