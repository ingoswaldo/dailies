//! `dailies config show <project>` through the real binary (PR-5).

mod support;

use support::{Sandbox, assert_success, stderr, stdout};

#[test]
fn config_show_prints_the_effective_config_and_where_each_value_came_from() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("shop");
    support::write(&repo, ".dailies.toml", "stack = \"laravel\"\n");
    support::commit_all(&repo);
    support::write(
        &repo,
        ".dailies.local.toml",
        "[database.admin]\nuser = \"me\"\n",
    );
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));

    let shown = sandbox.dailies(&["config", "show", "shop"]);

    assert_success(&shown);
    let text = stdout(&shown);
    let line = |key: &str| {
        text.lines()
            .find(|line| line.starts_with(&format!("{key} = ")))
            .unwrap_or_else(|| panic!("no {key} in:\n{text}"))
    };
    assert!(line("stack").ends_with("# .dailies.toml"), "{text}");
    assert!(line("user").contains("\"me\""), "{text}");
    assert!(line("user").ends_with("# .dailies.local.toml"), "{text}");
    assert!(line("APP_URL").ends_with("# laravel preset"), "{text}");
}

#[test]
fn config_show_notes_on_stderr_that_new_sessions_wont_read_an_uncommitted_dailies_toml() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("shop");
    support::write(&repo, ".dailies.toml", "stack = \"laravel\"\n");
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));

    let shown = sandbox.dailies(&["config", "show", "shop"]);

    assert_success(&shown);
    let note = stderr(&shown);
    assert!(note.contains(".dailies.toml isn't committed"), "{note}");
    assert!(
        note.contains("new worktree sessions won't read it"),
        "{note}"
    );
    let text = stdout(&shown);
    assert!(text.contains("stack = \"laravel\""), "{text}");
    assert!(!text.contains("isn't committed"), "{text}");
}

#[test]
fn config_show_fails_naming_the_file_and_line_of_an_unknown_key() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("shop");
    support::write(
        &repo,
        ".dailies.toml",
        "stack = \"laravel\"\nstak = \"x\"\n",
    );
    support::commit_all(&repo);
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));

    let shown = sandbox.dailies(&["config", "show", "shop"]);

    assert!(!shown.status.success(), "{}", stdout(&shown));
    let message = stderr(&shown);
    let path = repo.join(".dailies.toml");
    assert!(message.contains(&path.display().to_string()), "{message}");
    assert!(message.contains("line 2"), "{message}");
    assert!(message.contains("unknown field `stak`"), "{message}");
    assert_eq!(stdout(&shown), "");
}
