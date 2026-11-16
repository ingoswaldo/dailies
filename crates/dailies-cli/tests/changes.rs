//! `dailies changes list`, `diff`, `stage`, `unstage`, `discard` and `commit` against a
//! running host (RV-1, RV-2).

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::path::PathBuf;

use support::{Sandbox, assert_success, git, stderr, stdout, write};

/// The project `shop` added to the running host with the session `shop/feat-x`, its
/// commits made as `Dailies Tests`. Returns the worktree.
fn session(sandbox: &Sandbox) -> PathBuf {
    let repo = sandbox.repo("shop");
    git(&repo, &["config", "user.name", "Dailies Tests"]);
    git(&repo, &["config", "user.email", "tests@dailies.invalid"]);
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "shop", "feat-x"]));
    sandbox
        .home()
        .canonicalize()
        .unwrap()
        .join("worktrees/shop/feat-x")
}

/// What `dailies <args>` prints, once it succeeded.
fn run(sandbox: &Sandbox, args: &[&str]) -> String {
    let output = sandbox.dailies(args);
    assert_success(&output);
    stdout(&output)
}

#[test]
fn changes_list_prints_each_file_then_the_totals() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let worktree = session(&sandbox);
    write(&worktree, "README.md", "# changed\nmore\n");
    write(&worktree, "notes/todo.txt", "untracked\n");

    let listed = run(&sandbox, &["changes", "list", "shop/feat-x"]);

    assert_eq!(
        listed,
        "M  unstaged       README.md  +2 -1\n\
         U  unstaged       notes/todo.txt  +1 -0\n\
         \n\
         2 files, +3 -1 uncommitted\n"
    );
}

#[test]
fn changes_list_with_branch_prints_the_branch_changes_and_its_commits() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let worktree = session(&sandbox);
    write(&worktree, "cart.txt", "1\n2\n");
    git(&worktree, &["add", "cart.txt"]);
    git(
        &worktree,
        &["commit", "--quiet", "--message", "add the cart"],
    );
    write(&worktree, "README.md", "# changed\n");

    let listed = run(&sandbox, &["changes", "list", "shop/feat-x", "--branch"]);

    let id = git(&worktree, &["rev-parse", "--short", "HEAD"]);
    assert_eq!(
        listed,
        format!(
            "M  README.md  +1 -1\n\
             A  cart.txt  +2 -0\n\
             \n\
             2 files, +3 -1 on this branch, against main\n\
             \n\
             Commits on this branch: 1\n  \
             {}  add the cart  (Dailies Tests)\n",
            id.trim()
        )
    );
}

#[test]
fn changes_diff_prints_a_unified_diff() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let worktree = session(&sandbox);
    write(&worktree, "README.md", "# changed\n");

    let diff = run(&sandbox, &["changes", "diff", "shop/feat-x", "README.md"]);

    assert_eq!(
        diff,
        "--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-# fixture\n+# changed\n"
    );
}

#[test]
fn changes_stage_and_unstage_move_files_in_and_out_of_the_index() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let worktree = session(&sandbox);
    write(&worktree, "README.md", "# changed\n");
    write(&worktree, "todo.txt", "untracked\n");
    let staged = || git(&worktree, &["diff", "--cached", "--name-only"]);

    assert_eq!(
        run(&sandbox, &["changes", "stage", "shop/feat-x", "README.md"]),
        "Staged README.md in shop/feat-x\n"
    );
    assert_eq!(staged(), "README.md\n");
    run(
        &sandbox,
        &["changes", "unstage", "shop/feat-x", "README.md"],
    );
    assert_eq!(staged(), "");
    run(&sandbox, &["changes", "stage", "shop/feat-x", "--all"]);
    assert_eq!(staged(), "README.md\ntodo.txt\n");
    run(&sandbox, &["changes", "unstage", "shop/feat-x", "--all"]);
    assert_eq!(staged(), "");
}

#[test]
fn changes_discard_with_yes_returns_the_files_to_their_last_commit() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let worktree = session(&sandbox);
    write(&worktree, "README.md", "# changed\n");
    write(&worktree, "todo.txt", "untracked\n");

    let discarded = run(
        &sandbox,
        &[
            "changes",
            "discard",
            "shop/feat-x",
            "README.md",
            "todo.txt",
            "--yes",
        ],
    );

    assert_eq!(discarded, "Discarded 2 files in shop/feat-x\n");
    assert_eq!(
        fs::read_to_string(worktree.join("README.md")).unwrap(),
        "# fixture\n"
    );
    assert!(!worktree.join("todo.txt").exists());
}

#[test]
fn changes_discard_asks_first_and_discards_nothing_without_a_yes() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let worktree = session(&sandbox);
    write(&worktree, "README.md", "# changed\n");

    let output =
        sandbox.dailies_with_input(&["changes", "discard", "shop/feat-x", "README.md"], "n\n");

    assert!(!output.status.success());
    let asked = stderr(&output);
    assert!(asked.contains("can't be undone"), "{asked}");
    assert!(
        asked.contains("  README.md goes back to how it was last committed"),
        "{asked}"
    );
    assert_eq!(
        fs::read_to_string(worktree.join("README.md")).unwrap(),
        "# changed\n"
    );
}

#[test]
fn changes_commit_commits_the_staged_changes() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let worktree = session(&sandbox);
    write(&worktree, "README.md", "# changed\n");
    run(&sandbox, &["changes", "stage", "shop/feat-x", "--all"]);

    let committed = run(
        &sandbox,
        &[
            "changes",
            "commit",
            "shop/feat-x",
            "--message",
            "Update the readme",
        ],
    );

    let id = git(&worktree, &["rev-parse", "--short", "HEAD"]);
    assert_eq!(
        committed,
        format!("Committed {} in shop/feat-x\n", id.trim())
    );
    assert_eq!(
        git(&worktree, &["log", "-1", "--format=%s"]),
        "Update the readme\n"
    );
}

#[test]
fn a_path_the_changes_do_not_list_fails_with_a_clear_message() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let worktree = session(&sandbox);
    write(&worktree, "README.md", "# changed\n");

    let output = sandbox.dailies(&[
        "changes",
        "discard",
        "shop/feat-x",
        "../outside.txt",
        "--yes",
    ]);
    let unlisted = sandbox.dailies(&["changes", "stage", "shop/feat-x", "app.txt"]);

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("goes up with `..`"),
        "{}",
        stderr(&output)
    );
    assert!(!unlisted.status.success());
    assert!(
        stderr(&unlisted).contains("`app.txt` isn't one of the uncommitted changes"),
        "{}",
        stderr(&unlisted)
    );
}
