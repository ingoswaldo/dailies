//! The selected session's pull request against a fake core: what its screen shows of it in
//! a `pull-request` project, and nothing in a merge project. Dailies never polls the code
//! host: it reads the pull request when the session is selected and on Refresh.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;

use dailies_core::view_models::{PullRequestStateView, PushView, SessionStatus};
use dailies_linux_model::{ChangesKind, HostModel, PullRequestBar, Selection, StateColour};

use crate::fake::{FakeCore, project, pull_request_status, worktree_session};

const SESSION: &str = "shop/feat-cart";

/// A model running on a core with the project `shop` and its running worktree session
/// `feat-cart`.
async fn running() -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    core.add_session(worktree_session(
        "shop",
        "feat-cart",
        SessionStatus::Running,
    ));
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    (core, model)
}

/// Selects the session, and waits for its pull request to be read.
async fn select(model: &HostModel) {
    model.select(&Selection::Session(SESSION.to_owned()));
    model.read_pull_request().await;
}

fn bar(model: &HostModel) -> PullRequestBar {
    model
        .pull_request()
        .expect("the session shows its pull request")
}

#[glib::async_test]
async fn a_pull_request_projects_session_shows_its_pull_request() {
    let (core, model) = running().await;
    core.set_pull_request(pull_request_status(SESSION, PullRequestStateView::Open));

    select(&model).await;

    let chip = bar(&model).chip.expect("the code host has one");
    assert_eq!(chip.label, "#12 \u{b7} open");
    assert_eq!(chip.accessible_label, "Pull request 12, open");
    assert_eq!(chip.colour, StateColour::Green);
    assert_eq!(chip.url, "https://github.com/acme/shop/pull/12");
    assert_eq!(chip.tooltip, "Open the pull request on GitHub");
    assert_eq!(bar(&model).problem, None);
}

#[glib::async_test]
async fn a_merge_projects_session_shows_no_pull_request() {
    let (_core, model) = running().await;

    select(&model).await;

    assert_eq!(model.pull_request(), None);
}

#[glib::async_test]
async fn refresh_reads_the_pull_request_again_once_it_is_merged() {
    let (core, model) = running().await;
    core.set_pull_request(pull_request_status(SESSION, PullRequestStateView::Open));
    select(&model).await;

    core.set_pull_request(pull_request_status(SESSION, PullRequestStateView::Merged));
    model.read_pull_request().await;

    let chip = bar(&model).chip.expect("the code host has one");
    assert_eq!(chip.label, "#12 \u{b7} merged");
    assert_eq!(chip.colour, StateColour::Blue);
    assert!(core.pull_request_reads() >= 2);
}

#[glib::async_test]
async fn an_unreachable_code_host_shows_why_and_the_pull_request_recorded_on_the_session() {
    let (core, model) = running().await;
    let mut session = core.session(SESSION).expect("the core has it");
    session.pull_request = Some(fake::pull_request_of(PullRequestStateView::Open));
    core.sessions.borrow_mut()[0] = session;
    let mut status = pull_request_status(SESSION, PullRequestStateView::Open);
    status.pull_request = None;
    status.problem =
        Some("github.com couldn't be reached, so Dailies shows what it said last".to_owned());
    core.set_pull_request(status);
    model.refresh().await;

    select(&model).await;

    let bar = bar(&model);
    assert_eq!(
        bar.chip.map(|chip| chip.label).as_deref(),
        Some("#12 \u{b7} open")
    );
    assert_eq!(
        bar.problem.as_deref(),
        Some("Github.com couldn't be reached, so Dailies shows what it said last")
    );
}

#[glib::async_test]
async fn a_read_the_core_refuses_shows_why() {
    let (core, model) = running().await;
    core.set_pull_request(pull_request_status(SESSION, PullRequestStateView::Open));
    select(&model).await;

    core.pull_requests
        .borrow_mut()
        .insert(SESSION.to_owned(), Err(fake::invalid("gh failed")));
    model.read_pull_request().await;

    let bar = bar(&model);
    assert_eq!(bar.problem.as_deref(), Some("gh failed"));
    assert_eq!(
        bar.chip.map(|chip| chip.label).as_deref(),
        Some("#12 \u{b7} open")
    );
    assert!(!bar.is_reading);
}

#[glib::async_test]
async fn home_shows_no_pull_request() {
    let (core, model) = running().await;
    core.set_pull_request(pull_request_status(SESSION, PullRequestStateView::Open));
    select(&model).await;

    model.select(&Selection::Home);

    assert_eq!(model.pull_request(), None);
}

/// Has the core say the session's branch has two commits to push, and reads its branch
/// changes again.
async fn with_commits_to_push(core: &FakeCore, model: &HostModel) {
    core.set_push(
        SESSION,
        Some(PushView {
            branch: "feat-cart".to_owned(),
            remote: Some("origin".to_owned()),
            commits: 2,
            has_upstream: true,
            refused: None,
        }),
    );
    model.show_changes(ChangesKind::Branch).await;
    model.read_changes().await;
}

#[glib::async_test]
async fn pushing_reads_the_pull_request_again_in_a_pull_request_project() {
    let (core, model) = running().await;
    core.set_pull_request(pull_request_status(SESSION, PullRequestStateView::Open));
    select(&model).await;
    with_commits_to_push(&core, &model).await;
    core.set_pull_request(pull_request_status(SESSION, PullRequestStateView::Merged));

    model.push().await.expect("the branch is pushed");

    let chip = bar(&model).chip.expect("the code host has one");
    assert_eq!(chip.label, "#12 \u{b7} merged");
}

#[glib::async_test]
async fn pushing_asks_no_code_host_in_a_merge_project() {
    let (core, model) = running().await;
    select(&model).await;
    with_commits_to_push(&core, &model).await;
    let reads = core.pull_request_reads();

    model.push().await.expect("the branch is pushed");

    assert_eq!(core.pull_request_reads(), reads);
}
