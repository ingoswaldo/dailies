//! The Environment tab's Database card against a fake core: the session database as setup
//! recorded it, worded as the macOS app's, what becomes of the main checkout's database,
//! and Copy connection URL, which asks the core only for a database of the session's own.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;
use std::time::Duration;

use dailies_core::view_models::{
    DatabaseEngine, DatabaseModeView, DatabaseView, ProcessStateView, ProcessView, SessionStatus,
};
use dailies_linux_model::{DatabaseCard, DatabaseDetails, HostModel, Selection, StateColour};

use crate::fake::{FakeCore, invalid, mysql_database, project, worktree_session};

/// Long enough for an event to reach the model and its refresh to read the core.
const SETTLE: Duration = Duration::from_millis(400);

/// A model running on a core with the project `shop` and its running worktree session
/// `feat-cart`, whose database is `database`, and the session selected.
async fn selected(database: Option<DatabaseView>) -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let mut session = worktree_session("shop", "feat-cart", SessionStatus::Running);
    session.processes = vec![ProcessView {
        name: "web".to_owned(),
        port: 41000,
        command: Some("php artisan serve --port=41000".to_owned()),
        pid: Some(4242),
        state: ProcessStateView::Running,
    }];
    core.add_session(session);
    if let Some(database) = database {
        core.databases
            .borrow_mut()
            .insert("shop/feat-cart".to_owned(), database);
    }
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session("shop/feat-cart".to_owned()));
    glib::timeout_future(SETTLE).await;
    (core, model)
}

fn card(model: &HostModel) -> DatabaseCard {
    model
        .environment_tab()
        .expect("a worktree session is selected")
        .database
}

fn details(model: &HostModel) -> DatabaseDetails {
    card(model).details.expect("the session has a database")
}

#[glib::async_test]
async fn a_cloned_mysql_database_shows_its_name_server_and_mode() {
    let (_core, model) = selected(Some(mysql_database(
        "shop_feat_cart",
        DatabaseModeView::Clone,
    )))
    .await;

    let card = card(&model);
    assert_eq!(card.notice, None);
    let details = card.details.expect("the session has a database");
    assert_eq!(details.name, "shop_feat_cart");
    assert_eq!(details.name_tooltip, None);
    assert_eq!(details.server, "MySQL \u{b7} 127.0.0.1:3306");
    assert_eq!(
        details.mode,
        "Clone of shop, then php artisan migrate --force"
    );
    assert!(details.is_owned);
    assert!(details.can_copy_url);
}

#[glib::async_test]
async fn a_database_of_its_own_never_touches_the_main_checkouts() {
    let (_core, model) = selected(Some(mysql_database(
        "shop_feat_cart",
        DatabaseModeView::Empty,
    )))
    .await;

    let details = details(&model);
    assert_eq!(details.mode, "Empty, then php artisan migrate --force");
    let main_checkout = details.main_checkout.expect("its mode is known");
    assert_eq!(main_checkout.text, "Its database is never touched");
    assert_eq!(main_checkout.colour, StateColour::Green);
}

#[glib::async_test]
async fn a_shared_database_warns_that_migrations_change_the_main_checkouts() {
    let (_core, model) = selected(Some(mysql_database("shop", DatabaseModeView::Shared))).await;

    let details = details(&model);
    assert_eq!(details.name, "shop");
    assert_eq!(details.mode, "Shared with the main checkout");
    let main_checkout = details.main_checkout.expect("its mode is known");
    assert_eq!(
        main_checkout.text,
        "This session uses its database: migrations here change it"
    );
    assert_eq!(main_checkout.colour, StateColour::Amber);
    assert!(!details.is_owned);
    assert!(!details.can_copy_url);
}

#[glib::async_test]
async fn a_sqlite_database_shows_its_files_name_and_its_path_from_home() {
    let home = glib::home_dir();
    let file = home.join("code/shop/database/feat-cart.sqlite");
    let source = home.join("code/shop/database/database.sqlite");
    let (_core, model) = selected(Some(DatabaseView {
        engine: Some(DatabaseEngine::Sqlite),
        name: Some(file.display().to_string()),
        server: Some(file.display().to_string()),
        mode: Some(DatabaseModeView::Clone),
        source: Some(source.display().to_string()),
        after: None,
        is_owned: true,
        has_connection_url: true,
    }))
    .await;

    let details = details(&model);
    assert_eq!(details.name, "feat-cart.sqlite");
    assert_eq!(
        details.name_tooltip.as_deref(),
        Some("~/code/shop/database/feat-cart.sqlite")
    );
    assert_eq!(
        details.server,
        "SQLite \u{b7} ~/code/shop/database/feat-cart.sqlite"
    );
    assert_eq!(
        details.mode,
        "Clone of ~/code/shop/database/database.sqlite"
    );
}

#[glib::async_test]
async fn what_setup_didnt_record_shows_as_a_dash() {
    let (_core, model) = selected(Some(DatabaseView {
        engine: None,
        name: None,
        server: None,
        mode: None,
        source: None,
        after: None,
        is_owned: false,
        has_connection_url: false,
    }))
    .await;

    let details = details(&model);
    assert_eq!(details.name, "\u{2014}");
    assert_eq!(details.server, "\u{2014}");
    assert_eq!(details.mode, "\u{2014}");
    assert_eq!(details.main_checkout, None);
}

#[glib::async_test]
async fn a_session_without_a_database_says_the_config_gives_it_none() {
    let (_core, model) = selected(None).await;

    let card = card(&model);
    assert_eq!(card.details, None);
    assert_eq!(
        card.notice.as_deref(),
        Some("No database: the config gives this session none.")
    );
}

#[glib::async_test]
async fn copy_connection_url_asks_the_core_for_it() {
    let (core, model) = selected(Some(mysql_database(
        "shop_feat_cart",
        DatabaseModeView::Clone,
    )))
    .await;

    let url = model.database_url().await;

    assert_eq!(
        url.as_deref(),
        Some("mysql://shop:secret@127.0.0.1:3306/shop_feat_cart")
    );
    assert_eq!(*core.calls.borrow(), ["database-url shop/feat-cart"]);
    assert_eq!(card(&model).problem, None);
}

#[glib::async_test]
async fn a_shared_database_asks_the_core_for_no_connection_url() {
    let (core, model) = selected(Some(mysql_database("shop", DatabaseModeView::Shared))).await;

    assert_eq!(model.database_url().await, None);
    assert!(core.calls.borrow().is_empty());
}

#[glib::async_test]
async fn a_refused_connection_url_shows_why_until_it_is_asked_for_again() {
    let (core, model) = selected(Some(mysql_database(
        "shop_feat_cart",
        DatabaseModeView::Clone,
    )))
    .await;
    core.database_url_refusal
        .replace(Some(invalid("the env file has no DB_PASSWORD")));

    assert_eq!(model.database_url().await, None);
    assert_eq!(
        card(&model).problem.as_deref(),
        Some("the env file has no DB_PASSWORD")
    );

    core.database_url_refusal.replace(None);
    assert!(model.database_url().await.is_some());
    assert_eq!(card(&model).problem, None);
}
