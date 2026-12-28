//! New session against a fake core, with session previews built by hand: which dialog is
//! open, what it shows of the core's session preview for a worktree session and a single
//! session, what creating sends the core, and where the selection goes once it has.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;
use std::time::Duration;

use dailies_linux_model::{Dialog, HostModel, NewSession, Selection, SidebarItem};
use gio::prelude::*;

use crate::fake::{FakeCore, invalid, project, with_active_single_session};

/// Long enough for the dialog to preview again once typing pauses.
const PAUSE: Duration = Duration::from_millis(400);

/// A model running on `core`.
async fn running(core: &Rc<FakeCore>) -> HostModel {
    let model = HostModel::new();
    model
        .run(Rc::clone(core) as _)
        .await
        .expect("the model reads the fake core");
    model
}

/// The open New session dialog.
fn dialog(model: &HostModel) -> NewSession {
    assert_eq!(model.dialog(), Dialog::NewSession);
    model.new_session().expect("New session is open")
}

#[glib::async_test]
async fn new_session_opens_on_the_first_project_with_a_worktree_sessions_preview() {
    let core = FakeCore::new(vec![
        project("shop", "main", &[]),
        project("blog", "main", &[]),
    ]);
    let model = running(&core).await;
    assert_eq!(model.dialog(), Dialog::None);

    model.open_new_session(None).await;

    let dialog = dialog(&model);
    assert_eq!(dialog.project(), "shop");
    assert_eq!(dialog.mode(), "worktree");
    assert_eq!(dialog.base_branch().as_deref(), Some("main"));
    assert_eq!(dialog.database().as_deref(), Some("clone"));
    // The first agent detected, until the user picks another or none.
    assert_eq!(dialog.agent().as_deref(), Some("claude"));
    let preview = dialog.preview().expect("the dialog shows a preview");
    assert!(preview.is_worktree);
    assert_eq!(
        preview
            .base_branches
            .iter()
            .map(|base| base.label.as_str())
            .collect::<Vec<_>>(),
        ["develop", "main (default)"]
    );
    assert_eq!(
        preview
            .agents
            .iter()
            .map(|agent| agent.name.as_str())
            .collect::<Vec<_>>(),
        ["Claude Code", "Gemini CLI"]
    );
    assert!(preview.allows_no_agent);
    assert_eq!(preview.branch_check, None);
    // No branch yet, so nothing can be created.
    assert!(!dialog.can_create());
}

/// The sidebar's session rows, as `<name>: <state>`.
fn sessions(model: &HostModel) -> Vec<String> {
    model
        .sidebar()
        .iter::<SidebarItem>()
        .map(|item| item.expect("the sidebar lists sidebar items"))
        .filter_map(|item| Some(format!("{}: {}", item.session()?, item.state()?)))
        .collect()
}

/// The calls the model made of `kind`, such as `create`.
fn calls(core: &FakeCore, kind: &str) -> Vec<String> {
    core.calls
        .borrow()
        .iter()
        .filter(|call| call.split(' ').next() == Some(kind))
        .cloned()
        .collect()
}

#[glib::async_test]
async fn a_typed_branch_is_previewed_once_typing_pauses_with_its_session_url() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let model = running(&core).await;
    model.open_new_session(None).await;
    let dialog = dialog(&model);

    dialog.set_branch("feat-car");
    dialog.set_branch("feat-cart");
    // The preview is of the old branch until the core previews the new one.
    assert!(!dialog.can_create());
    glib::timeout_future(PAUSE).await;

    let preview = dialog.preview().unwrap();
    let check = preview.branch_check.expect("the core checked the branch");
    assert_eq!(check.message, "A new branch feat-cart from main");
    assert!(!check.is_problem);
    assert_eq!(
        preview.flow,
        "Worktree and branch \u{2192} Environment: files, dependencies, database, processes \
         \u{2192} Claude Code starts once it's ready"
    );
    assert_eq!(
        preview.session_url.as_deref(),
        Some(
            "Live at https://feat-cart.shop.localhost:7443 \u{b7} the agent never races \
             dependency installs or the database clone"
        )
    );
    assert!(dialog.can_create());
    assert_eq!(
        calls(&core, "preview-session"),
        [
            "preview-session shop default ",
            "preview-session shop default  agent=claude",
            "preview-session shop default feat-cart agent=claude",
        ]
    );
}

#[glib::async_test]
async fn creating_a_worktree_session_selects_it_and_the_sidebar_shows_it_setting_up() {
    let core = FakeCore::new(vec![project("shop", "main", &["checkout"])]);
    let model = running(&core).await;
    model.open_new_session(Some("shop")).await;
    let dialog = dialog(&model);
    dialog.set_branch("feat-cart");
    dialog.set_base_branch(Some("develop"));
    dialog.set_database(Some("empty"));
    dialog.set_prompt("Add a cart page");
    dialog.refresh_preview().await;

    let created = model
        .confirm_new_session()
        .await
        .expect("the core creates it");

    assert_eq!(
        created.message,
        "Created the session feat-cart; setting it up"
    );
    assert_eq!(
        calls(&core, "create"),
        [
            "create shop feat-cart agent=claude prompt=Add a cart page base=develop \
             database=empty"
        ]
    );
    assert_eq!(model.dialog(), Dialog::None);
    assert_eq!(model.new_session(), None);
    assert_eq!(
        model.selection(),
        Selection::Session("shop/feat-cart".to_owned())
    );
    assert_eq!(
        sessions(&model),
        ["shop/checkout: Running", "shop/feat-cart: Setting up"]
    );
}

#[glib::async_test]
async fn a_worktree_session_without_an_agent_sends_no_first_prompt() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let model = running(&core).await;
    model.open_new_session(None).await;
    let dialog = dialog(&model);
    dialog.set_branch("teammate-fix");
    dialog.set_agent(None::<String>);
    dialog.set_prompt("ignored without an agent");
    dialog.refresh_preview().await;

    let preview = dialog.preview().unwrap();
    assert_eq!(
        preview.flow,
        "Worktree and branch \u{2192} Environment: files, dependencies, database, processes"
    );
    assert_eq!(
        preview.agent_hint,
        "No agent: a running copy of the branch, for example to try a teammate's work. You \
         can start an agent later."
    );
    model.confirm_new_session().await.unwrap();

    assert_eq!(calls(&core, "create"), ["create shop teammate-fix"]);
}

#[glib::async_test]
async fn a_single_session_works_in_the_main_checkout_and_always_has_an_agent() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let model = running(&core).await;
    model.open_new_session(None).await;
    let dialog = dialog(&model);
    dialog.set_agent(None::<String>);

    dialog.set_mode("single");
    dialog.refresh_preview().await;

    // Switching to a single session without an agent picks the first detected again.
    assert_eq!(dialog.agent().as_deref(), Some("claude"));
    let preview = dialog.preview().unwrap();
    assert!(!preview.is_worktree);
    assert!(!preview.allows_no_agent);
    assert_eq!(preview.works_in, "Works in /code/shop, on main.");
    assert_eq!(
        preview.flow,
        "Claude Code starts in /code/shop right away, with no setup. Dailies doesn't \
         change the main checkout."
    );
    assert_eq!(preview.session_url, None);
    assert!(dialog.can_create());

    dialog.set_prompt("Fix the flaky test");
    let created = model.confirm_new_session().await.unwrap();

    assert_eq!(created.message, "Created the session Claude Code on main");
    assert_eq!(
        calls(&core, "create-single"),
        ["create-single shop claude prompt=Fix the flaky test"]
    );
    assert_eq!(
        model.selection(),
        Selection::Session("shop/claude-code-on-main".to_owned())
    );
}

#[glib::async_test]
async fn a_single_session_beside_an_active_one_waits_for_the_users_acknowledgement() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    *core.session_preview.borrow_mut() = Box::new(|project, mode, branch, choices| {
        Ok(with_active_single_session(fake::session_preview_of(
            project, mode, branch, choices,
        )))
    });
    let model = running(&core).await;
    model.open_new_session(None).await;
    let dialog = dialog(&model);
    dialog.set_mode("single");
    dialog.refresh_preview().await;

    assert_eq!(
        dialog.preview().unwrap().single_warning.as_deref(),
        Some("Claude Code on main is already working in the main checkout.")
    );
    assert!(!dialog.can_create());
    assert_eq!(model.confirm_new_session().await, None);

    dialog.set_acknowledges_active(true);
    assert!(dialog.can_create());
    model.confirm_new_session().await.unwrap();

    assert_eq!(
        calls(&core, "create-single"),
        ["create-single shop claude acknowledged"]
    );
}

#[glib::async_test]
async fn a_branch_with_its_own_config_waits_for_the_users_consent_to_run_it() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    *core.session_preview.borrow_mut() = Box::new(|project, mode, branch, choices| {
        let mut preview = fake::session_preview_of(project, mode, branch, choices);
        preview.config_warning = Some(format!("{branch} has its own .dailies.toml"));
        Ok(preview)
    });
    let model = running(&core).await;
    model.open_new_session(None).await;
    let dialog = dialog(&model);
    dialog.set_branch("teammate");
    dialog.refresh_preview().await;

    assert!(!dialog.can_create());
    assert_eq!(model.confirm_new_session().await, None);
    dialog.set_accepts_config(true);
    assert!(dialog.can_create());

    // Consent is for one branch's config.
    dialog.set_branch("another");
    dialog.refresh_preview().await;
    assert!(!dialog.accepts_config());
    assert!(!dialog.can_create());
}

#[glib::async_test]
async fn a_refused_create_keeps_the_dialog_open_with_the_cores_refusal() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    *core.create_refusal.borrow_mut() = Some(invalid("the branch feat-cart is checked out"));
    let model = running(&core).await;
    model.open_new_session(None).await;
    let dialog = dialog(&model);
    dialog.set_branch("feat-cart");
    dialog.refresh_preview().await;

    assert_eq!(model.confirm_new_session().await, None);

    assert_eq!(model.dialog(), Dialog::NewSession);
    assert_eq!(
        dialog.problem().as_deref(),
        Some("the branch feat-cart is checked out")
    );
    assert!(!dialog.is_creating());
    assert_eq!(model.selection(), Selection::Home);
    // Changing the form takes the refusal away.
    dialog.set_branch("feat-cart-2");
    assert_eq!(dialog.problem(), None);
}

#[glib::async_test]
async fn another_project_gets_its_own_defaults() {
    let core = FakeCore::new(vec![
        project("shop", "main", &[]),
        project("blog", "main", &[]),
    ]);
    let model = running(&core).await;
    model.open_new_session(None).await;
    let dialog = dialog(&model);
    assert_eq!(
        dialog
            .projects()
            .iter()
            .map(|project| project.label.as_str())
            .collect::<Vec<_>>(),
        [
            "shop \u{2014} Laravel \u{b7} /code/shop",
            "blog \u{2014} Laravel \u{b7} /code/blog",
        ]
    );
    dialog.set_mode("single");
    dialog.set_base_branch(Some("develop"));
    dialog.set_agent(Some("gemini"));

    dialog.set_project("blog");
    glib::timeout_future(PAUSE).await;

    assert_eq!(dialog.project(), "blog");
    assert_eq!(dialog.mode(), "worktree");
    assert_eq!(dialog.base_branch().as_deref(), Some("main"));
    assert_eq!(dialog.agent().as_deref(), Some("claude"));
    assert_eq!(
        calls(&core, "preview-session").last().unwrap(),
        "preview-session blog default  agent=claude"
    );
}

#[glib::async_test]
async fn new_session_opens_on_the_project_it_was_opened_from() {
    let core = FakeCore::new(vec![
        project("shop", "main", &[]),
        project("blog", "main", &[]),
    ]);
    let model = running(&core).await;

    model.open_new_session(Some("blog")).await;

    assert_eq!(dialog(&model).project(), "blog");
}

#[glib::async_test]
async fn new_session_doesnt_open_without_a_project() {
    let core = FakeCore::new(Vec::new());
    let model = running(&core).await;

    model.open_new_session(None).await;

    assert_eq!(model.dialog(), Dialog::None);
    assert_eq!(model.new_session(), None);
}

#[glib::async_test]
async fn cancelling_closes_the_dialog_and_creates_nothing() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let model = running(&core).await;
    model.open_new_session(None).await;
    dialog(&model).set_branch("feat-cart");

    model.close_dialog();

    assert_eq!(model.dialog(), Dialog::None);
    assert_eq!(model.confirm_new_session().await, None);
    assert_eq!(calls(&core, "create"), Vec::<String>::new());
    assert_eq!(model.selection(), Selection::Home);
}

#[glib::async_test]
async fn an_agent_that_isnt_detected_cant_be_the_sessions() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let model = running(&core).await;
    model.open_new_session(None).await;
    let dialog = dialog(&model);
    dialog.set_branch("feat-cart");

    dialog.set_agent(Some("codex"));
    dialog.refresh_preview().await;

    assert_eq!(
        dialog.preview().unwrap().agent_problem.as_deref(),
        Some("Codex isn't detected on this computer")
    );
    assert!(!dialog.can_create());
}
