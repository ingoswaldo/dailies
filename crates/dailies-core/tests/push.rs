//! Pushing a session's branch (RV-8) through the core's API, against bare remotes: which
//! remote it goes to, the upstream it sets, what the changes view says is left to push, a
//! push the remote rejects, Commit & push, and what Cut then counts as lost (SE-8).

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use dailies_core::api::{ErrorKind, NewAgent, ProjectChoices, SessionChoices};
use dailies_core::view_models::{
    ChangesKindView, ListingView, LossView, LossesView, PromptArgumentView, PushView,
    ResumeArgumentView,
};
use support::{TestHost, commit_all, git, remote_with};

/// A host with the project `shop`, whose main checkout has the remotes `remotes`, all
/// empty, and its worktree session `shop/feat-x` with one commit of its own. Returns the
/// worktree and each remote's bare repository.
async fn session(remotes: &[&str]) -> (TestHost, PathBuf, Vec<PathBuf>) {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    configure(&repo);
    let bares = remotes
        .iter()
        .map(|remote| remote_with(&host, &repo, remote, &[]))
        .collect();
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let worktree = session.worktree.unwrap();
    commit_file(&worktree, "cart.txt", "add the cart");
    (host, worktree, bares)
}

/// Gives `repo` a git identity and its own hooks folder, so the core's commits and pushes
/// don't depend on the developer's git config.
fn configure(repo: &Path) {
    git(repo, &["config", "user.name", "Dailies Tests"]);
    git(repo, &["config", "user.email", "tests@dailies.invalid"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
    let hooks = repo.join(".git/hooks").display().to_string();
    git(repo, &["config", "core.hooksPath", &hooks]);
}

/// Commits a new file `name` in `checkout`.
fn commit_file(checkout: &Path, name: &str, message: &str) {
    fs::write(checkout.join(name), format!("{message}\n")).unwrap();
    commit_all(checkout, message);
}

/// The commit `reference` names in `repo`.
fn commit_of(repo: &Path, reference: &str) -> String {
    git(repo, &["rev-parse", "--verify", reference])
        .trim()
        .to_owned()
}

/// The upstream of `branch` in `repo`, as `<remote>/<branch>`, or `None`.
fn upstream(repo: &Path, branch: &str) -> Option<String> {
    let listed = git(
        repo,
        &[
            "for-each-ref",
            "--format=%(upstream:short)",
            &format!("refs/heads/{branch}"),
        ],
    );
    Some(listed.trim().to_owned()).filter(|upstream| !upstream.is_empty())
}

async fn push_state(host: &TestHost, session: &str) -> Option<PushView> {
    host.core()
        .changes(session, ChangesKindView::Uncommitted)
        .await
        .unwrap()
        .push
}

#[tokio::test]
async fn a_branch_without_an_upstream_goes_to_the_only_remote_and_gets_one() {
    let (host, worktree, bares) = session(&["github"]).await;

    let before = push_state(&host, "shop/feat-x").await;
    let pushed = host.core().push("shop/feat-x").await.unwrap();
    let after = push_state(&host, "shop/feat-x").await;

    assert_eq!(
        before,
        Some(PushView {
            branch: "feat-x".to_owned(),
            remote: Some("github".to_owned()),
            commits: 2,
            has_upstream: false,
            refused: None,
        })
    );
    assert_eq!(
        (
            pushed.remote.as_str(),
            pushed.branch.as_str(),
            pushed.set_upstream
        ),
        ("github", "feat-x", true)
    );
    assert_eq!(
        commit_of(&bares[0], "refs/heads/feat-x"),
        commit_of(&worktree, "HEAD")
    );
    assert_eq!(
        upstream(&worktree, "feat-x").as_deref(),
        Some("github/feat-x")
    );
    assert_eq!(after, None);
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_branch_with_an_upstream_goes_to_its_remote_rather_than_origin() {
    let (host, worktree, bares) = session(&["origin", "fork"]).await;
    git(
        &worktree,
        &["push", "--quiet", "--set-upstream", "fork", "feat-x"],
    );
    commit_file(&worktree, "checkout.txt", "add the checkout");

    let before = push_state(&host, "shop/feat-x").await.unwrap();
    let pushed = host.core().push("shop/feat-x").await.unwrap();

    assert_eq!(
        (
            before.remote.as_deref(),
            before.commits,
            before.has_upstream
        ),
        (Some("fork"), 1, true)
    );
    assert_eq!(
        (pushed.remote.as_str(), pushed.commits, pushed.set_upstream),
        ("fork", 1, false)
    );
    assert_eq!(
        commit_of(&bares[1], "refs/heads/feat-x"),
        commit_of(&worktree, "HEAD")
    );
    assert_eq!(git(&bares[0], &["branch", "--list"]), "");
    assert_eq!(push_state(&host, "shop/feat-x").await, None);
    host.host.shutdown().await;
}

#[tokio::test]
async fn among_several_remotes_a_branch_without_an_upstream_goes_to_origin() {
    let (host, worktree, bares) = session(&["fork", "origin", "upstream"]).await;

    let pushed = host.core().push("shop/feat-x").await.unwrap();

    assert_eq!(pushed.remote, "origin");
    assert_eq!(
        commit_of(&bares[1], "refs/heads/feat-x"),
        commit_of(&worktree, "HEAD")
    );
    assert_eq!(
        upstream(&worktree, "feat-x").as_deref(),
        Some("origin/feat-x")
    );
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_repository_without_a_remote_is_refused_and_says_so() {
    let (host, worktree, _) = session(&[]).await;

    let state = push_state(&host, "shop/feat-x").await.unwrap();
    let refused = host.core().push("shop/feat-x").await.unwrap_err();

    assert_eq!((state.remote, state.has_upstream), (None, false));
    assert!(
        state.refused.as_deref().unwrap().contains("no remote"),
        "{:?}",
        state.refused
    );
    assert_eq!(refused.kind, ErrorKind::Conflict, "{refused:?}");
    assert!(
        refused.message.contains("shop/feat-x can't be pushed")
            && refused.message.contains("no remote"),
        "{refused:?}"
    );
    assert_eq!(upstream(&worktree, "feat-x"), None);
    host.host.shutdown().await;
}

#[tokio::test]
async fn several_remotes_without_origin_are_refused_naming_them() {
    let (host, worktree, bares) = session(&["fork", "upstream"]).await;

    let state = push_state(&host, "shop/feat-x").await.unwrap();
    let refused = host.core().push("shop/feat-x").await.unwrap_err();

    assert_eq!(state.remote, None);
    assert_eq!(refused.kind, ErrorKind::Conflict, "{refused:?}");
    assert!(
        refused
            .message
            .contains("several remotes (fork, upstream) and none is named origin"),
        "{refused:?}"
    );
    for bare in &bares {
        assert_eq!(git(bare, &["branch", "--list"]), "");
    }
    assert_eq!(upstream(&worktree, "feat-x"), None);
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_push_the_remote_rejects_fails_with_gits_words_and_neither_forces_nor_fetches() {
    let (host, worktree, bares) = session(&["origin"]).await;
    git(
        &worktree,
        &["push", "--quiet", "--set-upstream", "origin", "feat-x"],
    );
    let teammate = host.dir.path().join("teammate");
    git(
        host.dir.path(),
        &[
            "clone",
            "--quiet",
            "--branch",
            "feat-x",
            bares[0].to_str().unwrap(),
            teammate.to_str().unwrap(),
        ],
    );
    commit_file(&teammate, "theirs.txt", "a teammate's commit");
    git(&teammate, &["push", "--quiet", "origin", "feat-x"]);
    commit_file(&worktree, "mine.txt", "my commit");
    let tracking = commit_of(&worktree, "refs/remotes/origin/feat-x");

    let rejected = host.core().push("shop/feat-x").await.unwrap_err();

    assert_eq!(rejected.kind, ErrorKind::Failed, "{rejected:?}");
    assert!(
        rejected
            .message
            .contains("could not push shop/feat-x to origin")
            && rejected.message.contains("[rejected]"),
        "{rejected:?}"
    );
    assert_eq!(
        commit_of(&bares[0], "refs/heads/feat-x"),
        commit_of(&teammate, "HEAD")
    );
    assert_eq!(commit_of(&worktree, "refs/remotes/origin/feat-x"), tracking);
    let state = push_state(&host, "shop/feat-x").await.unwrap();
    assert_eq!((state.commits, state.has_upstream), (1, true));
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_single_session_pushes_the_main_checkouts_current_branch_and_changes_no_files() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    configure(&repo);
    let bare = remote_with(&host, &repo, "origin", &[]);
    git(&repo, &["switch", "--quiet", "--create", "topic"]);
    commit_file(&repo, "topic.txt", "work on the topic");
    fs::write(repo.join("draft.txt"), "not committed\n").unwrap();
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .add_agent(NewAgent {
            name: "Cat".to_owned(),
            command: "/bin/cat".to_owned(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::None,
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();
    let session = host
        .core()
        .create_single_session("shop", "cat", None, false)
        .await
        .unwrap();
    let status = git(&repo, &["status", "--porcelain"]);

    let state = push_state(&host, &session.reference()).await.unwrap();
    let pushed = host.core().push(&session.reference()).await.unwrap();

    assert_eq!(
        (state.branch.as_str(), state.remote.as_deref()),
        ("topic", Some("origin"))
    );
    assert_eq!(
        (
            pushed.branch.as_str(),
            pushed.remote_branch.as_str(),
            pushed.set_upstream
        ),
        ("topic", "topic", true)
    );
    assert_eq!(
        commit_of(&bare, "refs/heads/topic"),
        commit_of(&repo, "HEAD")
    );
    assert_eq!(git(&bare, &["branch", "--list", "main"]), "");
    assert_eq!(upstream(&repo, "topic").as_deref(), Some("origin/topic"));
    assert_eq!(git(&repo, &["status", "--porcelain"]), status);
    host.host.shutdown().await;
}

#[tokio::test]
async fn commit_and_push_commits_the_staged_files_then_pushes_them() {
    let (host, worktree, bares) = session(&["origin"]).await;
    fs::write(worktree.join("checkout.txt"), "a checkout\n").unwrap();
    host.core().stage("shop/feat-x", None).await.unwrap();

    let committed = host
        .core()
        .commit_and_push("shop/feat-x", "add the checkout")
        .await
        .unwrap();

    let pushed = committed.pushed.unwrap();
    assert_eq!((pushed.remote.as_str(), pushed.commits), ("origin", 3));
    assert_eq!(committed.push_failure, None);
    assert_eq!(
        git(&bares[0], &["log", "-1", "--format=%s", "feat-x"]),
        "add the checkout\n"
    );
    assert_eq!(push_state(&host, "shop/feat-x").await, None);
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_push_that_fails_after_commit_and_push_committed_says_the_commit_went_in() {
    let (host, worktree, _) = session(&[]).await;
    fs::write(worktree.join("checkout.txt"), "a checkout\n").unwrap();
    host.core().stage("shop/feat-x", None).await.unwrap();

    let committed = host
        .core()
        .commit_and_push("shop/feat-x", "add the checkout")
        .await
        .unwrap();

    assert_eq!(committed.pushed, None);
    let failure = committed.push_failure.unwrap();
    assert!(
        failure.starts_with(&format!(
            "Committed {} in shop/feat-x, but didn't push it",
            committed.commit
        )) && failure.contains("no remote"),
        "{failure}"
    );
    assert_eq!(
        git(&worktree, &["log", "-1", "--format=%s"]),
        "add the checkout\n"
    );
    host.host.shutdown().await;
}

/// The subjects of the commits cutting the session loses with its branch, and the remote
/// branches that stay.
fn branch_loss(losses: &LossesView) -> (Vec<String>, Vec<String>) {
    let branch = losses.losses.iter().find_map(|loss| match loss {
        LossView::Branch { lost, pushed, .. } => Some((lost, pushed)),
        _ => None,
    });
    let Some((ListingView::Listed { items }, pushed)) = branch else {
        panic!("no branch listed with its commits: {losses:?}");
    };
    (
        items.iter().map(|commit| commit.subject.clone()).collect(),
        pushed.clone(),
    )
}

#[tokio::test]
async fn cutting_a_session_whose_commits_were_all_pushed_loses_none_and_says_the_remote_branch_stays()
 {
    let (host, _worktree, _) = session(&["origin"]).await;
    host.core().push("shop/feat-x").await.unwrap();

    let losses = host.core().cut_losses("shop/feat-x").await.unwrap();

    assert_eq!(
        branch_loss(&losses),
        (Vec::new(), vec!["origin/feat-x".to_owned()])
    );
    host.host.shutdown().await;
}

#[tokio::test]
async fn cut_loses_only_the_commits_on_no_remote_branch() {
    let (host, worktree, _) = session(&["origin"]).await;
    host.core().push("shop/feat-x").await.unwrap();
    commit_file(&worktree, "checkout.txt", "add the checkout");

    let losses = host.core().cut_losses("shop/feat-x").await.unwrap();

    assert_eq!(
        branch_loss(&losses),
        (
            vec!["add the checkout".to_owned()],
            vec!["origin/feat-x".to_owned()]
        )
    );
    host.host.shutdown().await;
}

#[tokio::test]
async fn cut_loses_the_commits_neither_the_base_branch_nor_a_remote_has() {
    let (host, _worktree, _) = session(&[]).await;

    let losses = host.core().cut_losses("shop/feat-x").await.unwrap();

    assert_eq!(
        branch_loss(&losses),
        (vec!["add the cart".to_owned()], Vec::new())
    );
    host.host.shutdown().await;
}
