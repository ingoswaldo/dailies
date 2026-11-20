//! `dailies push` against a running host (RV-8).

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::path::PathBuf;

use support::{Sandbox, assert_success, commit_all, git, stderr, stdout, write};

/// The project `shop`, with the remotes `remotes`, added to the running host with the
/// session `shop/feat-x` and one commit on its branch. Returns the worktree.
fn session(sandbox: &Sandbox, remotes: &[&str]) -> PathBuf {
    let repo = sandbox.repo("shop");
    for remote in remotes {
        let bare = sandbox.path().join(format!("{remote}.git"));
        git(
            &repo,
            &["init", "--quiet", "--bare", bare.to_str().unwrap()],
        );
        git(&repo, &["remote", "add", remote, bare.to_str().unwrap()]);
    }
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "shop", "feat-x"]));
    let worktree = sandbox
        .home()
        .canonicalize()
        .unwrap()
        .join("worktrees/shop/feat-x");
    write(&worktree, "cart.txt", "a cart\n");
    commit_all(&worktree);
    worktree
}

#[test]
fn push_prints_what_went_where_and_the_upstream_it_set() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let worktree = session(&sandbox, &["origin"]);

    let output = sandbox.dailies(&["push", "shop/feat-x"]);

    assert_success(&output);
    assert_eq!(
        stdout(&output),
        "Pushed 2 commits of feat-x to origin/feat-x\n\
         feat-x now tracks origin/feat-x\n"
    );
    assert_eq!(
        git(
            &worktree,
            &["rev-parse", "--abbrev-ref", "feat-x@{upstream}"]
        ),
        "origin/feat-x\n"
    );
}

#[test]
fn push_without_a_remote_fails_saying_why() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    session(&sandbox, &[]);

    let output = sandbox.dailies(&["push", "shop/feat-x"]);

    assert!(!output.status.success());
    let said = stderr(&output);
    assert!(
        said.contains("shop/feat-x can't be pushed") && said.contains("no remote"),
        "{said}"
    );
}
