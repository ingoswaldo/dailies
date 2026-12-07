//! Shaping a session's history from its Changes tab against a fake core, with changes built
//! by hand: which actions the tab offers for staged and unstaged files, staging and
//! discarding them, committing, and pushing the branch, and what the tab shows after each.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;
use std::time::Duration;

use dailies_core::view_models::{
    ChangedFileView, ChangesKindView, FileKindView, PushView, SessionStatus, StagingView,
};
use dailies_linux_model::{
    ChangesKind, ChangesTab, CommitBar, DiscardConfirmation, FileAction, HostModel, PushButton,
    Selection, Staging,
};

use crate::fake::{FakeCore, invalid, project, single_session, worktree_session};

/// Long enough for an event to reach the model and its read of the changes to finish.
const SETTLE: Duration = Duration::from_millis(400);

const SESSION: &str = "shop/feat-cart";

/// An uncommitted text file of `kind` at `path`, in `staging`.
fn file(path: &str, kind: FileKindView, staging: StagingView) -> ChangedFileView {
    ChangedFileView {
        path: path.to_owned(),
        old_path: None,
        kind,
        added: Some(2),
        removed: Some(1),
        binary: false,
        staging: Some(staging),
        discard: Some(format!("{path} goes back to how it was last committed")),
    }
}

/// The same file in a worktree session's branch changes, which have no staging.
fn on_branch(file: &ChangedFileView) -> ChangedFileView {
    ChangedFileView {
        staging: None,
        discard: None,
        ..file.clone()
    }
}

/// A model running on a core with the project `shop` and its running worktree session
/// `feat-cart`, whose uncommitted changes are `uncommitted` and whose branch changes are
/// the same files, with the session selected and its uncommitted changes shown.
async fn showing(uncommitted: Vec<ChangedFileView>) -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    core.add_session(worktree_session(
        "shop",
        "feat-cart",
        SessionStatus::Running,
    ));
    core.set_changes(
        SESSION,
        ChangesKindView::Branch,
        uncommitted.iter().map(on_branch).collect(),
    );
    core.set_changes(SESSION, ChangesKindView::Uncommitted, uncommitted);
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session(SESSION.to_owned()));
    glib::timeout_future(SETTLE).await;
    model.show_changes(ChangesKind::Uncommitted).await;
    (core, model)
}

/// Answers a discard confirmation it never expects to see.
async fn never_asked(confirmation: DiscardConfirmation) -> bool {
    panic!("only discarding asks first, not {confirmation:?}")
}

fn tab(model: &HostModel) -> ChangesTab {
    model
        .changes_tab()
        .expect("the session's changes were read")
}

#[glib::async_test]
async fn each_uncommitted_file_offers_staging_by_its_state_and_discarding() {
    let (_core, model) = showing(vec![
        file("app/Cart.php", FileKindView::Modified, StagingView::Staged),
        file("app/Order.php", FileKindView::Modified, StagingView::Partly),
        file(
            "routes/web.php",
            FileKindView::Untracked,
            StagingView::Unstaged,
        ),
    ])
    .await;

    let shown = tab(&model);
    let offered: Vec<(&str, Option<Staging>, Vec<FileAction>)> = shown
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.staging, file.actions()))
        .collect();
    assert_eq!(
        offered,
        [
            (
                "app/Cart.php",
                Some(Staging::Staged),
                vec![FileAction::Unstage, FileAction::Discard]
            ),
            (
                "app/Order.php",
                Some(Staging::Partly),
                vec![FileAction::Stage, FileAction::Unstage, FileAction::Discard]
            ),
            (
                "routes/web.php",
                Some(Staging::Unstaged),
                vec![FileAction::Stage, FileAction::Discard]
            ),
        ]
    );
    // Its check box stages what is left, or unstages a file staged whole.
    let toggles: Vec<(Option<FileAction>, String)> = shown
        .files
        .iter()
        .map(|file| (file.toggle(), file.toggle_label()))
        .collect();
    assert_eq!(
        toggles,
        [
            (Some(FileAction::Unstage), "Unstage app/Cart.php".to_owned()),
            (Some(FileAction::Stage), "Stage app/Order.php".to_owned()),
            (Some(FileAction::Stage), "Stage routes/web.php".to_owned()),
        ]
    );
    assert!(shown.can_stage_all());
    assert!(shown.can_unstage_all());

    model.show_changes(ChangesKind::Branch).await;
    let branch = tab(&model);
    assert!(
        branch.files.iter().all(|file| file.actions().is_empty()
            && file.toggle().is_none()
            && file.staging.is_none()),
        "branch changes can't be staged or discarded"
    );
    assert!(!branch.can_stage_all());
    assert!(!branch.can_unstage_all());
}

#[glib::async_test]
async fn stage_all_and_unstage_all_are_offered_only_when_there_is_something_to_move() {
    let (_core, model) = showing(vec![file(
        "app/Cart.php",
        FileKindView::Modified,
        StagingView::Unstaged,
    )])
    .await;
    assert!(tab(&model).can_stage_all());
    assert!(!tab(&model).can_unstage_all());

    let (_core, model) = showing(vec![file(
        "app/Cart.php",
        FileKindView::Modified,
        StagingView::Staged,
    )])
    .await;
    assert!(!tab(&model).can_stage_all());
    assert!(tab(&model).can_unstage_all());
}

fn stagings(tab: &ChangesTab) -> Vec<(&str, Option<Staging>)> {
    tab.files
        .iter()
        .map(|file| (file.path.as_str(), file.staging))
        .collect()
}

#[glib::async_test]
async fn staging_and_unstaging_a_file_updates_its_row_at_once() {
    let (core, model) = showing(vec![
        file(
            "app/Cart.php",
            FileKindView::Modified,
            StagingView::Unstaged,
        ),
        file("routes/web.php", FileKindView::Added, StagingView::Unstaged),
    ])
    .await;

    model
        .act_on_file("app/Cart.php", FileAction::Stage, never_asked)
        .await;
    let shown = tab(&model);
    assert_eq!(
        stagings(&shown),
        [
            ("app/Cart.php", Some(Staging::Staged)),
            ("routes/web.php", Some(Staging::Unstaged)),
        ]
    );
    assert_eq!(shown.staged_count, 1);

    model
        .act_on_file("app/Cart.php", FileAction::Unstage, never_asked)
        .await;
    assert_eq!(tab(&model).staged_count, 0);

    model.act_on_all(FileAction::Stage).await;
    assert_eq!(
        stagings(&tab(&model)),
        [
            ("app/Cart.php", Some(Staging::Staged)),
            ("routes/web.php", Some(Staging::Staged)),
        ]
    );
    model.act_on_all(FileAction::Unstage).await;
    assert_eq!(tab(&model).staged_count, 0);

    // What a file doesn't offer, or a file the tab doesn't list, does nothing.
    model
        .act_on_file("app/Cart.php", FileAction::Unstage, never_asked)
        .await;
    model
        .act_on_file("composer.json", FileAction::Stage, never_asked)
        .await;
    assert_eq!(
        *core.calls.borrow(),
        [
            "stage shop/feat-cart app/Cart.php",
            "unstage shop/feat-cart app/Cart.php",
            "stage shop/feat-cart all",
            "unstage shop/feat-cart all",
        ]
    );
}

#[glib::async_test]
async fn a_refused_staging_shows_on_the_tab_until_the_next_one_goes_through() {
    let (core, model) = showing(vec![file(
        "app/Cart.php",
        FileKindView::Modified,
        StagingView::Unstaged,
    )])
    .await;

    core.review_refusal
        .replace(Some(invalid("fatal: Unable to create '.git/index.lock'")));
    model
        .act_on_file("app/Cart.php", FileAction::Stage, never_asked)
        .await;
    let shown = tab(&model);
    assert_eq!(
        shown.action_problem.as_deref(),
        Some("fatal: Unable to create '.git/index.lock'")
    );
    assert_eq!(shown.files[0].staging, Some(Staging::Unstaged));

    core.review_refusal.replace(None);
    model.act_on_all(FileAction::Stage).await;
    let shown = tab(&model);
    assert_eq!(shown.action_problem, None);
    assert_eq!(shown.files[0].staging, Some(Staging::Staged));
}

#[glib::async_test]
async fn discarding_a_file_asks_first_and_does_nothing_unless_confirmed() {
    let (core, model) = showing(vec![
        file(
            "app/Cart.php",
            FileKindView::Modified,
            StagingView::Unstaged,
        ),
        file("routes/web.php", FileKindView::Added, StagingView::Unstaged),
    ])
    .await;

    let asked = Rc::new(std::cell::RefCell::new(Vec::new()));
    let answer = |confirmed: bool| {
        let asked = Rc::clone(&asked);
        move |confirmation: DiscardConfirmation| async move {
            asked.borrow_mut().push(confirmation);
            confirmed
        }
    };
    model
        .act_on_file("app/Cart.php", FileAction::Discard, answer(false))
        .await;
    assert_eq!(
        *asked.borrow(),
        [DiscardConfirmation {
            heading: "Discard the changes to Cart.php?".to_owned(),
            body: "app/Cart.php goes back to how it was last committed. This can't be undone."
                .to_owned(),
        }]
    );
    assert!(
        core.calls.borrow().is_empty(),
        "cancelling discards nothing"
    );
    assert_eq!(tab(&model).files.len(), 2);

    model
        .act_on_file("app/Cart.php", FileAction::Discard, answer(true))
        .await;
    assert_eq!(
        *core.calls.borrow(),
        ["discard shop/feat-cart app/Cart.php"]
    );
    let shown = tab(&model);
    assert_eq!(
        shown
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        ["routes/web.php"]
    );
    assert_eq!(
        shown.selected.as_deref(),
        Some("routes/web.php"),
        "the selection moves to the first file left"
    );
}

#[glib::async_test]
async fn discarding_a_single_sessions_file_says_it_is_in_the_main_checkout() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let session = single_session("shop", "claude");
    let reference = session.reference();
    core.add_session(session);
    core.set_changes(
        &reference,
        ChangesKindView::Uncommitted,
        vec![ChangedFileView {
            discard: Some("app/New.php is deleted".to_owned()),
            ..file(
                "app/New.php",
                FileKindView::Untracked,
                StagingView::Unstaged,
            )
        }],
    );
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session(reference));
    glib::timeout_future(SETTLE).await;

    let asked = Rc::new(std::cell::RefCell::new(None));
    let asking = Rc::clone(&asked);
    model
        .act_on_file(
            "app/New.php",
            FileAction::Discard,
            |confirmation| async move {
                asking.replace(Some(confirmation));
                false
            },
        )
        .await;
    assert_eq!(
        asked.borrow().as_ref().map(|asked| asked.body.as_str()),
        Some(
            "app/New.php is deleted. The file is in the main checkout, /code/shop. This can't be \
             undone."
        )
    );
}

fn bar(model: &HostModel) -> CommitBar {
    tab(model).commit_bar.expect("the tab shows its commit bar")
}

/// What pushing `feat-cart` to `origin` would send: `commits`, to its upstream or not.
fn to_push(commits: u32, has_upstream: bool) -> PushView {
    PushView {
        branch: "feat-cart".to_owned(),
        remote: Some("origin".to_owned()),
        commits,
        has_upstream,
        refused: None,
    }
}

#[glib::async_test]
async fn committing_takes_the_staged_files_once_there_is_a_message() {
    let (core, model) = showing(vec![
        file("app/Cart.php", FileKindView::Modified, StagingView::Staged),
        file("routes/web.php", FileKindView::Added, StagingView::Unstaged),
    ])
    .await;

    let before = bar(&model);
    assert_eq!(before.staged, Some(1));
    assert_eq!(before.commit_label(), "Commit 1 file");
    assert_eq!(before.commit_tooltip(), "Commit the staged files");
    assert!(!before.can_commit(""));
    assert!(!before.can_commit("  \n"));
    assert!(before.can_commit("Sum the cart"));
    assert_eq!(before.push, None, "the branch has nothing to push yet");
    assert!(
        before.can_commit_and_push("Sum the cart"),
        "the commit gives the push something to send"
    );

    let done = model.commit("Sum the cart").await;
    assert_eq!(done.as_deref(), Some("Committed c0ffee1"));
    assert_eq!(*core.calls.borrow(), ["commit shop/feat-cart Sum the cart"]);
    let shown = tab(&model);
    assert_eq!(
        shown
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        ["routes/web.php"]
    );
    let after = shown.commit_bar.expect("the tab shows its commit bar");
    assert_eq!(after.staged, Some(0));
    assert_eq!(after.commit_label(), "Commit");
    assert_eq!(after.commit_tooltip(), "Stage the files to commit first");
    assert!(!after.can_commit("Sum the cart again"));
    assert_eq!(after.failure, None);
    assert_eq!(
        after.push,
        Some(PushButton {
            label: "Push 1 commit to origin".to_owned(),
            tooltip: "Push feat-cart to its upstream".to_owned(),
            refused: None,
        })
    );

    // Nothing is staged now: Commit does nothing.
    assert_eq!(model.commit("Sum the cart again").await, None);
    assert_eq!(core.calls.borrow().len(), 1);
}

#[glib::async_test]
async fn a_refused_commit_shows_why_until_the_next_commit_goes_in() {
    let (core, model) = showing(vec![file(
        "app/Cart.php",
        FileKindView::Modified,
        StagingView::Staged,
    )])
    .await;

    core.review_refusal.replace(Some(invalid(
        "the pre-commit hook failed:\nphpstan: 3 errors",
    )));
    assert_eq!(model.commit("Sum the cart").await, None);
    let refused = bar(&model);
    assert_eq!(
        refused.failure.as_deref(),
        Some("the pre-commit hook failed:\nphpstan: 3 errors")
    );
    assert_eq!(refused.staged, Some(1), "the staged files stay");

    core.review_refusal.replace(None);
    assert!(model.commit("Sum the cart").await.is_some());
    assert_eq!(bar(&model).failure, None);
}

#[glib::async_test]
async fn the_branch_view_offers_push_alone_while_the_branch_has_commits_to_push() {
    let (core, model) = showing(Vec::new()).await;
    core.set_push(SESSION, Some(to_push(2, false)));
    model.show_changes(ChangesKind::Branch).await;

    let before = bar(&model);
    assert_eq!(before.staged, None, "the branch view has no commit form");
    assert_eq!(
        before.push,
        Some(PushButton {
            label: "Push 2 commits to origin".to_owned(),
            tooltip: "Push feat-cart and set its upstream".to_owned(),
            refused: None,
        })
    );
    assert!(before.can_push());

    let done = model.push().await;
    assert_eq!(
        done.as_deref(),
        Some("Pushed 2 commits to origin/feat-cart")
    );
    assert_eq!(*core.calls.borrow(), ["push shop/feat-cart"]);
    assert_eq!(
        tab(&model).commit_bar,
        None,
        "with nothing to push, the branch view has no bar"
    );
}

#[glib::async_test]
async fn a_failed_push_shows_gits_words_and_leaves_push_offered() {
    let (core, model) = showing(Vec::new()).await;
    core.set_push(SESSION, Some(to_push(1, true)));
    model.read_changes().await;

    core.push_refusal.replace(Some(invalid(
        "! [rejected] feat-cart -> feat-cart (fetch first)",
    )));
    assert_eq!(model.push().await, None);
    let failed = bar(&model);
    assert_eq!(
        failed.failure.as_deref(),
        Some("! [rejected] feat-cart -> feat-cart (fetch first)")
    );
    assert!(failed.can_push(), "the user can push again");

    core.push_refusal.replace(None);
    assert!(model.push().await.is_some());
    let pushed = bar(&model);
    assert_eq!(pushed.failure, None);
    assert_eq!(pushed.push, None);
}

#[glib::async_test]
async fn commit_and_push_says_the_commit_went_in_when_only_the_push_failed() {
    let (core, model) = showing(vec![
        file("app/Cart.php", FileKindView::Modified, StagingView::Staged),
        file("routes/web.php", FileKindView::Added, StagingView::Staged),
    ])
    .await;
    core.set_push(SESSION, Some(to_push(0, false)));
    model.read_changes().await;
    assert_eq!(
        bar(&model).push.map(|push| push.label).as_deref(),
        Some("Push to origin"),
        "a branch with no upstream has something to push"
    );
    assert!(bar(&model).can_commit_and_push("Sum the cart"));

    core.push_refusal.replace(Some(invalid(
        "fatal: could not read from remote repository",
    )));
    let done = model.commit_and_push("Sum the cart").await;
    assert_eq!(
        done.as_deref(),
        Some("Committed c0ffee1, but the push failed")
    );
    assert_eq!(
        *core.calls.borrow(),
        ["commit-and-push shop/feat-cart Sum the cart"]
    );
    let shown = tab(&model);
    assert!(shown.files.is_empty(), "the commit went in");
    let bar = shown.commit_bar.expect("the tab shows its commit bar");
    assert_eq!(
        bar.failure.as_deref(),
        Some("fatal: could not read from remote repository")
    );
    assert_eq!(
        bar.push.map(|push| push.label).as_deref(),
        Some("Push 1 commit to origin")
    );
}

#[glib::async_test]
async fn commit_and_push_says_where_it_pushed() {
    let (core, model) = showing(vec![file(
        "app/Cart.php",
        FileKindView::Modified,
        StagingView::Staged,
    )])
    .await;
    core.set_push(SESSION, Some(to_push(1, true)));
    model.read_changes().await;

    let done = model.commit_and_push("Sum the cart").await;
    assert_eq!(
        done.as_deref(),
        Some("Committed c0ffee1 and pushed it to origin/feat-cart")
    );
    let bar = bar(&model);
    assert_eq!(bar.push, None);
    assert_eq!(bar.failure, None);
}

#[glib::async_test]
async fn a_branch_dailies_wont_push_says_why_and_offers_no_push() {
    let (core, model) = showing(vec![file(
        "app/Cart.php",
        FileKindView::Modified,
        StagingView::Staged,
    )])
    .await;
    core.set_push(
        SESSION,
        Some(PushView {
            remote: None,
            refused: Some("the repository has no remote".to_owned()),
            ..to_push(1, false)
        }),
    );
    model.read_changes().await;

    let bar = bar(&model);
    assert_eq!(
        bar.push,
        Some(PushButton {
            label: "Push".to_owned(),
            tooltip: "the repository has no remote".to_owned(),
            refused: Some("the repository has no remote".to_owned()),
        })
    );
    assert!(!bar.can_push());
    assert!(bar.can_commit("Sum the cart"));
    assert!(!bar.can_commit_and_push("Sum the cart"));
    assert_eq!(
        bar.commit_and_push_tooltip(),
        "the repository has no remote"
    );

    assert_eq!(model.push().await, None);
    assert_eq!(model.commit_and_push("Sum the cart").await, None);
    assert!(core.calls.borrow().is_empty());
}
