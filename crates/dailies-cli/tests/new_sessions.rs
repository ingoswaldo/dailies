//! `session create` on an existing branch, with `--base` and `--database`, through the real
//! binary (the acceptance criteria of issue #26).

mod support;

use std::path::PathBuf;

use support::{Sandbox, assert_success, commit_all, git, stderr, stdout, write};

/// A project `shop` on SQLite whose config clones the main checkout's database, with the
/// local branch `teammate` and the branch `develop`, added to the host `sandbox` runs.
fn sqlite_project(sandbox: &Sandbox) -> PathBuf {
    let repo = sandbox.repo("shop");
    write(&repo, ".gitignore", ".env\n/database/*.sqlite\n");
    write(
        &repo,
        ".dailies.toml",
        "[copy]\nfiles = [\".env\"]\n[env.set]\nDB_DATABASE = \"{{database}}\"\n\
         [database]\nmode = \"clone\"\n[database.connection]\nkeys = \"DB_*\"\n",
    );
    commit_all(&repo);
    write(&repo, ".env", "DB_CONNECTION=sqlite\n");
    write(&repo, "database/database.sqlite", "");
    git(&repo, &["branch", "develop"]);
    git(&repo, &["branch", "teammate"]);
    let path = repo.to_str().expect("a UTF-8 path");
    assert_success(&sandbox.dailies(&["project", "add", path]));
    repo
}

#[test]
fn an_existing_local_branch_works_and_the_output_says_cut_keeps_it() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let repo = sqlite_project(&sandbox);

    let created = sandbox.dailies(&["session", "create", "shop", "teammate"]);
    assert_success(&created);
    let cut = sandbox.dailies(&["session", "cut", "shop/teammate", "--yes"]);
    assert_success(&cut);

    let created = stdout(&created);
    assert!(
        created.contains("on the existing branch teammate"),
        "{created}"
    );
    assert!(
        created.contains("cutting the session keeps it"),
        "{created}"
    );
    let cut = stdout(&cut);
    assert!(cut.contains("kept    branch teammate"), "{cut}");
    assert!(
        git(&repo, &["branch", "--list", "teammate"]).contains("teammate"),
        "the branch is gone"
    );
}

#[test]
fn base_and_database_are_used() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    sqlite_project(&sandbox);

    let created = sandbox.dailies(&[
        "session",
        "create",
        "shop",
        "feat-x",
        "--base",
        "develop",
        "--database",
        "shared",
    ]);
    assert_success(&created);

    let created = stdout(&created);
    assert!(
        created.contains("which Dailies created, with the base branch develop"),
        "{created}"
    );
    assert!(
        created.contains("cutting the session removes it"),
        "{created}"
    );
    let worktree = sandbox
        .home()
        .canonicalize()
        .unwrap()
        .join("worktrees/shop/feat-x");
    // Shared: the session uses the main checkout's file, so its worktree has none.
    assert!(worktree.exists());
    assert!(!worktree.join("database/database.sqlite").exists());
}

#[test]
fn a_refused_branch_fails_saying_why() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let repo = sqlite_project(&sandbox);
    git(&repo, &["switch", "--quiet", "develop"]);

    let refused = sandbox.dailies(&["session", "create", "shop", "develop", "--base", "main"]);

    assert!(!refused.status.success());
    let message = stderr(&refused);
    assert!(
        message.contains("develop is already checked out"),
        "{message}"
    );
    assert!(message.contains("the main checkout"), "{message}");
}
