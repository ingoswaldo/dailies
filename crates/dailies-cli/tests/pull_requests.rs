//! `dailies pr` and `dailies session keep` in a `pull-request` project (RV-5, RV-9), with a
//! fake `gh` first on the host's `PATH`.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use support::{Sandbox, Serve, assert_success, commit_all, git, stderr, stdout, write};

/// A `gh` logged in to github.com that lists the pull requests in `<state>/list.json` and,
/// asked to create one, logs its arguments to `<state>/create` and lists pull request 7.
const FAKE_GH: &str = r#"#!/bin/sh
state='STATE'
case "$1 $2" in
  "auth status") [ "$4" = github.com ] ;;
  "pr list") cat "$state/list.json" 2>/dev/null || echo '[]' ;;
  "pr create")
    printf '%s\n' "$*" > "$state/create"
    printf '[{"number":7,"state":"OPEN","isDraft":true,"url":"https://github.com/acme/shop/pull/7"}]\n' > "$state/list.json" ;;
  *) exit 2 ;;
esac
"#;

/// The `pull-request` project `shop` on GitHub with the session `shop/feat-x` and one
/// commit of its own, served with the fake `gh`. Returns the server, the worktree and the
/// fake's state folder.
fn project(sandbox: &Sandbox) -> (Serve, PathBuf, PathBuf) {
    let state = sandbox.path().join("gh-state");
    let bin = sandbox.path().join("bin");
    fs::create_dir_all(&state).unwrap();
    fs::create_dir_all(&bin).unwrap();
    let gh = bin.join("gh");
    fs::write(&gh, FAKE_GH.replace("STATE", state.to_str().unwrap())).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();

    let repo = sandbox.repo("shop");
    write(&repo, ".dailies.toml", "landing = \"pull-request\"\n");
    commit_all(&repo);
    let bare = sandbox.path().join("shop.git");
    git(
        &repo,
        &["init", "--quiet", "--bare", bare.to_str().unwrap()],
    );
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/shop.git",
        ],
    );
    git(
        &repo,
        &[
            "remote",
            "set-url",
            "--push",
            "origin",
            bare.to_str().unwrap(),
        ],
    );
    git(&repo, &["push", "--quiet", "origin", "main"]);

    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![bin];
    paths.extend(std::env::split_paths(&path));
    let path = std::env::join_paths(paths).unwrap();
    let serve = sandbox.serve_with(|command| {
        command.env("PATH", path);
    });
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
    (serve, worktree, state)
}

#[test]
fn pr_shows_the_pull_request_the_agent_opened() {
    let sandbox = Sandbox::new();
    let (_serve, _, state) = project(&sandbox);
    fs::write(
        state.join("list.json"),
        r#"[{"number":12,"state":"OPEN","isDraft":false,"url":"https://github.com/acme/shop/pull/12"}]"#,
    )
    .unwrap();

    let output = sandbox.dailies(&["pr", "shop/feat-x"]);

    assert_success(&output);
    assert_eq!(
        stdout(&output),
        "#12 · open on GitHub: https://github.com/acme/shop/pull/12\n"
    );
}

#[test]
fn pr_without_a_pull_request_says_how_to_create_one() {
    let sandbox = Sandbox::new();
    let (_serve, _, _) = project(&sandbox);

    let output = sandbox.dailies(&["pr", "shop/feat-x"]);

    assert_success(&output);
    let said = stdout(&output);
    assert!(said.contains("no pull request on GitHub yet"), "{said}");
    assert!(said.contains("Add the cart"), "the proposed title: {said}");
    assert!(said.contains("dailies pr shop/feat-x --create"), "{said}");
}

#[test]
fn pr_with_a_title_pushes_and_creates_a_draft_against_the_base_branch() {
    let sandbox = Sandbox::new();
    let (_serve, _, state) = project(&sandbox);

    let output = sandbox.dailies(&["pr", "shop/feat-x", "--title", "The cart", "--draft"]);

    assert_success(&output);
    assert_eq!(
        stdout(&output),
        "Created #7 · draft on GitHub: https://github.com/acme/shop/pull/7\n"
    );
    let create = fs::read_to_string(state.join("create")).unwrap();
    assert!(
        create.starts_with(
            "pr create --repo github.com/acme/shop --base main --head feat-x --title The cart"
        ) && create.trim_end().ends_with("--draft"),
        "{create}"
    );
}

#[test]
fn keep_refuses_while_the_pull_request_is_open_saying_why() {
    let sandbox = Sandbox::new();
    let (_serve, worktree, state) = project(&sandbox);
    git(&worktree, &["push", "--quiet", "-u", "origin", "feat-x"]);
    fs::write(
        state.join("list.json"),
        r#"[{"number":12,"state":"OPEN","isDraft":false,"url":"https://github.com/acme/shop/pull/12"}]"#,
    )
    .unwrap();

    let output = sandbox.dailies(&["session", "keep", "shop/feat-x", "--yes"]);

    assert!(!output.status.success());
    let said = stderr(&output);
    assert!(said.contains("#12 isn't merged yet"), "{said}");
}

#[test]
fn keep_after_the_merge_merges_nothing_and_says_so() {
    let sandbox = Sandbox::new();
    let (_serve, worktree, state) = project(&sandbox);
    git(&worktree, &["push", "--quiet", "-u", "origin", "feat-x"]);
    fs::write(
        state.join("list.json"),
        r#"[{"number":12,"state":"MERGED","isDraft":false,"url":"https://github.com/acme/shop/pull/12"}]"#,
    )
    .unwrap();

    let output = sandbox.dailies(&["session", "keep", "shop/feat-x", "--yes"]);

    assert_success(&output);
    let said = stdout(&output);
    assert!(
        said.starts_with("Kept shop/feat-x: merged through #12 on the code host"),
        "{said}"
    );
}
