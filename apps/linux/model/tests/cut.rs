//! The Cut dialog against a fake core, with losses and cuts built by hand: the losses it
//! lists, what cutting sends the core, a failing hook and a partly done cut, and the
//! selection after a session is cut.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;

use dailies_core::api::{ApiError, ErrorKind};
use dailies_core::view_models::{
    CommitView, CutView, LeftView, ListingView, LossView, OwnedView, SessionStatus,
};
use dailies_linux_model::{
    CoreError, Cut, Dialog, HostModel, Selection, SessionOutcome, SidebarItem,
};
use gio::prelude::*;

use crate::fake::{FakeCore, invalid, losses_of, project, with_agent, worktree_session};

const SESSION: &str = "shop/feat-cart";

/// A model running on a core with the project `shop` and its running worktree sessions
/// `feat-cart`, whose agent Claude Code runs, and `feat-search`, with `feat-cart` selected.
/// Cutting `feat-cart` loses what [`losses_of`] lists.
async fn running() -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    core.add_session(with_agent(
        worktree_session("shop", "feat-cart", SessionStatus::Running),
        "Claude Code",
    ));
    core.add_session(worktree_session(
        "shop",
        "feat-search",
        SessionStatus::Running,
    ));
    core.set_cut_losses(losses_of(SESSION));
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session(SESSION.to_owned()));
    (core, model)
}

/// Opens Cut on the selected session, and returns it once its losses are read.
async fn open(model: &HostModel) -> Cut {
    model.open_cut().await;
    assert_eq!(model.dialog(), Dialog::Cut);
    model.cut().expect("Cut is open")
}

#[glib::async_test]
async fn cut_lists_exactly_what_cutting_loses() {
    let (_core, model) = running().await;

    let cut = open(&model).await;

    let losses = cut.losses().expect("the losses were read");
    assert_eq!(losses.title, "Cut feat-cart?");
    assert_eq!(
        losses
            .losses
            .iter()
            .map(|loss| format!("{}: {}", loss.kind, loss.headline))
            .collect::<Vec<_>>(),
        [
            "Session URL: https://feat-cart.shop.localhost:7443 stops answering",
            "Session database: MySQL database shop_feat-cart on 127.0.0.1:3306 is dropped",
            "Worktree: /home/dev/.dailies/worktrees/shop/feat-cart is removed",
            "Branch: feat-cart is deleted",
        ]
    );
    let worktree = &losses.losses[2];
    assert_eq!(
        worktree.detail.as_ref().map(|detail| detail.text.as_str()),
        Some("with uncommitted changes in:")
    );
    assert_eq!(worktree.items, ["app/Cart.php", "tests/CartTest.php"]);
    let branch = &losses.losses[3];
    assert_eq!(
        branch.detail.as_ref().map(|detail| detail.text.as_str()),
        Some("with 1 commit that neither main nor any remote branch has:")
    );
    assert_eq!(branch.items, ["c0ffee1 Add the cart"]);
    assert_eq!(
        branch.stays,
        ["origin/feat-cart stays on the remote, with its pull request if it has one."]
    );
    assert_eq!(losses.kept_branch, None);
    assert!(cut.can_cut());
}

/// The sessions the sidebar lists.
fn listed(model: &HostModel) -> Vec<String> {
    model
        .sidebar()
        .iter::<SidebarItem>()
        .map(|item| item.expect("the sidebar lists sidebar items"))
        .filter_map(|item| item.session())
        .collect()
}

/// What the fake core was asked to cut.
fn cuts(core: &FakeCore) -> Vec<String> {
    core.calls
        .borrow()
        .iter()
        .filter(|call| call.starts_with("cut "))
        .cloned()
        .collect()
}

#[glib::async_test]
async fn the_session_offers_cut_which_opens_on_its_losses() {
    let (core, model) = running().await;

    let header = model.session_header().expect("a session is selected");
    assert!(header.can_choose(SessionOutcome::Cut));
    let cut = open(&model).await;

    assert_eq!(cut.session(), SESSION);
    assert!(
        core.calls
            .borrow()
            .contains(&format!("cut-losses {SESSION}"))
    );
    assert_eq!(
        cuts(&core),
        Vec::<String>::new(),
        "opening Cut cuts nothing"
    );
}

#[glib::async_test]
async fn confirming_cuts_the_session_which_leaves_and_the_selection_goes_home() {
    let (core, model) = running().await;
    open(&model).await;

    let done = model.confirm_cut(false).await;

    assert_eq!(done.as_deref(), Some("Cut feat-cart"));
    assert_eq!(cuts(&core), [format!("cut {SESSION}")]);
    assert_eq!(listed(&model), ["shop/feat-search"]);
    assert_eq!(model.selection(), Selection::Home);
    assert_eq!(
        model.dialog(),
        Dialog::None,
        "a session cut entirely closes Cut"
    );
    assert_eq!(model.cut(), None);
}

#[glib::async_test]
async fn cancelling_cut_changes_nothing() {
    let (core, model) = running().await;
    open(&model).await;

    model.close_dialog();

    assert_eq!(model.dialog(), Dialog::None);
    assert_eq!(model.cut(), None);
    assert_eq!(cuts(&core), Vec::<String>::new());
    assert_eq!(listed(&model), [SESSION, "shop/feat-search"]);
    assert_eq!(model.selection(), Selection::Session(SESSION.to_owned()));
}

#[glib::async_test]
async fn a_failing_hook_changes_nothing_and_offers_to_cut_without_the_hooks() {
    let (core, model) = running().await;
    *core.cut_outcome.borrow_mut() = Some(Err(CoreError::Api(ApiError {
        kind: ErrorKind::HookFailed,
        message: "php artisan backup:run exited with 1".to_owned(),
    })));
    let cut = open(&model).await;

    let done = model.confirm_cut(false).await;

    assert_eq!(done, None);
    assert_eq!(
        cut.hook_failure().as_deref(),
        Some("php artisan backup:run exited with 1")
    );
    assert_eq!(cut.problem(), None);
    assert_eq!(model.dialog(), Dialog::Cut, "the dialog stays open");
    assert_eq!(model.selection(), Selection::Session(SESSION.to_owned()));
    assert!(cut.can_cut());

    *core.cut_outcome.borrow_mut() = None;
    let done = model.confirm_cut(true).await;

    assert_eq!(done.as_deref(), Some("Cut feat-cart"));
    assert_eq!(
        cuts(&core),
        [
            format!("cut {SESSION}"),
            format!("cut {SESSION} skip-hooks")
        ]
    );
    assert_eq!(model.selection(), Selection::Home);
}

#[glib::async_test]
async fn the_cores_refusal_shows_in_the_dialog() {
    let (core, model) = running().await;
    *core.cut_outcome.borrow_mut() = Some(Err(CoreError::Api(ApiError {
        kind: ErrorKind::Conflict,
        message: "shop/feat-cart is being kept".to_owned(),
    })));
    let cut = open(&model).await;

    model.confirm_cut(false).await;

    assert_eq!(
        cut.problem().as_deref(),
        Some("shop/feat-cart is being kept")
    );
    assert_eq!(cut.hook_failure(), None);
    assert_eq!(listed(&model), [SESSION, "shop/feat-search"]);
}

#[glib::async_test]
async fn a_cut_that_left_something_shows_it_and_the_session_stays_selected() {
    let (core, model) = running().await;
    let owned = |kind: &str, name: &str| OwnedView {
        kind: kind.to_owned(),
        name: name.to_owned(),
    };
    *core.cut_outcome.borrow_mut() = Some(Ok(CutView {
        session: SESSION.to_owned(),
        removed: vec![
            owned("route", "feat-cart.shop.localhost"),
            owned("branch", "feat-cart"),
        ],
        left: vec![LeftView {
            resource: owned("worktree", "/home/dev/.dailies/worktrees/shop/feat-cart"),
            problem: "it has files git doesn't track".to_owned(),
        }],
        kept_branch: None,
    }));
    let cut = open(&model).await;

    let done = model.confirm_cut(false).await;

    assert_eq!(done, None);
    let partly = cut.partly_cut().expect("the dialog shows what the cut did");
    assert_eq!(partly.title, "Partly cut feat-cart");
    assert_eq!(
        partly.removed,
        [
            "the session URL feat-cart.shop.localhost",
            "the branch feat-cart"
        ]
    );
    assert_eq!(
        partly.left,
        [
            "the worktree /home/dev/.dailies/worktrees/shop/feat-cart: it has files git doesn't \
             track"
        ]
    );
    assert_eq!(
        partly.note,
        "The session stays, broken. Cut it again to retry what is left."
    );
    assert!(
        !cut.can_cut(),
        "the summary is shown; Cut opens again to retry"
    );
    assert_eq!(model.dialog(), Dialog::Cut);
    assert_eq!(model.selection(), Selection::Session(SESSION.to_owned()));
    assert_eq!(listed(&model), [SESSION, "shop/feat-search"]);
    let header = model.session_header().expect("it stays selected");
    assert!(
        header.can_choose(SessionOutcome::Cut),
        "a broken session offers Cut again"
    );
}

#[glib::async_test]
async fn a_branch_that_existed_before_the_session_stays() {
    let (core, model) = running().await;
    let mut losses = losses_of(SESSION);
    losses.losses.pop();
    losses.kept_branch = Some("feat-cart".to_owned());
    core.set_cut_losses(losses);

    let cut = open(&model).await;

    let losses = cut.losses().expect("read");
    assert_eq!(losses.losses.len(), 3);
    assert_eq!(
        losses.kept_branch.as_deref(),
        Some("The branch feat-cart stays: Dailies didn't create it.")
    );
}

#[glib::async_test]
async fn losses_git_cant_list_are_warned_of_and_long_lists_are_capped() {
    let (core, model) = running().await;
    let mut losses = losses_of(SESSION);
    losses.losses[2] = LossView::Worktree {
        path: "/home/dev/.dailies/worktrees/shop/feat-cart".into(),
        uncommitted: ListingView::Unknown {
            problem: "the worktree's .git file is missing".to_owned(),
        },
    };
    let LossView::Branch { lost, .. } = &mut losses.losses[3] else {
        panic!("the fourth loss is the branch");
    };
    *lost = ListingView::Listed {
        items: (0..53)
            .map(|index| CommitView {
                id: format!("{index:07}"),
                subject: "Work".to_owned(),
            })
            .collect(),
    };
    core.set_cut_losses(losses);

    let cut = open(&model).await;

    let losses = cut.losses().expect("read");
    let worktree = losses.losses[2].detail.clone().expect("a detail");
    assert!(worktree.is_warning);
    assert_eq!(
        worktree.text,
        "Dailies can't list its uncommitted changes: the worktree's .git file is missing"
    );
    let branch = &losses.losses[3];
    assert_eq!(branch.items.len(), 50);
    assert_eq!(branch.more.as_deref(), Some("and 3 more"));
}

#[glib::async_test]
async fn losses_that_cant_be_read_say_why_and_cut_nothing() {
    let (core, model) = running().await;
    core.cut_losses
        .borrow_mut()
        .insert(SESSION.to_owned(), Err(invalid("the host is stopping")));

    let cut = open(&model).await;
    let done = model.confirm_cut(false).await;

    assert_eq!(cut.losses(), None);
    assert_eq!(
        cut.losses_problem().as_deref(),
        Some("the host is stopping")
    );
    assert!(!cut.can_cut());
    assert_eq!(done, None);
    assert_eq!(cuts(&core), Vec::<String>::new());
}

#[glib::async_test]
async fn cut_closes_once_its_session_is_cut_elsewhere() {
    let (core, model) = running().await;
    open(&model).await;

    // Cut from the CLI meanwhile.
    core.set_projects(vec![project("shop", "main", &[])]);
    core.add_session(worktree_session(
        "shop",
        "feat-search",
        SessionStatus::Running,
    ));
    model.refresh().await;

    assert_eq!(model.dialog(), Dialog::None);
    assert_eq!(model.cut(), None);
    assert_eq!(model.selection(), Selection::Home);
}
