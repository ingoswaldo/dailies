//! `dailies agent add`, `list`, `edit` and `remove` against a running host (AG-1, AG-3).

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use support::{Sandbox, Serve, assert_success, stderr, stdout};

/// A host whose `PATH` is one folder, holding an executable `fake-agent`, and whose `HOME`
/// is empty. Returns the host and where `fake-agent` is.
fn serve_with_fake_agent(sandbox: &Sandbox) -> (Serve, PathBuf) {
    let bin = sandbox.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let agent = bin.join("fake-agent");
    fs::write(&agent, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
    let user_home = sandbox.path().join("user-home");
    fs::create_dir_all(&user_home).unwrap();
    let serve = sandbox.serve_with(|command| {
        command.env("PATH", &bin).env("HOME", &user_home);
    });
    (serve, agent)
}

/// The line `agent list` prints for the agent named `name`.
fn listed(sandbox: &Sandbox, name: &str) -> Option<String> {
    let list = sandbox.dailies(&["agent", "list"]);
    assert_success(&list);
    stdout(&list)
        .lines()
        .find(|line| line.starts_with(&format!("{name} ")))
        .map(str::to_owned)
}

#[test]
fn list_shows_the_built_ins_and_whether_each_was_found() {
    let sandbox = Sandbox::new();
    let (_serve, _) = serve_with_fake_agent(&sandbox);

    let list = sandbox.dailies(&["agent", "list"]);

    assert_success(&list);
    let text = stdout(&list);
    let header = text.lines().next().unwrap();
    for column in ["NAME", "KEY", "KIND", "COMMAND", "RESUME", "FOUND"] {
        assert!(header.contains(column), "{text}");
    }
    let claude = listed(&sandbox, "Claude Code").unwrap();
    for cell in [
        "claude-code",
        "built in",
        "claude",
        "by id: --session-id, --resume",
        "not found",
    ] {
        assert!(claude.contains(cell), "{claude}");
    }
    let codex = listed(&sandbox, "Codex").unwrap();
    assert!(
        codex.contains("by reported id: resume, else resume"),
        "{codex}"
    );
    for name in ["Codex", "Gemini CLI", "OpenCode"] {
        assert!(listed(&sandbox, name).is_some(), "no {name} in:\n{text}");
    }
}

#[test]
fn an_agent_can_be_added_listed_edited_and_removed() {
    let sandbox = Sandbox::new();
    let (_serve, fake_agent) = serve_with_fake_agent(&sandbox);

    let added = sandbox.dailies(&[
        "agent",
        "add",
        "My Agent",
        "--prompt-flag",
        "--message",
        "--resume-start-flag",
        "--session",
        "--resume-flag",
        "--resume",
        "--",
        "fake-agent",
        "--model",
        "sonnet",
    ]);
    assert_success(&added);
    assert!(stdout(&added).contains("my-agent"), "{}", stdout(&added));
    let row = listed(&sandbox, "My Agent").unwrap();
    for cell in [
        "my-agent",
        "custom",
        "fake-agent --model sonnet",
        "by id: --session, --resume",
        fake_agent.to_str().unwrap(),
    ] {
        assert!(row.contains(cell), "{cell} not in {row}");
    }

    let edited = sandbox.dailies(&[
        "agent",
        "edit",
        "my-agent",
        "--name",
        "Renamed",
        "--no-prompt",
        "--no-resume",
        "--",
        "missing-agent",
        "--yes",
    ]);
    assert_success(&edited);
    let row = listed(&sandbox, "Renamed").unwrap();
    for cell in [
        "my-agent",
        "missing-agent --yes",
        "starts fresh",
        "not found",
    ] {
        assert!(row.contains(cell), "{cell} not in {row}");
    }

    let removed = sandbox.dailies(&["agent", "remove", "my-agent"]);
    assert_success(&removed);
    assert!(stdout(&removed).contains("Renamed"), "{}", stdout(&removed));
    assert_eq!(listed(&sandbox, "Renamed"), None);
}

#[test]
fn an_agent_whose_command_is_not_on_path_lists_as_not_found() {
    let sandbox = Sandbox::new();
    let (_serve, _) = serve_with_fake_agent(&sandbox);

    let added = sandbox.dailies(&["agent", "add", "Later", "--", "not-installed"]);

    assert_success(&added);
    let row = listed(&sandbox, "Later").unwrap();
    assert!(row.contains("not found"), "{row}");
}

#[test]
fn editing_a_built_in_fails_and_says_to_add_a_custom_agent() {
    let sandbox = Sandbox::new();
    let (_serve, _) = serve_with_fake_agent(&sandbox);

    let edited = sandbox.dailies(&["agent", "edit", "claude-code", "--name", "Claude"]);
    let removed = sandbox.dailies(&["agent", "remove", "claude-code"]);

    for output in [edited, removed] {
        assert!(!output.status.success());
        assert!(
            stderr(&output).contains("add a custom agent"),
            "{}",
            stderr(&output)
        );
    }
}

#[test]
fn add_needs_a_command_after_the_double_dash() {
    let sandbox = Sandbox::new();

    let added = sandbox.dailies(&["agent", "add", "Aider", "aider"]);

    assert!(!added.status.success());
}

#[test]
fn only_one_prompt_argument_option_is_taken() {
    let sandbox = Sandbox::new();

    let both = sandbox.dailies(&[
        "agent",
        "edit",
        "aider",
        "--prompt-positional",
        "--no-prompt",
    ]);

    assert!(!both.status.success());
    assert!(
        stderr(&both).contains("cannot be used with"),
        "{}",
        stderr(&both)
    );
}

#[test]
fn edit_without_a_change_fails_and_says_so() {
    let sandbox = Sandbox::new();
    let (_serve, _) = serve_with_fake_agent(&sandbox);
    assert_success(&sandbox.dailies(&["agent", "add", "Aider", "--", "aider"]));

    let edited = sandbox.dailies(&["agent", "edit", "aider"]);

    assert!(!edited.status.success());
    assert!(
        stderr(&edited).contains("nothing to change"),
        "{}",
        stderr(&edited)
    );
}
