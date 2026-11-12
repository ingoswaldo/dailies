//! Cutting a worktree session (SE-8, NF-6) through the core's API: the exact list of what
//! it loses, and a cut that removes only owned resources, step by step.

mod support;

use std::fs;

use dailies_core::api::{BeforeDelete, ErrorKind, ProjectChoices, SessionChoices};
use dailies_core::view_models::{ListingView, LossView, LossesView};
use support::{TestHost, git};

/// The items of `listing`, which git could read.
fn listed<T>(listing: &ListingView<T>) -> &[T] {
    match listing {
        ListingView::Listed { items } => items,
        ListingView::Unknown { problem } => panic!("git couldn't list it: {problem}"),
    }
}

/// The subjects of the unmerged commits and the uncommitted files `losses` lists.
fn work(losses: &LossesView) -> (Vec<String>, Vec<String>) {
    let mut subjects = Vec::new();
    let mut files = Vec::new();
    for loss in &losses.losses {
        match loss {
            LossView::Branch { unmerged, .. } => {
                subjects.extend(listed(unmerged).iter().map(|commit| commit.subject.clone()));
            }
            LossView::Worktree { uncommitted, .. } => {
                files.extend(listed(uncommitted).iter().cloned());
            }
            LossView::SessionUrl { .. }
            | LossView::Database { .. }
            | LossView::Unreadable { .. } => {}
        }
    }
    (subjects, files)
}

#[tokio::test]
async fn the_loss_list_names_the_unmerged_commits_and_the_uncommitted_files() {
    let host = TestHost::start().await;
    let repo = host.repo("losses");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("losses", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let worktree = session.worktree.as_deref().unwrap();
    fs::write(worktree.join("cart.txt"), "a cart\n").unwrap();
    support::commit_all(worktree, "add the cart");
    fs::write(worktree.join("checkout.txt"), "a checkout\n").unwrap();
    support::commit_all(worktree, "add the checkout");
    fs::write(repo.join("CHANGELOG.md"), "main moves on\n").unwrap();
    support::commit_all(&repo, "a commit only main has");
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    support::write(&worktree.join("notes/todo.txt"), "untracked\n");

    let losses = host.core().cut_losses("losses/feat-x").await.unwrap();

    assert_eq!(losses.session, "losses/feat-x");
    assert_eq!(
        work(&losses),
        (
            vec!["add the checkout".to_owned(), "add the cart".to_owned()],
            vec!["README.md".to_owned(), "notes/todo.txt".to_owned()],
        )
    );
    let LossView::Branch {
        name, base_branch, ..
    } = &losses.losses[1]
    else {
        panic!("the branch isn't listed last: {:?}", losses.losses);
    };
    assert_eq!((name.as_str(), base_branch.as_str()), ("feat-x", "main"));
    assert!(
        matches!(&losses.losses[0], LossView::Worktree { path, .. } if path == worktree),
        "{:?}",
        losses.losses
    );
    assert_eq!(
        git(worktree, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "feat-x\n"
    );
}

/// The kinds of what `losses` lists, in its order.
fn kinds(losses: &LossesView) -> Vec<&'static str> {
    losses
        .losses
        .iter()
        .map(|loss| match loss {
            LossView::SessionUrl { .. } => "session url",
            LossView::Database { .. } => "database",
            LossView::Worktree { .. } => "worktree",
            LossView::Branch { .. } => "branch",
            LossView::Unreadable { .. } => "unreadable",
        })
        .collect()
}

#[tokio::test]
async fn a_branch_without_an_ownership_record_is_neither_listed_nor_removed() {
    let host = TestHost::start().await;
    let repo = host.repo("unrecorded");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("unrecorded", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    fs::write(
        session.worktree.as_deref().unwrap().join("cart.txt"),
        "a cart\n",
    )
    .unwrap();
    support::commit_all(session.worktree.as_deref().unwrap(), "add the cart");
    // As if the host had stopped between creating the branch and recording it.
    rusqlite::Connection::open(host.home().join("dailies.db"))
        .unwrap()
        .execute("DELETE FROM owned_resources WHERE kind = 'branch'", [])
        .unwrap();

    let losses = host.core().cut_losses("unrecorded/feat-x").await.unwrap();
    let cut = host
        .core()
        .cut_session("unrecorded/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert_eq!(kinds(&losses), ["worktree"]);
    let removed: Vec<&str> = cut.removed.iter().map(|r| r.kind.as_str()).collect();
    assert_eq!(removed, ["worktree"]);
    assert!(cut.left.is_empty(), "{:?}", cut.left);
    assert_eq!(support::branches(&repo), ["feat-x", "main"]);
    assert_eq!(
        git(&repo, &["log", "--format=%s", "-1", "feat-x"]),
        "add the cart\n"
    );
}

#[tokio::test]
async fn a_half_created_session_lists_and_cuts_only_what_its_setup_made() {
    let host = TestHost::start().await;
    let repo = host.repo("half");
    support::commit_config(&repo, "[processes]\nweb = \"exit 3\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .create_session("half", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    let losses = host.core().cut_losses("half/feat-x").await.unwrap();
    let cut = host
        .core()
        .cut_session("half/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert_eq!(kinds(&losses), ["session url", "worktree", "branch"]);
    assert_eq!(work(&losses), (Vec::new(), Vec::new()));
    assert!(cut.left.is_empty(), "{:?}", cut.left);
    assert_eq!(support::branches(&repo), ["main"]);
    assert_eq!(host.core().sessions().await.unwrap(), Vec::new());
}

#[tokio::test]
async fn the_loss_list_of_a_session_that_does_not_exist_is_refused() {
    let host = TestHost::start().await;

    let error = host.core().cut_losses("nope/feat-x").await.unwrap_err();

    assert_eq!(error.kind, ErrorKind::NotFound);
}

#[tokio::test]
async fn a_worktree_git_cannot_read_is_listed_as_unknown_and_the_session_can_still_be_cut() {
    let host = TestHost::start().await;
    let repo = host.repo("unreadable");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("unreadable", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    fs::remove_file(session.worktree.as_deref().unwrap().join(".git")).unwrap();

    let losses = host.core().cut_losses("unreadable/feat-x").await.unwrap();

    let LossView::Worktree { uncommitted, .. } = &losses.losses[0] else {
        panic!("the worktree isn't listed first: {:?}", losses.losses);
    };
    assert!(
        matches!(uncommitted, ListingView::Unknown { problem } if problem.contains(".git")),
        "{uncommitted:?}"
    );
    assert_eq!(kinds(&losses), ["worktree", "branch"]);
    host.core()
        .cut_session("unreadable/feat-x", BeforeDelete::Run)
        .await
        .unwrap();
}
