//! What Home lists, for overviews built by hand: the sessions whose agent needs input, then
//! each project with what Dailies knows of it, its main checkout and its sessions.

#[allow(
    dead_code,
    reason = "the fake is shared with tests/host_model.rs, which uses what this file doesn't"
)]
mod fake;

use std::cell::Cell;
use std::rc::Rc;

use dailies_core::view_models::{ColourFamily, EventView};
use dailies_linux_model::{Home, HomeSession, HostModel, StateColour};

use crate::fake::{FakeCore, needing_input, project, with_row_state};

/// Home as lines: `notice`s, then each `project` with its `main` checkout and `session`s.
fn lines(home: &Home) -> Vec<String> {
    let mut lines: Vec<String> = home
        .notices
        .iter()
        .map(|notice| format!("notice {}: {}", notice.session, notice.message))
        .collect();
    for project in &home.projects {
        lines.push(format!(
            "project {} {} [{}]",
            project.name,
            project.path,
            project.chips.join(", ")
        ));
        let main = &project.main_checkout;
        lines.push(format!(
            "main {} | {} | {}",
            main.branch.as_deref().unwrap_or("-"),
            main.problem.as_deref().unwrap_or("-"),
            main.url.as_deref().unwrap_or("-"),
        ));
        for session in &project.sessions {
            let colour = match session.colour {
                StateColour::Red => "red",
                StateColour::Amber => "amber",
                StateColour::Green => "green",
                StateColour::Blue => "blue",
                StateColour::Grey => "grey",
            };
            lines.push(format!(
                "session {} {} {} | {} | {} ({colour}){}",
                session.session,
                session.name,
                session.mode,
                session.detail,
                session.state,
                if session.is_pull_request_merged {
                    ", merged"
                } else {
                    ""
                }
            ));
        }
    }
    lines
}

#[glib::async_test]
async fn home_lists_who_needs_input_then_each_project_with_its_main_checkout_and_sessions() {
    let mut shop = with_row_state(
        project("shop", "main", &["checkout", "cart"]),
        "checkout",
        "Needs input",
        ColourFamily::Amber,
    );
    shop.database = Some("MySQL on Sail".to_owned());
    shop.process_source = Some("php artisan dev".to_owned());
    shop.main_checkout.path = glib::home_dir().join("code/shop");
    shop.main_checkout.url = Some("https://shop.test".to_owned());
    shop.sessions[0].url = Some("https://checkout.shop.localhost:7443".to_owned());
    shop.sessions[1].is_pull_request_merged = true;
    let mut blog = project("blog", "develop", &[]);
    blog.preset = None;
    blog.main_checkout.path = "/srv/blog".into();
    blog.main_checkout.branch = None;
    blog.main_checkout.problem = Some("git can't read the checkout".to_owned());
    let core = FakeCore::new(vec![shop, blog]);
    core.set_needing_input(vec![needing_input("shop", "checkout", "Claude Code")]);
    let model = HostModel::new();

    model.run(Rc::clone(&core) as _).await.unwrap();

    let home = model.home().expect("Home shows once the core was read");
    assert_eq!(
        lines(&home),
        [
            "notice shop/checkout: shop / checkout \u{2014} Claude Code needs your input",
            "project shop ~/code/shop [laravel preset, MySQL on Sail, php artisan dev]",
            "main main | - | https://shop.test",
            "session shop/checkout checkout worktree | Claude Code \u{b7} \
             checkout.shop.localhost:7443 | Needs input (amber)",
            "session shop/cart cart worktree | Claude Code | Running (green), merged",
            "project blog /srv/blog []",
            "main - | git can't read the checkout | -",
        ]
    );
    assert!(!home.has_no_projects());
}

#[glib::async_test]
async fn home_is_empty_without_projects() {
    let model = HostModel::new();

    model.run(FakeCore::new(Vec::new())).await.unwrap();

    let home = model.home().unwrap();
    assert!(home.has_no_projects());
    assert_eq!(home.projects.len(), 0);
}

#[glib::async_test]
async fn home_shows_nothing_until_the_core_was_read() {
    let model = HostModel::new();

    assert_eq!(model.home(), None);
}

#[glib::async_test]
async fn home_follows_the_core_once_an_event_comes_in() {
    let core = FakeCore::new(vec![project("shop", "main", &["checkout"])]);
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();

    core.set_projects(vec![project("shop", "main", &[])]);
    core.send(EventView::SessionCut {
        session: "shop/checkout".to_owned(),
    });
    glib::timeout_future(std::time::Duration::from_millis(400)).await;

    let home = model.home().unwrap();
    assert_eq!(home.projects[0].sessions.len(), 0);
}

#[glib::async_test]
async fn a_screen_reader_reads_each_home_rows_name_state_agent_and_mode() {
    let mut shop = with_row_state(
        project("shop", "main", &["checkout", "cart"]),
        "checkout",
        "Needs input",
        ColourFamily::Amber,
    );
    shop.sessions[1].is_pull_request_merged = true;
    let model = HostModel::new();

    model.run(FakeCore::new(vec![shop])).await.unwrap();

    let labels: Vec<String> = model.home().unwrap().projects[0]
        .sessions
        .iter()
        .map(HomeSession::accessible_label)
        .collect();
    assert_eq!(
        labels,
        [
            "checkout, Needs input, Claude Code, worktree",
            "cart, Running, Claude Code, worktree, pull request merged, ready to Keep",
        ]
    );
}

#[glib::async_test]
async fn home_is_notified_only_when_what_it_lists_changes() {
    let core = FakeCore::new(vec![project("shop", "main", &["checkout"])]);
    let model = HostModel::new();
    model.run(Rc::clone(&core) as _).await.unwrap();
    let notified = Rc::new(Cell::new(0));
    let counting = Rc::clone(&notified);
    model.connect_home_notify(move |_| counting.set(counting.get() + 1));

    model.refresh().await;
    assert_eq!(notified.get(), 0);

    core.set_projects(vec![with_row_state(
        project("shop", "main", &["checkout"]),
        "checkout",
        "Working",
        ColourFamily::Blue,
    )]);
    model.refresh().await;
    assert_eq!(notified.get(), 1);
    assert_eq!(
        model.home().unwrap().projects[0].sessions[0].state,
        "Working"
    );
}
