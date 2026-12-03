//! Create pull request against a fake core (RV-5): the pull request bar offers it when the
//! core proposes one; the dialog starts from the proposal, keeps what the user types, and
//! creates the pull request through the core, which pushes the branch first when it needs
//! to; a failure keeps the dialog open with why. A merge project offers nothing.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;

use dailies_core::api::NewPullRequest;
use dailies_core::view_models::{PullRequestStateView, SessionStatus};
use dailies_linux_model::{
    CreatePullRequest, Dialog, HostModel, PullRequestBar, Selection, StateColour,
};

use crate::fake::{FakeCore, project, proposing_status, pull_request_status, worktree_session};

const SESSION: &str = "shop/feat-cart";

/// A model running on a core with the project `shop` and its running worktree session
/// `feat-cart`, selected, whose pull request was read: none yet, so the core proposes one.
async fn proposing() -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    core.add_session(worktree_session(
        "shop",
        "feat-cart",
        SessionStatus::Running,
    ));
    core.set_pull_request(proposing_status(SESSION, None));
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session(SESSION.to_owned()));
    model.read_pull_request().await;
    (core, model)
}

fn bar(model: &HostModel) -> PullRequestBar {
    model
        .pull_request()
        .expect("the session shows its pull request")
}

#[glib::async_test]
async fn a_branch_without_a_pull_request_offers_to_create_one() {
    let (_core, model) = proposing().await;

    let offer = bar(&model).create_offer.expect("the core proposes one");

    assert!(offer.can_create);
    assert_eq!(
        offer.tooltip,
        "Push the branch and open a pull request against main"
    );
    assert_eq!(bar(&model).chip, None);
}

#[glib::async_test]
async fn a_refused_proposal_offers_create_disabled_and_says_why() {
    let (core, model) = proposing().await;
    core.set_pull_request(proposing_status(
        SESSION,
        Some("the remote origin has no branch main"),
    ));

    model.read_pull_request().await;

    let offer = bar(&model).create_offer.expect("the core proposes one");
    assert!(!offer.can_create);
    assert_eq!(offer.tooltip, "The remote origin has no branch main");
}

#[glib::async_test]
async fn a_branch_with_a_pull_request_offers_none() {
    let (core, model) = proposing().await;
    core.set_pull_request(pull_request_status(SESSION, PullRequestStateView::Open));

    model.read_pull_request().await;

    assert_eq!(bar(&model).create_offer, None);
}

/// The open Create pull request.
fn dialog(model: &HostModel) -> CreatePullRequest {
    model
        .create_pull_request()
        .expect("Create pull request is open")
}

#[glib::async_test]
async fn opening_starts_from_what_the_core_proposes() {
    let (_core, model) = proposing().await;

    model.open_create_pull_request();

    assert_eq!(model.dialog(), Dialog::CreatePullRequest);
    let dialog = dialog(&model);
    assert_eq!(dialog.session(), SESSION);
    assert_eq!(dialog.title(), "Add the cart");
    assert_eq!(dialog.body(), "Add the cart\nShow the total");
    assert!(!dialog.is_draft());
    assert_eq!(
        dialog.subtitle(),
        "On GitHub, into main. The branch is pushed first when it needs to be."
    );
    assert!(dialog.can_create());
}

#[glib::async_test]
async fn a_refused_proposal_opens_nothing() {
    let (core, model) = proposing().await;
    core.set_pull_request(proposing_status(
        SESSION,
        Some("the remote origin has no branch main"),
    ));
    model.read_pull_request().await;

    model.open_create_pull_request();

    assert_eq!(model.dialog(), Dialog::None);
    assert_eq!(model.create_pull_request(), None);
}

#[glib::async_test]
async fn a_merge_project_opens_nothing() {
    let (core, model) = proposing().await;
    core.pull_requests.borrow_mut().clear();
    model.read_pull_request().await;

    model.open_create_pull_request();

    assert_eq!(model.pull_request(), None);
    assert_eq!(model.dialog(), Dialog::None);
}

#[glib::async_test]
async fn what_the_user_types_stays_theirs_when_the_pull_request_is_read_again() {
    let (core, model) = proposing().await;
    model.open_create_pull_request();
    dialog(&model).set_title("Add the shopping cart");
    let mut status = proposing_status(SESSION, None);
    if let Some(proposal) = status.proposal.as_mut() {
        proposal.title = "Add the cart and its total".to_owned();
    }
    core.set_pull_request(status);

    model.read_pull_request().await;

    assert_eq!(dialog(&model).title(), "Add the shopping cart");
    assert_eq!(dialog(&model).body(), "Add the cart\nShow the total");
}

#[glib::async_test]
async fn a_blank_title_cannot_create() {
    let (core, model) = proposing().await;
    model.open_create_pull_request();

    dialog(&model).set_title("  ");

    assert!(!dialog(&model).can_create());
    assert_eq!(model.confirm_create_pull_request().await, None);
    assert!(core.created_pull_requests.borrow().is_empty());
}

#[glib::async_test]
async fn creating_sends_what_the_user_typed_and_shows_the_new_pull_requests_chip() {
    let (core, model) = proposing().await;
    model.open_create_pull_request();
    dialog(&model).set_title("Add the shopping cart");
    dialog(&model).set_body("Adds a cart");

    let done = model.confirm_create_pull_request().await;

    assert_eq!(done.as_deref(), Some("Created pull request #13"));
    assert_eq!(
        *core.created_pull_requests.borrow(),
        [NewPullRequest {
            title: Some("Add the shopping cart".to_owned()),
            body: Some("Adds a cart".to_owned()),
            draft: false,
        }]
    );
    assert_eq!(model.dialog(), Dialog::None);
    assert_eq!(model.create_pull_request(), None);
    let bar = bar(&model);
    let chip = bar.chip.expect("the code host has it now");
    assert_eq!(chip.label, "#13 \u{b7} open");
    assert_eq!(chip.url, "https://github.com/acme/shop/pull/13");
    assert_eq!(bar.create_offer, None);
}

#[glib::async_test]
async fn draft_creates_a_draft_pull_request() {
    let (core, model) = proposing().await;
    model.open_create_pull_request();

    dialog(&model).set_is_draft(true);
    model.confirm_create_pull_request().await;

    assert!(core.created_pull_requests.borrow()[0].draft);
    let chip = bar(&model).chip.expect("the code host has it now");
    assert_eq!(chip.label, "#13 \u{b7} draft");
    assert_eq!(chip.colour, StateColour::Grey);
}

#[glib::async_test]
async fn a_refusal_keeps_the_dialog_open_with_why_and_what_was_typed() {
    let (core, model) = proposing().await;
    core.create_pull_request_refusal.replace(Some(fake::invalid(
        "GitHub didn't create the pull request of shop/feat-cart:\nno commits between main \
         and feat-cart",
    )));
    model.open_create_pull_request();
    dialog(&model).set_title("Add the shopping cart");

    let done = model.confirm_create_pull_request().await;

    assert_eq!(done, None);
    assert_eq!(model.dialog(), Dialog::CreatePullRequest);
    let dialog = dialog(&model);
    assert_eq!(
        dialog.problem().as_deref(),
        Some(
            "GitHub didn't create the pull request of shop/feat-cart:\nno commits between main \
             and feat-cart"
        )
    );
    assert_eq!(dialog.title(), "Add the shopping cart");
    assert!(!dialog.is_creating());
    assert!(dialog.can_create());
    assert!(bar(&model).create_offer.is_some());
}

#[glib::async_test]
async fn creating_again_after_a_refusal_clears_why() {
    let (core, model) = proposing().await;
    core.create_pull_request_refusal
        .replace(Some(fake::invalid("gh failed")));
    model.open_create_pull_request();
    model.confirm_create_pull_request().await;
    let dialog = dialog(&model);

    core.create_pull_request_refusal.replace(None);
    let done = model.confirm_create_pull_request().await;

    assert_eq!(done.as_deref(), Some("Created pull request #13"));
    assert_eq!(dialog.problem(), None);
    assert_eq!(model.dialog(), Dialog::None);
}

#[glib::async_test]
async fn creating_reads_the_sessions_again_as_the_core_records_the_pull_request() {
    let (core, model) = proposing().await;
    model.open_create_pull_request();

    model.confirm_create_pull_request().await;

    let session = model
        .snapshot()
        .and_then(|snapshot| snapshot.session(SESSION).cloned())
        .expect("the model has the session");
    assert_eq!(
        session.pull_request.map(|pull_request| pull_request.number),
        Some(13)
    );
    assert!(
        core.calls
            .borrow()
            .contains(&format!("create pull request {SESSION}"))
    );
}
