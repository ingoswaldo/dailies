//! `dailies session keep` and `dailies session agent rebase` against a running host (RV-6).

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use support::{Sandbox, assert_success, git, stderr, stdout, write};

/// Gives `repo` a git identity and its own hooks folder, so Keep's commits don't depend on
/// the developer's git config.
fn configure(repo: &Path) {
    git(repo, &["config", "user.name", "Dailies Tests"]);
    git(repo, &["config", "user.email", "tests@dailies.invalid"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
    let hooks = repo.join(".git/hooks").display().to_string();
    git(repo, &["config", "core.hooksPath", &hooks]);
}

/// The project `shop`, added to the running host, with the session `shop/feat-x` whose
/// branch adds `cart.txt` in one commit. Returns the main checkout and the worktree.
fn kept_project(sandbox: &Sandbox) -> (PathBuf, PathBuf) {
    let repo = sandbox.repo("shop");
    configure(&repo);
    session_of(sandbox, repo)
}

fn session_of(sandbox: &Sandbox, repo: PathBuf) -> (PathBuf, PathBuf) {
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "shop", "feat-x"]));
    let worktree = sandbox
        .home()
        .canonicalize()
        .unwrap()
        .join("worktrees/shop/feat-x");
    write(&worktree, "cart.txt", "a cart\n");
    git(&worktree, &["add", "--all"]);
    git(
        &worktree,
        &["commit", "--quiet", "--message", "Add the cart"],
    );
    (repo, worktree)
}

/// What `dailies <args>` prints, once it succeeded.
fn run(sandbox: &Sandbox, args: &[&str]) -> String {
    let output = sandbox.dailies(args);
    assert_success(&output);
    stdout(&output)
}

/// The subjects on `main`, newest first.
fn subjects(repo: &Path) -> Vec<String> {
    git(repo, &["log", "--format=%s", "main"])
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn keep_check_prints_where_the_merge_runs_its_preconditions_and_the_clean_up() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let (repo, _worktree) = kept_project(&sandbox);
    write(&repo, "routes/web.php", "<?php\n");

    let printed = run(&sandbox, &["session", "keep", "shop/feat-x", "--check"]);

    assert!(
        printed.starts_with("Keep shop/feat-x into main: 1 commit, 1 file, +1 -0\n"),
        "{printed}"
    );
    assert!(
        printed.contains(&format!(
            "The merge runs in the main checkout {}:",
            repo.display()
        )),
        "{printed}"
    );
    assert!(
        printed.contains("  ✓ on main, the base branch\n"),
        "{printed}"
    );
    assert!(
        printed.contains(
            "  ✗ 1 uncommitted change: routes/web.php\n      commit or stash them first\n"
        ),
        "{printed}"
    );
    assert!(
        printed.contains("  ✓ no active single session\n"),
        "{printed}"
    );
    assert!(printed.contains("Then clean up:\n  processes"), "{printed}");
    assert!(
        printed.contains("  branch    feat-x  (needs the worktree)"),
        "{printed}"
    );
    assert_eq!(subjects(&repo), ["fixture"]);
}

#[test]
fn keep_yes_commits_the_uncommitted_files_squashes_and_cleans_up() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let (repo, worktree) = kept_project(&sandbox);
    write(&worktree, "notes.txt", "uncommitted\n");

    let missing = sandbox.dailies(&["session", "keep", "shop/feat-x", "--yes"]);
    let kept = run(
        &sandbox,
        &[
            "session",
            "keep",
            "shop/feat-x",
            "--yes",
            "--commit-message",
            "Add notes",
        ],
    );

    assert!(!missing.status.success());
    assert!(
        stderr(&missing).contains("--commit-message"),
        "{}",
        stderr(&missing)
    );
    let hash = git(&repo, &["rev-parse", "--short", "main"]);
    assert!(
        kept.starts_with(&format!(
            "Kept shop/feat-x: squashed into main as {}\n",
            hash.trim()
        )),
        "{kept}"
    );
    assert!(kept.contains("  removed worktree"), "{kept}");
    assert!(kept.contains("Your main checkout may need"), "{kept}");
    assert_eq!(
        subjects(&repo),
        ["feat-x", "fixture"],
        "the default squash message names the branch, then each commit"
    );
    assert!(repo.join("notes.txt").exists() && repo.join("cart.txt").exists());
    assert!(!worktree.exists());
    assert!(!run(&sandbox, &["session", "list"]).contains("shop/feat-x"));
}

#[test]
fn keep_with_merge_and_leave_database_keeps_the_database_unowned() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let repo = sandbox.repo("shop");
    configure(&repo);
    write(&repo, ".gitignore", ".env\n/database/*.sqlite\n");
    write(
        &repo,
        ".dailies.toml",
        "[copy]\nfiles = [\".env\"]\n\n[env.set]\nDB_DATABASE = \"{{database}}\"\n\n\
         [database]\nmode = \"empty\"\n\n[database.connection]\nkeys = \"DB_*\"\n",
    );
    git(&repo, &["add", "--all"]);
    git(
        &repo,
        &["commit", "--quiet", "--message", "add .dailies.toml"],
    );
    write(&repo, ".env", "APP_NAME=shop\nDB_CONNECTION=sqlite\n");
    let (repo, worktree) = session_of(&sandbox, repo);

    let kept = run(
        &sandbox,
        &[
            "session",
            "keep",
            "shop/feat-x",
            "--yes",
            "--strategy",
            "merge",
            "--leave",
            "database",
        ],
    );

    assert_eq!(subjects(&repo)[0], "Merge branch 'feat-x' into main");
    assert!(kept.contains("  left    database"), "{kept}");
    // The SQLite file is in the worktree, which the branch needs: they stay too.
    assert!(kept.contains("  left    worktree"), "{kept}");
    assert!(worktree.join("database/database.sqlite").exists());
    assert!(!run(&sandbox, &["session", "list"]).contains("shop/feat-x"));
}

#[test]
fn a_refused_keep_prints_every_reason_and_changes_nothing() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let (repo, worktree) = kept_project(&sandbox);
    let agent = sandbox.path().join("bin/fake-agent");
    fs::create_dir_all(agent.parent().unwrap()).unwrap();
    fs::write(&agent, "#!/bin/sh\nexec sleep 600\n").unwrap();
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
    assert_success(&sandbox.dailies(&["agent", "add", "Fake", "--", agent.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "shop", "--single", "--agent", "fake"]));
    write(&repo, "routes/web.php", "<?php\n");

    let refused = sandbox.dailies(&["session", "keep", "shop/feat-x", "--yes"]);

    assert!(!refused.status.success());
    let said = stderr(&refused);
    assert!(said.contains("nothing has changed"), "{said}");
    assert!(said.contains("routes/web.php"), "{said}");
    assert!(said.contains("Fake on main"), "{said}");
    assert_eq!(subjects(&repo), ["fixture"]);
    assert!(worktree.exists());
}

#[test]
fn a_conflict_suggests_asking_the_agent_to_rebase() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let (repo, worktree) = kept_project(&sandbox);
    write(&worktree, "README.md", "# the branch's\n");
    git(
        &worktree,
        &["commit", "--quiet", "--all", "--message", "Rename"],
    );
    write(&repo, "README.md", "# main's\n");
    git(
        &repo,
        &["commit", "--quiet", "--all", "--message", "Rename on main"],
    );

    let conflict = sandbox.dailies(&["session", "keep", "shop/feat-x", "--yes"]);
    let asked = sandbox.dailies(&["session", "agent", "rebase", "shop/feat-x"]);

    assert!(!conflict.status.success());
    let said = stderr(&conflict);
    assert!(said.contains("conflicts in:\n  README.md"), "{said}");
    assert!(
        said.contains("`dailies session agent rebase shop/feat-x`"),
        "{said}"
    );
    assert!(!asked.status.success());
    assert!(
        stderr(&asked).contains("has no agent"),
        "{}",
        stderr(&asked)
    );
    assert!(worktree.exists());
    assert_eq!(subjects(&repo), ["Rename on main", "fixture"]);
}

#[test]
fn keep_without_yes_asks_first_and_does_nothing_unless_told_yes() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let (repo, worktree) = kept_project(&sandbox);

    let declined = sandbox.dailies_with_input(&["session", "keep", "shop/feat-x"], "n\n");

    assert!(!declined.status.success());
    assert!(
        stderr(&declined).contains("Keep shop/feat-x?"),
        "{}",
        stderr(&declined)
    );
    assert!(worktree.exists());
    assert_eq!(subjects(&repo), ["fixture"]);

    let accepted = sandbox.dailies_with_input(&["session", "keep", "shop/feat-x"], "y\n");

    assert_success(&accepted);
    assert_eq!(subjects(&repo), ["Add the cart", "fixture"]);
}
