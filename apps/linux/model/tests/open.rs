//! Opening the selected session in the browser and the editor against a fake core: what its
//! header offers, what opening sends the core, and the core's refusals.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;

use dailies_core::view_models::SessionStatus;
use dailies_linux_model::{HostModel, Selection};

use crate::fake::{FakeCore, invalid, project, single_session, worktree_session};

const SESSION: &str = "shop/feat-cart";

/// A model running on a core with the project `shop`, its running worktree session
/// `feat-cart` at its session URL, and the single session `Claude Code on main`, with
/// `feat-cart` selected.
async fn running() -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let mut session = worktree_session("shop", "feat-cart", SessionStatus::Running);
    session.url = Some("https://feat-cart.shop.localhost:7443".to_owned());
    core.add_session(session);
    core.add_session(single_session("shop", "Claude Code"));
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session(SESSION.to_owned()));
    (core, model)
}

#[glib::async_test]
async fn a_worktree_sessions_header_shows_its_session_url_and_opens_it_in_the_browser() {
    let (core, model) = running().await;

    let header = model.session_header().expect("a session is selected");
    assert_eq!(header.url.as_deref(), Some("feat-cart.shop.localhost:7443"));

    model.open_in_browser().await;

    assert_eq!(*core.calls.borrow(), ["open-session shop/feat-cart"]);
    let header = model.session_header().expect("a session is selected");
    assert_eq!(header.open_problem, None);
}

#[glib::async_test]
async fn a_session_without_a_session_url_has_nothing_to_open_in_the_browser() {
    let (core, model) = running().await;
    model.select(&Selection::Session("shop/claude-code-on-main".to_owned()));

    let header = model.session_header().expect("a session is selected");
    assert_eq!(header.url, None);
    model.open_in_browser().await;

    assert!(core.calls.borrow().is_empty());
}

#[glib::async_test]
async fn open_in_editor_opens_the_sessions_checkout() {
    let (core, model) = running().await;

    let header = model.session_header().expect("a session is selected");
    assert_eq!(header.editor_tooltip, "Open the worktree in your editor");
    model.open_checkout_in_editor().await;

    assert_eq!(*core.calls.borrow(), ["open-in-editor shop/feat-cart"]);
}

#[glib::async_test]
async fn a_single_session_opens_its_main_checkout_in_the_editor() {
    let (core, model) = running().await;
    model.select(&Selection::Session("shop/claude-code-on-main".to_owned()));

    let header = model.session_header().expect("a session is selected");
    assert_eq!(
        header.editor_tooltip,
        "Open the main checkout in your editor"
    );
    model.open_checkout_in_editor().await;

    assert_eq!(
        *core.calls.borrow(),
        ["open-in-editor shop/claude-code-on-main"]
    );
}

#[glib::async_test]
async fn a_refused_open_shows_why_on_the_header_until_an_open_goes_through() {
    let (core, model) = running().await;
    core.browser_refusal
        .replace(Some(invalid("Microsoft Edge isn't installed")));

    model.open_in_browser().await;

    let header = model.session_header().expect("a session is selected");
    assert_eq!(
        header.open_problem.as_deref(),
        Some("Microsoft Edge isn't installed")
    );

    model.open_checkout_in_editor().await;

    let header = model.session_header().expect("a session is selected");
    assert_eq!(header.open_problem, None);
}

#[glib::async_test]
async fn a_refusal_stays_with_its_session() {
    let (core, model) = running().await;
    core.editor_refusal
        .replace(Some(invalid("no editor is detected")));
    model.open_checkout_in_editor().await;

    model.select(&Selection::Session("shop/claude-code-on-main".to_owned()));
    let header = model.session_header().expect("a session is selected");
    assert_eq!(header.open_problem, None);

    model.select(&Selection::Session(SESSION.to_owned()));
    let header = model.session_header().expect("a session is selected");
    assert_eq!(
        header.open_problem.as_deref(),
        Some("no editor is detected")
    );
}
