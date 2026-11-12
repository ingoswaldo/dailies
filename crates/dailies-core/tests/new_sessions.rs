//! Choosing a new worktree session's branch and base branch (SE-11, SE-12), and creating
//! one without waiting for its setup.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::path::{Path, PathBuf};
use std::time::Duration;

use dailies_core::api::{BeforeDelete, ErrorKind, ProjectChoices, SessionChoices};
use dailies_core::view_models::{SessionStatus, SessionView};
use support::{TestHost, branch_with_commit, branches, git, owned, remote_with, worktrees};

/// A repository `name` on `main` with one commit, added as a project.
async fn host_with(name: &str) -> (TestHost, PathBuf) {
    let host = TestHost::start().await;
    let repo = host.repo(name);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    (host, repo)
}

/// Choices with only the base branch `base`.
fn from_base(base: &str) -> SessionChoices {
    SessionChoices {
        base_branch: Some(base.to_owned()),
        ..SessionChoices::default()
    }
}

/// Asserts that a refused create left `repo` with only `branches` and its main checkout,
/// and Dailies with no session and no worktree folder.
async fn assert_nothing_created(host: &TestHost, repo: &Path, expected_branches: &[&str]) {
    assert_eq!(host.core().sessions().await.unwrap(), Vec::new());
    assert_eq!(branches(repo), expected_branches);
    assert_eq!(worktrees(repo)[0], repo);
    assert!(
        !host.home().join("worktrees").exists() || {
            std::fs::read_dir(host.home().join("worktrees"))
                .unwrap()
                .flat_map(|project| std::fs::read_dir(project.unwrap().path()).unwrap())
                .next()
                .is_none()
        }
    );
}

/// The session `reference` once its setup has ended, waiting up to ten seconds.
async fn once_set_up(host: &TestHost, reference: &str) -> SessionView {
    for _ in 0..200 {
        let session = host.core().session(reference).await.unwrap();
        if session.status != Some(SessionStatus::Creating) {
            return session;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{reference} was still being set up after ten seconds");
}

#[tokio::test]
async fn a_local_branch_is_checked_out_as_it_is_and_is_not_owned() {
    let (host, repo) = host_with("local").await;
    branch_with_commit(&repo, "teammate");
    let tip = git(&repo, &["rev-parse", "teammate"]);

    let session = host
        .core()
        .create_session("local", "teammate", &SessionChoices::default())
        .await
        .unwrap();

    let worktree = session.worktree.clone().unwrap();
    assert_eq!(session.branch, "teammate");
    assert_eq!(session.base_branch.as_deref(), Some("main"));
    assert_eq!(git(&worktree, &["rev-parse", "HEAD"]), tip);
    let kinds: Vec<String> = owned(&session).into_iter().map(|(kind, _)| kind).collect();
    assert_eq!(kinds, ["worktree"]);
}

#[tokio::test]
async fn cutting_a_session_on_a_local_branch_keeps_the_branch_and_says_so() {
    let (host, repo) = host_with("keep").await;
    branch_with_commit(&repo, "teammate");
    let tip = git(&repo, &["rev-parse", "teammate"]);
    host.core()
        .create_session("keep", "teammate", &SessionChoices::default())
        .await
        .unwrap();

    let losses = host.core().cut_losses("keep/teammate").await.unwrap();
    let cut = host
        .core()
        .cut_session("keep/teammate", BeforeDelete::Run)
        .await
        .unwrap();

    let kinds: Vec<String> = losses
        .losses
        .iter()
        .map(|loss| format!("{loss:?}"))
        .filter(|loss| loss.starts_with("Branch"))
        .collect();
    assert_eq!(kinds, Vec::<String>::new());
    assert_eq!(losses.kept_branch.as_deref(), Some("teammate"));
    assert_eq!(cut.kept_branch.as_deref(), Some("teammate"));
    assert_eq!(branches(&repo), ["main", "teammate"]);
    assert_eq!(git(&repo, &["rev-parse", "teammate"]), tip);
    assert_eq!(worktrees(&repo), std::slice::from_ref(&repo));
}

#[tokio::test]
async fn a_new_branch_is_owned_so_its_cut_keeps_nothing() {
    let (host, _repo) = host_with("owned-new").await;
    host.core()
        .create_session("owned-new", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let losses = host.core().cut_losses("owned-new/feat-x").await.unwrap();

    assert_eq!(losses.kept_branch, None);
}

#[tokio::test]
async fn a_branch_only_one_remote_has_becomes_an_owned_local_branch_tracking_it() {
    let (host, repo) = host_with("remote").await;
    let bare = remote_with(&host, &repo, "origin", &["teammate"]);
    let remote_tip = git(&repo, &["rev-parse", "origin/teammate"]);

    let session = host
        .core()
        .create_session("remote", "teammate", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(git(&repo, &["rev-parse", "teammate"]), remote_tip);
    assert_eq!(
        git(&repo, &["rev-parse", "--abbrev-ref", "teammate@{upstream}"]).trim(),
        "origin/teammate"
    );
    let kinds: Vec<String> = owned(&session).into_iter().map(|(kind, _)| kind).collect();
    assert_eq!(kinds, ["branch", "worktree"]);

    let cut = host
        .core()
        .cut_session("remote/teammate", BeforeDelete::Run)
        .await
        .unwrap();

    assert_eq!(cut.kept_branch, None);
    assert_eq!(branches(&repo), ["main"]);
    assert_eq!(git(&repo, &["rev-parse", "origin/teammate"]), remote_tip);
    assert_eq!(git(&bare, &["rev-parse", "teammate"]), remote_tip);
}

#[tokio::test]
async fn a_branch_two_remotes_have_is_refused_naming_them() {
    let (host, repo) = host_with("two-remotes").await;
    remote_with(&host, &repo, "origin", &["teammate"]);
    git(&repo, &["branch", "--quiet", "teammate", "origin/teammate"]);
    remote_with(&host, &repo, "upstream", &["teammate"]);

    let error = host
        .core()
        .create_session("two-remotes", "teammate", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Conflict);
    assert!(error.message.contains("origin, upstream"), "{error}");
    assert_nothing_created(&host, &repo, &["main"]).await;
}

#[tokio::test]
async fn a_branch_checked_out_in_the_main_checkout_or_another_worktree_is_refused() {
    let (host, repo) = host_with("checked-out").await;
    git(&repo, &["switch", "--quiet", "--create", "develop"]);
    git(&repo, &["branch", "--quiet", "elsewhere"]);
    let other = host.dir.path().join("other-worktree");
    git(
        &repo,
        &[
            "worktree",
            "add",
            "--quiet",
            other.to_str().unwrap(),
            "elsewhere",
        ],
    );
    let other = other.canonicalize().unwrap();

    let in_main = host
        .core()
        .create_session("checked-out", "develop", &from_base("main"))
        .await
        .unwrap_err();
    let in_worktree = host
        .core()
        .create_session("checked-out", "elsewhere", &from_base("main"))
        .await
        .unwrap_err();

    assert_eq!(in_main.kind, ErrorKind::Conflict);
    assert!(in_main.message.contains("the main checkout"), "{in_main}");
    assert_eq!(in_worktree.kind, ErrorKind::Conflict);
    assert!(
        in_worktree.message.contains(&other.display().to_string()),
        "{in_worktree}"
    );
    assert_eq!(host.core().sessions().await.unwrap(), Vec::new());
    assert_eq!(worktrees(&repo), [repo.clone(), other]);
}

#[tokio::test]
async fn a_branch_that_is_its_own_base_branch_is_refused() {
    let (host, repo) = host_with("own-base").await;
    git(&repo, &["switch", "--quiet", "--create", "develop"]);
    git(&repo, &["branch", "--quiet", "release"]);

    let error = host
        .core()
        .create_session("own-base", "release", &from_base("release"))
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid);
    assert!(error.message.contains("base branch"), "{error}");
    assert_nothing_created(&host, &repo, &["develop", "main", "release"]).await;
}

#[tokio::test]
async fn a_given_base_branch_is_where_a_new_branch_starts() {
    let (host, repo) = host_with("given-base").await;
    branch_with_commit(&repo, "develop");

    let session = host
        .core()
        .create_session("given-base", "feat-x", &from_base("develop"))
        .await
        .unwrap();

    assert_eq!(session.base_branch.as_deref(), Some("develop"));
    assert_eq!(
        git(&repo, &["rev-parse", "feat-x"]),
        git(&repo, &["rev-parse", "develop"])
    );
}

#[tokio::test]
async fn a_base_branch_named_in_the_config_is_used_when_none_is_given() {
    let (host, repo) = host_with("configured-base").await;
    branch_with_commit(&repo, "develop");
    support::commit_config(&repo, "base_branch = \"develop\"\n");

    let session = host
        .core()
        .create_session("configured-base", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    // develop lacks the .dailies.toml main has, so setup fails, after recording the base.
    assert_eq!(session.kind, ErrorKind::Failed);
    let session = host.core().session("configured-base/feat-x").await.unwrap();
    assert_eq!(session.base_branch.as_deref(), Some("develop"));
    assert_eq!(
        git(&repo, &["rev-parse", "feat-x"]),
        git(&repo, &["rev-parse", "develop"])
    );
}

#[tokio::test]
async fn a_base_branch_that_does_not_exist_is_refused() {
    let (host, repo) = host_with("missing-base").await;

    let given = host
        .core()
        .create_session("missing-base", "feat-x", &from_base("nope"))
        .await
        .unwrap_err();
    support::commit_config(&repo, "base_branch = \"gone\"\n");
    let configured = host
        .core()
        .create_session("missing-base", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(given.kind, ErrorKind::Invalid);
    assert!(given.message.contains("nope"), "{given}");
    assert_eq!(configured.kind, ErrorKind::Invalid);
    assert!(configured.message.contains("gone"), "{configured}");
    assert!(configured.message.contains(".dailies.toml"), "{configured}");
    assert_nothing_created(&host, &repo, &["main"]).await;
}

#[tokio::test]
async fn creating_without_waiting_returns_the_session_creating_and_setup_finishes_on_its_own() {
    let (host, repo) = host_with("unwaited").await;
    support::commit_config(&repo, "[processes]\nworker = \"exec sleep 60\"\n");

    let session = host
        .core()
        .create_session_without_waiting("unwaited", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(session.status, Some(SessionStatus::Creating));
    let session = once_set_up(&host, "unwaited/feat-x").await;
    assert_eq!(session.status, Some(SessionStatus::Running));
}

#[tokio::test]
async fn a_setup_that_fails_after_creating_without_waiting_shows_on_the_session() {
    let (host, repo) = host_with("unwaited-fails").await;
    std::fs::write(repo.join(".dailies.toml"), "stack = \"laravel\"\n").unwrap();

    let session = host
        .core()
        .create_session_without_waiting("unwaited-fails", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(session.status, Some(SessionStatus::Creating));
    let session = once_set_up(&host, "unwaited-fails/feat-x").await;
    assert_eq!(session.status, Some(SessionStatus::Failed));
    let problem = session.problem.unwrap_or_default();
    assert!(problem.contains("commit it to main"), "{problem}");
}

#[tokio::test]
async fn creating_without_waiting_returns_a_refusal_and_creates_nothing() {
    let (host, repo) = host_with("unwaited-refused").await;

    let error = host
        .core()
        .create_session_without_waiting("unwaited-refused", "feat..x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid);
    assert_nothing_created(&host, &repo, &["main"]).await;
}
