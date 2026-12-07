//! Keeping a worktree session (RV-6) through the core's API: the Keep check, merging with
//! each strategy in the main checkout or without a checkout, the refusals and conflicts
//! that change nothing, the clean-up of what the user ticked, and asking the agent to
//! rebase.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dailies_core::api::{
    BeforeDelete, ErrorKind, KeepChoices, NewAgent, ProjectChoices, SessionChoices, TerminalKind,
};
use dailies_core::view_models::{
    EventView, KeepCheckView, KeepConflictView, KeepOutcomeView, KeptView, MergePlaceView,
    PreconditionKind, PromptArgumentView, ResumeArgumentView, TerminalOutputView,
};
use support::{TestHost, git, write};

/// Gives `repo` a git identity and its own hooks folder, so the core's commits don't depend
/// on the developer's git config.
fn configure(repo: &Path) {
    git(repo, &["config", "user.name", "Dailies Tests"]);
    git(repo, &["config", "user.email", "tests@dailies.invalid"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
    let hooks = repo.join(".git/hooks").display().to_string();
    git(repo, &["config", "core.hooksPath", &hooks]);
}

/// A project `name`, added to `host`, with a session on `feat-x` whose branch has two
/// commits: `cart.txt` and `checkout.txt`. Returns the main checkout and the worktree.
async fn kept_project(host: &TestHost, name: &str) -> (PathBuf, PathBuf) {
    let repo = host.repo(name);
    configure(&repo);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let worktree = session(host, name, "feat-x").await;
    commit_file(&worktree, "cart.txt", "a cart\n", "Add the cart");
    commit_file(
        &worktree,
        "checkout.txt",
        "a checkout\n",
        "Add the checkout",
    );
    (repo, worktree)
}

/// Creates the session `<project>/<branch>` and returns its worktree.
async fn session(host: &TestHost, project: &str, branch: &str) -> PathBuf {
    host.core()
        .create_session(project, branch, &SessionChoices::default())
        .await
        .unwrap()
        .worktree
        .unwrap()
}

fn commit_file(checkout: &Path, path: &str, text: &str, message: &str) {
    write(&checkout.join(path), text);
    support::commit_all(checkout, message);
}

/// Keeps `session` with `choices`, expecting it kept.
async fn keep(host: &TestHost, session: &str, choices: &KeepChoices) -> KeptView {
    match host.core().keep_session(session, choices).await.unwrap() {
        KeepOutcomeView::Kept(kept) => kept,
        KeepOutcomeView::Conflict(conflict) => panic!("it conflicted: {conflict:?}"),
    }
}

/// Keeps `session` with `choices`, expecting a conflict.
async fn keep_conflicting(
    host: &TestHost,
    session: &str,
    choices: &KeepChoices,
) -> KeepConflictView {
    match host.core().keep_session(session, choices).await.unwrap() {
        KeepOutcomeView::Conflict(conflict) => conflict,
        KeepOutcomeView::Kept(kept) => panic!("it was kept: {kept:?}"),
    }
}

fn with_strategy(strategy: &str) -> KeepChoices {
    KeepChoices {
        strategy: Some(strategy.to_owned()),
        ..KeepChoices::default()
    }
}

/// `git log --format=<format>` of `revision`, one line per commit.
fn log(repo: &Path, format: &str, revision: &str) -> Vec<String> {
    git(
        repo,
        &["log", &format!("--format={format}"), revision, "--"],
    )
    .lines()
    .map(str::to_owned)
    .collect()
}

/// Everything about a checkout Keep must leave as it is: every file outside `.git` with its
/// bytes, `HEAD`, `git status`, the index, every branch and where it points, and whether a
/// merge or rebase is in progress.
#[derive(Debug, PartialEq, Eq)]
struct Checkout {
    files: BTreeMap<PathBuf, Vec<u8>>,
    head: String,
    status: String,
    index: String,
    branches: String,
    in_progress: Vec<&'static str>,
}

impl Checkout {
    fn of(checkout: &Path) -> Self {
        let mut files = BTreeMap::new();
        read_files(checkout, checkout, &mut files);
        let git_dir = PathBuf::from(git(checkout, &["rev-parse", "--absolute-git-dir"]).trim());
        Self {
            files,
            head: git(checkout, &["rev-parse", "HEAD"]),
            status: support::status(checkout),
            index: git(checkout, &["ls-files", "--stage"]),
            branches: git(checkout, &["for-each-ref", "refs/heads"]),
            in_progress: [
                "MERGE_HEAD",
                "CHERRY_PICK_HEAD",
                "rebase-merge",
                "rebase-apply",
            ]
            .into_iter()
            .filter(|name| git_dir.join(name).exists())
            .collect(),
        }
    }
}

fn read_files(root: &Path, folder: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().is_some_and(|name| name == ".git") {
            continue;
        }
        if path.is_dir() {
            read_files(root, &path, files);
        } else {
            let relative = path.strip_prefix(root).unwrap().to_owned();
            files.insert(relative, fs::read(&path).unwrap());
        }
    }
}

#[tokio::test]
async fn the_keep_check_of_a_clean_main_checkout_on_the_base_branch_passes_everything() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    write(&worktree.join("notes.txt"), "untracked\n");

    let check = host.core().keep_check("shop/feat-x").await.unwrap();

    assert_eq!(
        (check.branch.as_str(), check.base_branch.as_str()),
        ("feat-x", "main")
    );
    assert_eq!((check.commits, check.files, check.added), (2, 3, 3));
    assert_eq!(check.uncommitted, ["notes.txt"]);
    assert_eq!(check.main_checkout, repo);
    assert_eq!(check.place, Some(MergePlaceView::MainCheckout));
    let preconditions: Vec<(PreconditionKind, bool)> = check
        .preconditions
        .iter()
        .map(|precondition| (precondition.kind, precondition.is_passed))
        .collect();
    assert_eq!(
        preconditions,
        [
            (PreconditionKind::OnBaseBranch, true),
            (PreconditionKind::NoUncommittedChanges, true),
            (PreconditionKind::NoActiveSingleSession, true),
        ]
    );
    assert_eq!(check.blocked, None);
    assert!(check.can_keep && !check.is_merged && !check.is_nothing_to_merge);
    assert_eq!(
        check.squash_message,
        "feat-x\n\n- Add the cart\n- Add the checkout"
    );
    let cleanup: Vec<(&str, bool)> = check
        .cleanup
        .iter()
        .map(|item| (item.kind.as_str(), item.is_required))
        .collect();
    assert_eq!(
        cleanup,
        [("processes", true), ("worktree", false), ("branch", false)]
    );
    assert_eq!(check.cleanup[2].requires, ["worktree"]);
    assert_eq!(support::status(&worktree), "## feat-x\n?? notes.txt\n");
}

#[tokio::test]
async fn squash_makes_one_commit_with_the_branchs_tree_and_the_main_checkout_follows_it() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    let mut events = host.core().subscribe();
    let branch_tree = git(&worktree, &["rev-parse", "HEAD^{tree}"]);

    let kept = keep(
        &host,
        "shop/feat-x",
        &KeepChoices {
            message: Some("Add the cart and checkout".to_owned()),
            ..KeepChoices::default()
        },
    )
    .await;

    assert_eq!(kept.strategy, "squash");
    assert_eq!(
        kept.commit.as_deref(),
        Some(git(&repo, &["rev-parse", "--short", "main"]).trim())
    );
    assert_eq!(
        log(&repo, "%s", "main"),
        ["Add the cart and checkout", "initial commit"]
    );
    assert_eq!(git(&repo, &["rev-parse", "main^{tree}"]), branch_tree);
    assert_eq!(
        fs::read_to_string(repo.join("cart.txt")).unwrap(),
        "a cart\n"
    );
    assert_eq!(support::status(&repo), "## main\n");
    let removed: Vec<&str> = kept.removed.iter().map(|r| r.kind.as_str()).collect();
    assert_eq!(removed, ["worktree", "branch"]);
    assert!(kept.left_behind.is_empty() && kept.failed.is_empty());
    assert!(!worktree.exists());
    assert_eq!(support::branches(&repo), ["main"]);
    assert_eq!(host.core().sessions().await.unwrap(), []);
    let found = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(event) = events.next().await {
            if event
                == (EventView::SessionKept {
                    session: "shop/feat-x".to_owned(),
                })
            {
                return true;
            }
        }
        false
    })
    .await;
    assert!(matches!(found, Ok(true)), "no session-kept event");
}

#[tokio::test]
async fn a_merge_commit_has_the_base_then_the_branch_as_parents_and_gits_default_message() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    let base = git(&repo, &["rev-parse", "main"]);
    let tip = git(&worktree, &["rev-parse", "HEAD"]);

    keep(&host, "shop/feat-x", &with_strategy("merge")).await;

    assert_eq!(
        log(&repo, "%s", "main")[0],
        "Merge branch 'feat-x' into main"
    );
    assert_eq!(
        git(&repo, &["log", "-1", "--format=%P", "main"]).trim(),
        format!("{} {}", base.trim(), tip.trim())
    );
    assert_eq!(support::status(&repo), "## main\n");
    assert!(repo.join("checkout.txt").exists());
}

#[tokio::test]
async fn a_rebase_replays_the_commits_on_the_base_branch_with_no_merge_commit() {
    let host = TestHost::start().await;
    let (repo, _worktree) = kept_project(&host, "shop").await;
    commit_file(&repo, "CHANGELOG.md", "main moves on\n", "Main moves on");

    keep(&host, "shop/feat-x", &with_strategy("rebase")).await;

    assert_eq!(
        log(&repo, "%s", "main"),
        [
            "Add the checkout",
            "Add the cart",
            "Main moves on",
            "initial commit"
        ]
    );
    assert_eq!(log(&repo, "%H", "--merges"), [""; 0]);
    assert_eq!(support::status(&repo), "## main\n");
    assert!(repo.join("cart.txt").exists() && repo.join("CHANGELOG.md").exists());
}

/// RV-6: nothing has the base branch checked out, so Dailies merges without a checkout and
/// the main checkout, on another branch, stays exactly as it was.
#[tokio::test]
async fn without_a_checkout_each_strategy_moves_the_base_ref_and_leaves_the_main_checkout() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    configure(&repo);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let mut worktrees = Vec::new();
    for branch in ["feat-squash", "feat-merge", "feat-rebase"] {
        let worktree = session(&host, "shop", branch).await;
        commit_file(
            &worktree,
            &format!("{branch}.txt"),
            "new\n",
            &format!("Add {branch}"),
        );
        worktrees.push(worktree);
    }
    git(&repo, &["switch", "--quiet", "--create", "fix-typo"]);
    write(&repo.join("scratch.txt"), "the user's own work\n");
    write(&repo.join("README.md"), "# being edited\n");
    let before = Checkout::of(&repo);

    let check = host.core().keep_check("shop/feat-squash").await.unwrap();
    assert_eq!(check.place, Some(MergePlaceView::WithoutCheckout));
    assert!(check.preconditions.is_empty() && check.can_keep);
    for (session, strategy) in [
        ("shop/feat-squash", "squash"),
        ("shop/feat-merge", "merge"),
        ("shop/feat-rebase", "rebase"),
    ] {
        let kept = keep(&host, session, &with_strategy(strategy)).await;
        assert_eq!(
            kept.commit.as_deref(),
            Some(git(&repo, &["rev-parse", "--short", "main"]).trim()),
            "{strategy}"
        );
    }

    assert_eq!(
        log(&repo, "%s", "main"),
        [
            "Add feat-rebase",
            "Merge branch 'feat-merge' into main",
            "Add feat-squash",
            "Add feat-merge",
            "initial commit"
        ]
    );
    let after = Checkout::of(&repo);
    assert_eq!(after.files, before.files);
    assert_eq!(
        (&after.head, &after.status, &after.index),
        (&before.head, &before.status, &before.index)
    );
    assert_eq!(git(&repo, &["branch", "--show-current"]), "fix-typo\n");
}

#[tokio::test]
async fn uncommitted_session_files_are_committed_with_the_message_and_end_up_in_the_merge() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    write(&worktree.join("cart.txt"), "a bigger cart\n");
    write(&worktree.join("notes/todo.txt"), "untracked\n");

    keep(
        &host,
        "shop/feat-x",
        &KeepChoices {
            strategy: Some("merge".to_owned()),
            commit_message: Some("Wire Payment Element to checkout".to_owned()),
            ..KeepChoices::default()
        },
    )
    .await;

    // The merge's second parent, not the log's second line: commits made in the same second
    // tie on date, and `git log` may then list main's own parent first.
    assert_eq!(
        log(&repo, "%s", "main")[0],
        "Merge branch 'feat-x' into main"
    );
    assert_eq!(
        log(&repo, "%s", "main^2")[0],
        "Wire Payment Element to checkout"
    );
    assert_eq!(
        fs::read_to_string(repo.join("cart.txt")).unwrap(),
        "a bigger cart\n"
    );
    assert_eq!(
        fs::read_to_string(repo.join("notes/todo.txt")).unwrap(),
        "untracked\n"
    );
}

#[tokio::test]
async fn uncommitted_session_files_without_a_commit_message_refuse_keep_and_change_nothing() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    write(&worktree.join("notes.txt"), "untracked\n");
    let (main, session) = (Checkout::of(&repo), Checkout::of(&worktree));

    let error = host
        .core()
        .keep_session("shop/feat-x", &KeepChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid);
    assert!(error.message.contains("commit message"), "{error}");
    assert_eq!(Checkout::of(&repo), main);
    assert_eq!(Checkout::of(&worktree), session);
}

/// Keeps `shop/feat-x` expecting a refusal that leaves the main checkout and the session's
/// worktree exactly as they were; returns the refusal's message.
async fn refused(host: &TestHost, repo: &Path, worktree: &Path) -> String {
    let (main, session) = (Checkout::of(repo), Checkout::of(worktree));

    let error = host
        .core()
        .keep_session("shop/feat-x", &KeepChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Conflict, "{error}");
    assert_eq!(Checkout::of(repo), main);
    assert_eq!(Checkout::of(worktree), session);
    assert!(!host.core().session("shop/feat-x").await.unwrap().is_merged);
    error.message
}

#[tokio::test]
async fn a_main_checkout_with_an_uncommitted_file_refuses_keep() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    write(&repo.join("routes/web.php"), "<?php\n");

    let check = host.core().keep_check("shop/feat-x").await.unwrap();
    let message = refused(&host, &repo, &worktree).await;

    assert!(!check.can_keep);
    assert_eq!(check.preconditions[1].files, ["routes/web.php"]);
    assert!(message.contains("routes/web.php"), "{message}");
}

#[tokio::test]
async fn an_active_single_session_refuses_keep_and_names_it() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    add_fake_agent(&host).await;
    host.core()
        .create_single_session("shop", "fake", None, false)
        .await
        .unwrap();

    let check = host.core().keep_check("shop/feat-x").await.unwrap();
    let message = refused(&host, &repo, &worktree).await;

    let singles = &check.preconditions[2].sessions;
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].name, "Fake on main");
    assert!(message.contains("Fake on main"), "{message}");
}

#[tokio::test]
async fn the_base_branch_checked_out_in_another_worktree_blocks_keep_and_is_named() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    git(&repo, &["switch", "--quiet", "--create", "fix-typo"]);
    let other = host.dir.path().join("hotfix");
    git(
        &repo,
        &[
            "worktree",
            "add",
            "--quiet",
            other.to_str().unwrap(),
            "main",
        ],
    );

    let check = host.core().keep_check("shop/feat-x").await.unwrap();
    let message = refused(&host, &repo, &worktree).await;

    let other = other.canonicalize().unwrap().display().to_string();
    assert!(
        check.blocked.as_deref().unwrap().contains(&other),
        "{check:?}"
    );
    assert_eq!(check.place, None);
    assert!(message.contains(&other), "{message}");
}

#[tokio::test]
async fn a_deleted_base_branch_blocks_keep() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    configure(&repo);
    git(&repo, &["branch", "develop"]);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let worktree = host
        .core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices {
                base_branch: Some("develop".to_owned()),
                ..SessionChoices::default()
            },
        )
        .await
        .unwrap()
        .worktree
        .unwrap();
    commit_file(&worktree, "cart.txt", "a cart\n", "Add the cart");
    git(&repo, &["branch", "--delete", "develop"]);

    let check = host.core().keep_check("shop/feat-x").await.unwrap();
    let message = refused(&host, &repo, &worktree).await;

    assert!(check.blocked.unwrap().contains("develop no longer exists"));
    assert!(message.contains("develop no longer exists"), "{message}");
}

/// Makes `shop/feat-x` and `main` change the first line of `README.md` differently.
fn conflicting_change(repo: &Path, worktree: &Path) {
    commit_file(
        worktree,
        "README.md",
        "# the branch's\n",
        "Rename on the branch",
    );
    commit_file(repo, "README.md", "# main's\n", "Rename on main");
}

#[tokio::test]
async fn a_conflict_in_the_main_checkout_changes_nothing_and_lists_the_file() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    conflicting_change(&repo, &worktree);
    write(&worktree.join("notes.txt"), "uncommitted\n");
    let (main, session) = (Checkout::of(&repo), Checkout::of(&worktree));

    let conflict = keep_conflicting(
        &host,
        "shop/feat-x",
        &KeepChoices {
            commit_message: Some("Notes".to_owned()),
            ..KeepChoices::default()
        },
    )
    .await;

    assert_eq!(conflict.files, ["README.md"]);
    assert_eq!(
        conflict.rebase_request,
        "Rebase this branch onto `main` and resolve the conflicts in `README.md`. Commit when \
         done."
    );
    assert!(!conflict.can_ask_agent);
    assert_eq!(Checkout::of(&repo), main);
    assert_eq!(Checkout::of(&worktree), session);
    assert_eq!(main.in_progress, [""; 0]);
}

#[tokio::test]
async fn a_conflict_without_a_checkout_changes_nothing_for_any_strategy() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    conflicting_change(&repo, &worktree);
    git(&repo, &["switch", "--quiet", "--create", "fix-typo"]);
    let (main, session) = (Checkout::of(&repo), Checkout::of(&worktree));

    for strategy in ["squash", "merge", "rebase"] {
        let conflict = keep_conflicting(&host, "shop/feat-x", &with_strategy(strategy)).await;
        assert_eq!(conflict.files, ["README.md"], "{strategy}");
    }

    assert_eq!(Checkout::of(&repo), main);
    assert_eq!(Checkout::of(&worktree), session);
}

#[tokio::test]
async fn a_base_branch_that_moves_while_keeping_refuses_and_nothing_is_merged() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    git(&repo, &["switch", "--quiet", "--create", "fix-typo"]);
    let moved = git(
        &repo,
        &[
            "commit-tree",
            "main^{tree}",
            "-p",
            "main",
            "-m",
            "elsewhere",
        ],
    );
    // Someone moves main while Keep commits the session's files, after its checks.
    let hook = repo.join(".git/hooks/pre-commit");
    write(
        &hook,
        &format!(
            "#!/bin/sh\nunset GIT_INDEX_FILE GIT_DIR GIT_WORK_TREE\ngit -C '{}' branch --force main {}\n",
            repo.display(),
            moved.trim()
        ),
    );
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    write(&worktree.join("notes.txt"), "uncommitted\n");

    let error = host
        .core()
        .keep_session(
            "shop/feat-x",
            &KeepChoices {
                commit_message: Some("Notes".to_owned()),
                ..KeepChoices::default()
            },
        )
        .await
        .unwrap_err();

    assert!(error.message.contains("changed while keeping"), "{error}");
    assert!(error.message.contains("nothing was merged"), "{error}");
    assert_eq!(git(&repo, &["rev-parse", "main"]), moved);
    assert!(!host.core().session("shop/feat-x").await.unwrap().is_merged);
}

/// A SQLite project `name`: its main checkout's `database/database.sqlite`, ignored, is
/// cloned into each session's worktree.
async fn sqlite_project(host: &TestHost, name: &str, config_extra: &str) -> PathBuf {
    let repo = host.repo(name);
    configure(&repo);
    write(&repo.join(".gitignore"), ".env\n/database/*.sqlite\n");
    support::commit_config(
        &repo,
        &format!(
            "[copy]\nfiles = [\".env\"]\n\n[env.set]\nDB_DATABASE = \"{{{{database}}}}\"\n\n\
             [database]\nmode = \"clone\"\n\n[database.connection]\nkeys = \"DB_*\"\n{config_extra}"
        ),
    );
    write(&repo.join(".env"), "APP_NAME=shop\nDB_CONNECTION=sqlite\n");
    fs::create_dir_all(repo.join("database")).unwrap();
    rusqlite::Connection::open(repo.join("database/database.sqlite"))
        .unwrap()
        .execute_batch("CREATE TABLE products (id INTEGER PRIMARY KEY);")
        .unwrap();
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    repo
}

#[tokio::test]
async fn leaving_the_database_leaves_it_unowned_and_the_session_still_goes() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "shop", "").await;
    let worktree = session(&host, "shop", "feat-x").await;
    commit_file(&worktree, "cart.txt", "a cart\n", "Add the cart");
    let file = worktree.join("database/database.sqlite");

    let kept = keep(
        &host,
        "shop/feat-x",
        &KeepChoices {
            leave: vec!["database".to_owned()],
            ..KeepChoices::default()
        },
    )
    .await;

    assert!(file.exists());
    let left: Vec<&str> = kept.left_behind.iter().map(|r| r.kind.as_str()).collect();
    // The SQLite file is in the worktree, which the branch needs: all three stay.
    assert_eq!(left, ["database", "worktree", "branch"]);
    assert!(kept.failed.is_empty(), "{:?}", kept.failed);
    assert_eq!(host.core().sessions().await.unwrap(), []);
    assert_eq!(support::branches(&repo), ["feat-x", "main"]);
    assert!(repo.join("cart.txt").exists());
}

#[tokio::test]
async fn leaving_the_worktree_also_leaves_the_branch_and_refuses_leaving_the_processes() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;

    let error = host
        .core()
        .keep_session(
            "shop/feat-x",
            &KeepChoices {
                leave: vec!["processes".to_owned()],
                ..KeepChoices::default()
            },
        )
        .await
        .unwrap_err();
    let kept = keep(
        &host,
        "shop/feat-x",
        &KeepChoices {
            leave: vec!["worktree".to_owned()],
            ..KeepChoices::default()
        },
    )
    .await;

    assert_eq!(error.kind, ErrorKind::Invalid);
    let left: Vec<&str> = kept.left_behind.iter().map(|r| r.kind.as_str()).collect();
    assert_eq!(left, ["worktree", "branch"]);
    assert!(worktree.exists());
    assert_eq!(support::branches(&repo), ["feat-x", "main"]);
    assert_eq!(host.core().sessions().await.unwrap(), []);
}

#[tokio::test]
async fn a_resource_that_cannot_be_removed_leaves_the_session_merged_and_keeping_again_only_cleans_up()
 {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "shop", "").await;
    let worktree = session(&host, "shop", "feat-x").await;
    commit_file(&worktree, "cart.txt", "a cart\n", "Add the cart");
    let file = worktree.join("database/database.sqlite");
    // Something swaps the session database for a folder, which a file deletion can't
    // remove.
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();

    let kept = keep(&host, "shop/feat-x", &KeepChoices::default()).await;

    let failed: Vec<&str> = kept
        .failed
        .iter()
        .map(|f| f.resource.kind.as_str())
        .collect();
    assert_eq!(failed, ["database"]);
    let session = host.core().session("shop/feat-x").await.unwrap();
    assert!(session.is_merged);
    assert_eq!(
        session.status,
        Some(dailies_core::view_models::SessionStatus::Broken)
    );
    let offered: Vec<_> = session
        .outcomes
        .iter()
        .map(|offered| offered.outcome)
        .collect();
    assert_eq!(
        offered,
        [
            dailies_core::view_models::SessionOutcomeView::Keep,
            dailies_core::view_models::SessionOutcomeView::Cut
        ],
        "keeping it again finishes the clean-up"
    );
    let merged = log(&repo, "%s", "main");
    assert_eq!(
        merged,
        ["Add the cart", "add .dailies.toml", "initial commit"]
    );
    let check = host.core().keep_check("shop/feat-x").await.unwrap();
    assert!(check.is_merged && check.can_keep && check.place.is_none());

    let again = keep(&host, "shop/feat-x", &KeepChoices::default()).await;

    assert!(again.failed.is_empty(), "{:?}", again.failed);
    assert_eq!(log(&repo, "%s", "main"), merged);
    assert_eq!(host.core().sessions().await.unwrap(), []);
}

#[tokio::test]
async fn a_failing_before_delete_hook_removes_nothing_and_skipping_it_then_cleans_up() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "shop", "\n[hooks]\nbefore_delete = [\"exit 3\"]\n").await;
    let worktree = session(&host, "shop", "feat-x").await;
    commit_file(&worktree, "cart.txt", "a cart\n", "Add the cart");

    let error = host
        .core()
        .keep_session("shop/feat-x", &KeepChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::HookFailed, "{error}");
    assert!(error.message.contains("exit 3"), "{error}");
    assert!(worktree.exists());
    assert!(host.core().session("shop/feat-x").await.unwrap().is_merged);
    let merged = log(&repo, "%s", "main");
    assert_eq!(merged[0], "Add the cart");

    keep(
        &host,
        "shop/feat-x",
        &KeepChoices {
            before_delete: BeforeDelete::Skip,
            ..KeepChoices::default()
        },
    )
    .await;

    assert!(!worktree.exists());
    assert_eq!(log(&repo, "%s", "main"), merged);
    assert_eq!(host.core().sessions().await.unwrap(), []);
}

#[tokio::test]
async fn the_reminder_lists_composer_install_and_migrate_with_the_added_migration() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    write(&worktree.join(".dailies.toml"), "stack = \"laravel\"\n");
    write(&worktree.join("composer.lock"), "{\"packages\": []}\n");
    write(
        &worktree.join("database/migrations/2026_11_02_140211_add_payment_intent_to_orders.php"),
        "<?php\n",
    );
    support::commit_all(&worktree, "Take payments");

    let kept = keep(&host, "shop/feat-x", &KeepChoices::default()).await;

    let commands: Vec<(&str, &str)> = kept
        .reminder
        .commands
        .iter()
        .map(|command| (command.command.as_str(), command.reason.as_str()))
        .collect();
    assert_eq!(
        commands,
        [
            (
                "php artisan migrate",
                "Adds 2026_11_02_140211_add_payment_intent_to_orders"
            ),
            ("composer install", "composer.lock changed"),
        ]
    );
    assert!(
        kept.reminder
            .general
            .starts_with("Your main checkout may need a migration or an install."),
        "{}",
        kept.reminder.general
    );
    assert!(repo.join("composer.lock").exists());
}

#[tokio::test]
async fn keeping_again_after_a_failing_hook_still_reports_the_merge_and_its_reminder() {
    let host = TestHost::start().await;
    let (_repo, worktree) = kept_project(&host, "shop").await;
    write(
        &worktree.join(".dailies.toml"),
        "stack = \"laravel\"\n\n[hooks]\nbefore_delete = [\"exit 3\"]\n",
    );
    write(&worktree.join("composer.lock"), "{\"packages\": []}\n");
    support::commit_all(&worktree, "Take payments");

    let error = host
        .core()
        .keep_session("shop/feat-x", &with_strategy("merge"))
        .await
        .unwrap_err();
    let kept = keep(
        &host,
        "shop/feat-x",
        &KeepChoices {
            before_delete: BeforeDelete::Skip,
            ..KeepChoices::default()
        },
    )
    .await;

    assert_eq!(error.kind, ErrorKind::HookFailed, "{error}");
    assert_eq!(kept.strategy, "merge");
    assert!(kept.commit.is_some());
    let commands: Vec<&str> = kept
        .reminder
        .commands
        .iter()
        .map(|command| command.command.as_str())
        .collect();
    assert_eq!(commands, ["composer install"]);
}

#[tokio::test]
async fn keeping_a_running_session_stops_its_processes_and_removes_its_route() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    configure(&repo);
    support::add_php_app(&repo, "");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let web_port = session.processes[0].port;
    let worktree = session.worktree.unwrap();
    commit_file(&worktree, "cart.txt", "a cart\n", "Add the cart");

    let kept = keep(&host, "shop/feat-x", &KeepChoices::default()).await;

    let removed: Vec<&str> = kept.removed.iter().map(|r| r.kind.as_str()).collect();
    assert_eq!(removed, ["route", "worktree", "branch"]);
    assert!(
        host.try_get("feat-x.shop.localhost").await.is_err(),
        "the session URL still answers"
    );
    assert!(
        std::net::TcpStream::connect(("127.0.0.1", web_port)).is_err(),
        "web still listens"
    );
    assert_eq!(host.core().sessions().await.unwrap(), []);
}

#[tokio::test]
async fn a_branch_with_nothing_to_merge_is_only_cleaned_up() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    configure(&repo);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let worktree = session(&host, "shop", "feat-x").await;
    let before = git(&repo, &["rev-parse", "main"]);

    let check = host.core().keep_check("shop/feat-x").await.unwrap();
    let kept = keep(&host, "shop/feat-x", &KeepChoices::default()).await;

    assert!(check.is_nothing_to_merge && check.can_keep);
    assert_eq!(kept.commit, None);
    assert_eq!(git(&repo, &["rev-parse", "main"]), before);
    assert!(!worktree.exists());
}

#[tokio::test]
async fn a_single_session_is_refused_and_pointed_to_end() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    add_fake_agent(&host).await;
    let single = host
        .core()
        .create_single_session("shop", "fake", None, false)
        .await
        .unwrap();

    let error = host
        .core()
        .keep_check(&single.reference())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid);
    assert!(error.message.contains("end it instead"), "{error}");
}

/// The fake agent: prints `ready`, then echoes each line it reads.
const FAKE_AGENT: &str = "#!/bin/sh\nprintf 'ready\\n'\nwhile IFS= read -r line; do printf 'echo: %s\\n' \"$line\"; done\n";

/// Adds the fake agent as the custom agent `fake`.
async fn add_fake_agent(host: &TestHost) {
    let file = host.dir.path().join("bin/fake-agent");
    write(&file, FAKE_AGENT);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    host.core()
        .add_agent(NewAgent {
            name: "Fake".to_owned(),
            command: file.display().to_string(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::None,
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();
}

/// Reads the agent terminal of `session` until its output contains `wanted`.
async fn wait_for_output(host: &TestHost, session: &str, wanted: &str) -> String {
    let mut terminal = host
        .core()
        .attach_terminal(session, TerminalKind::Agent)
        .await
        .unwrap();
    let mut output = Vec::new();
    let found = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(chunk) = terminal.next().await {
            if let TerminalOutputView::Bytes(bytes) = chunk {
                output.extend_from_slice(&bytes);
                if String::from_utf8_lossy(&output).contains(wanted) {
                    return true;
                }
            }
        }
        false
    })
    .await;
    let output = String::from_utf8_lossy(&output).into_owned();
    assert!(
        matches!(found, Ok(true)),
        "never saw {wanted:?} in {output:?}"
    );
    output
}

#[tokio::test]
async fn asking_the_agent_to_rebase_types_the_request_into_its_terminal() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    configure(&repo);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    add_fake_agent(&host).await;
    let worktree = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::with_agent("fake", None))
        .await
        .unwrap()
        .worktree
        .unwrap();
    wait_for_output(&host, "shop/feat-x", "ready").await;
    conflicting_change(&repo, &worktree);

    let conflict = keep_conflicting(&host, "shop/feat-x", &KeepChoices::default()).await;
    let asked = host
        .core()
        .ask_agent_to_rebase("shop/feat-x")
        .await
        .unwrap();

    assert!(conflict.can_ask_agent);
    assert_eq!(asked.request, conflict.rebase_request);
    wait_for_output(
        &host,
        "shop/feat-x",
        "echo: Rebase this branch onto `main` and resolve the conflicts in `README.md`.",
    )
    .await;
}

#[tokio::test]
async fn asking_a_session_without_a_running_agent_to_rebase_is_refused() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    conflicting_change(&repo, &worktree);

    let error = host
        .core()
        .ask_agent_to_rebase("shop/feat-x")
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Conflict);
    assert!(error.message.contains("has no agent"), "{error}");
}

/// The check is read-only: reading it changes nothing anywhere.
#[tokio::test]
async fn reading_the_keep_check_changes_nothing() {
    let host = TestHost::start().await;
    let (repo, worktree) = kept_project(&host, "shop").await;
    write(&worktree.join("notes.txt"), "uncommitted\n");
    let (main, session) = (Checkout::of(&repo), Checkout::of(&worktree));

    let check: KeepCheckView = host.core().keep_check("shop/feat-x").await.unwrap();

    assert!(check.can_keep);
    assert_eq!(Checkout::of(&repo), main);
    assert_eq!(Checkout::of(&worktree), session);
}
