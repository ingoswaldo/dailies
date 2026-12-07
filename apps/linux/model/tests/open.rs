//! Opening sessions and main checkouts in the browser, and the selected session in the
//! editor, against a fake core: what its header and the rows offer, what opening sends the
//! core, and the core's refusals.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;

use dailies_core::view_models::SessionStatus;
use dailies_linux_model::{HostModel, Selection, SidebarItem, SidebarItemKind};
use gio::prelude::*;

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

/// The model of `running`, with the project's main checkout URL `url`.
async fn with_main_checkout_url(url: &str) -> (Rc<FakeCore>, HostModel) {
    let (core, model) = running().await;
    core.overview.borrow_mut().projects[0].main_checkout.url = Some(url.to_owned());
    model.refresh().await;
    (core, model)
}

#[glib::async_test]
async fn a_session_row_opens_its_own_session_url_without_selecting_it() {
    let (core, model) = running().await;
    let mut other = worktree_session("shop", "fix-tax", SessionStatus::Running);
    other.url = Some("https://fix-tax.shop.localhost:7443".to_owned());
    core.add_session(other);
    model.refresh().await;

    let refusal = model.open_session_in_browser("shop/fix-tax").await;

    assert_eq!(refusal, None);
    assert_eq!(*core.calls.borrow(), ["open-session shop/fix-tax"]);
    assert_eq!(model.selected_session().as_deref(), Some(SESSION));
}

#[glib::async_test]
async fn session_rows_in_the_sidebar_and_on_home_offer_their_session_url() {
    let (_core, model) = running().await;

    let row = sidebar_row(&model, SESSION);
    assert_eq!(row.url().as_deref(), Some("feat-cart.shop.localhost:7443"));
    assert_eq!(
        row.open_label().as_deref(),
        Some("Open feat-cart.shop.localhost:7443 in your browser")
    );
    let single = sidebar_row(&model, "shop/claude-code-on-main");
    assert_eq!(single.url(), None);
    assert_eq!(single.open_label(), None);

    let home = model.home().expect("the core was read");
    let session = home.projects[0]
        .sessions
        .iter()
        .find(|session| session.session == SESSION)
        .expect("Home lists the session");
    assert_eq!(
        session.url.as_deref(),
        Some("feat-cart.shop.localhost:7443")
    );
    assert_eq!(
        session.open_label().as_deref(),
        Some("Open feat-cart.shop.localhost:7443 in your browser")
    );
}

#[glib::async_test]
async fn a_refused_row_open_says_why_and_shows_on_its_sessions_header() {
    let (core, model) = running().await;
    core.browser_refusal
        .replace(Some(invalid("feat-cart isn't running")));

    let refusal = model.open_session_in_browser(SESSION).await;

    assert_eq!(refusal.as_deref(), Some("feat-cart isn't running"));
    let header = model.session_header().expect("a session is selected");
    assert_eq!(
        header.open_problem.as_deref(),
        Some("feat-cart isn't running")
    );
}

#[glib::async_test]
async fn the_main_checkout_rows_offer_its_url_when_the_project_has_one() {
    let (_core, model) = running().await;
    let row = main_checkout_row(&model);
    assert_eq!(row.url(), None);
    assert_eq!(row.open_label(), None);

    let (_core, model) = with_main_checkout_url("http://shop.test").await;

    let row = main_checkout_row(&model);
    assert_eq!(row.url().as_deref(), Some("http://shop.test"));
    assert_eq!(row.project().as_deref(), Some("shop"));
    assert_eq!(
        row.open_label().as_deref(),
        Some("Open the main checkout URL http://shop.test in your browser")
    );
    let home = model.home().expect("the core was read");
    let main = &home.projects[0].main_checkout;
    assert_eq!(main.url.as_deref(), Some("http://shop.test"));
    assert_eq!(
        main.open_label().as_deref(),
        Some("Open the main checkout URL http://shop.test in your browser")
    );
}

#[glib::async_test]
async fn opening_the_main_checkout_url_goes_through_the_core() {
    let (core, model) = with_main_checkout_url("http://shop.test").await;

    let refusal = model.open_main_checkout("shop").await;

    assert_eq!(refusal, None);
    assert_eq!(*core.calls.borrow(), ["open-main-checkout shop"]);
}

#[glib::async_test]
async fn a_refused_main_checkout_open_says_why() {
    let (core, model) = with_main_checkout_url("http://shop.test").await;
    core.browser_refusal
        .replace(Some(invalid("Microsoft Edge isn't installed")));

    let refusal = model.open_main_checkout("shop").await;

    assert_eq!(refusal.as_deref(), Some("Microsoft Edge isn't installed"));
}

#[glib::async_test]
async fn a_single_sessions_header_offers_the_main_checkout_url_and_opens_it() {
    let (core, model) = with_main_checkout_url("http://shop.test").await;
    model.select(&Selection::Session("shop/claude-code-on-main".to_owned()));

    let header = model.session_header().expect("a session is selected");
    assert_eq!(header.url.as_deref(), Some("http://shop.test"));
    assert!(header.is_main_checkout_url);
    model.open_in_browser().await;

    assert_eq!(
        *core.calls.borrow(),
        ["open-session shop/claude-code-on-main"]
    );
    let header = model.session_header().expect("a session is selected");
    assert_eq!(header.open_problem, None);
}

#[glib::async_test]
async fn a_worktree_sessions_url_is_its_session_url() {
    let (_core, model) = with_main_checkout_url("http://shop.test").await;

    let header = model.session_header().expect("a session is selected");
    assert_eq!(header.url.as_deref(), Some("feat-cart.shop.localhost:7443"));
    assert!(!header.is_main_checkout_url);
}

/// The sidebar's row of the session `reference` names.
fn sidebar_row(model: &HostModel, reference: &str) -> SidebarItem {
    sidebar_items(model)
        .into_iter()
        .find(|item| item.session().as_deref() == Some(reference))
        .expect("the sidebar lists the session")
}

/// The sidebar's row of `shop`'s main checkout.
fn main_checkout_row(model: &HostModel) -> SidebarItem {
    sidebar_items(model)
        .into_iter()
        .find(|item| item.kind() == SidebarItemKind::MainCheckout)
        .expect("the sidebar lists the main checkout")
}

fn sidebar_items(model: &HostModel) -> Vec<SidebarItem> {
    model
        .sidebar()
        .iter::<SidebarItem>()
        .map(|item| item.expect("the sidebar holds sidebar items"))
        .collect()
}
