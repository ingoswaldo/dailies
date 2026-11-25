//! Add project against a fake core, with project previews built by hand: which dialog is
//! open, what it shows of the core's project preview and of its refusals, and what adding
//! and cancelling do.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use dailies_core::view_models::ConfigFileView;
use dailies_linux_model::{AddProject, CoreError, Dialog, HostModel, SidebarItem};
use gio::prelude::*;

use crate::fake::{FakeCore, invalid, preview_of, project, refused_folder};

/// A model running on `core`.
async fn running(core: &Rc<FakeCore>) -> HostModel {
    let model = HostModel::new();
    model
        .run(Rc::clone(core) as _)
        .await
        .expect("the model reads the fake core");
    model
}

/// The open Add project dialog.
fn dialog(model: &HostModel) -> AddProject {
    assert_eq!(model.dialog(), Dialog::AddProject);
    model.add_project().expect("Add project is open")
}

/// What the dialog's preview found, as `<label>: <evidence>`.
fn findings(dialog: &AddProject) -> Vec<String> {
    dialog
        .preview()
        .expect("the dialog shows a preview")
        .findings
        .iter()
        .map(|finding| format!("{}: {}", finding.label, finding.evidence))
        .collect()
}

#[glib::async_test]
async fn add_project_opens_on_the_chosen_folder_with_its_project_preview() {
    let core = FakeCore::new(Vec::new());
    let model = running(&core).await;
    assert_eq!(model.dialog(), Dialog::None);

    model.open_add_project(Path::new("/code/shop")).await;

    let dialog = dialog(&model);
    assert_eq!(dialog.folder(), "/code/shop");
    assert_eq!(dialog.name(), "shop");
    assert_eq!(dialog.stack().as_deref(), Some("laravel"));
    assert_eq!(dialog.mode(), "worktree");
    assert_eq!(
        findings(&dialog),
        [
            "Laravel 13: composer.json laravel/framework ^13.0",
            "SQLite: .env DB_CONNECTION=sqlite",
        ]
    );
    let preview = dialog.preview().unwrap();
    let file = preview.config_file.expect("the preview shows the file");
    assert_eq!(file.heading, ".dailies.toml · draft");
    assert_eq!(file.text, "stack = \"laravel\"\n");
    assert_eq!(
        file.note,
        "Dailies writes it when you add the project. The laravel preset supplies the rest. \
         Commit it to share the setup; personal overrides go in .dailies.local.toml."
    );
    assert_eq!(
        preview.effective_config.as_deref(),
        Some("[app]\nport = 8000  # laravel preset\n")
    );
    assert!(dialog.can_add());
    // The core suggested the Laravel preset, so the draft is previewed again with it.
    assert_eq!(
        *core.calls.borrow(),
        [
            "preview /code/shop mode=worktree",
            "preview /code/shop stack=laravel mode=worktree",
        ]
    );
}

#[glib::async_test]
async fn a_folder_the_core_refuses_shows_why_and_cant_be_added() {
    let core = FakeCore::new(Vec::new());
    *core.preview.borrow_mut() =
        Box::new(|path, _| Ok(refused_folder(path, "/code/notes is not a git repository")));
    let model = running(&core).await;

    model.open_add_project(Path::new("/code/notes")).await;

    let dialog = dialog(&model);
    let preview = dialog.preview().unwrap();
    assert_eq!(
        preview.folder_problem.as_deref(),
        Some("/code/notes is not a git repository")
    );
    assert_eq!(preview.config_file, None);
    assert_eq!(findings(&dialog), Vec::<String>::new());
    assert!(!dialog.can_add());

    assert_eq!(model.confirm_add_project().await, None);
    assert_eq!(model.dialog(), Dialog::AddProject);
    assert!(
        !core
            .calls
            .borrow()
            .iter()
            .any(|call| call.starts_with("add"))
    );
}

/// The sidebar's rows' titles.
fn sidebar(model: &HostModel) -> Vec<String> {
    model
        .sidebar()
        .iter::<SidebarItem>()
        .map(|item| item.expect("the sidebar lists sidebar items").title())
        .collect()
}

#[glib::async_test]
async fn adding_the_project_closes_the_dialog_and_the_sidebar_lists_it() {
    let core = FakeCore::new(vec![project("blog", "main", &[])]);
    let model = running(&core).await;
    model.open_add_project(Path::new("/code/shop")).await;
    let dialog = dialog(&model);
    dialog.set_mode("single");
    dialog.set_url(" https://shop.test ");
    dialog.refresh_preview().await;

    let added = model.confirm_add_project().await.expect("the core adds it");

    assert_eq!(added.message, "Added the project shop");
    assert_eq!(model.dialog(), Dialog::None);
    assert_eq!(model.add_project(), None);
    assert_eq!(sidebar(&model), ["", "blog", "main", "shop", "main"]);
    assert_eq!(
        core.calls.borrow().last().unwrap(),
        "add /code/shop stack=laravel mode=single url=https://shop.test"
    );
}

#[glib::async_test]
async fn a_refused_add_keeps_the_dialog_open_with_the_cores_refusal() {
    let core = FakeCore::new(Vec::new());
    *core.add_refusal.borrow_mut() = Some(invalid(
        "the main checkout URL must be an absolute http or https URL",
    ));
    let model = running(&core).await;
    model.open_add_project(Path::new("/code/shop")).await;
    let dialog = dialog(&model);
    dialog.set_url("shop.test");

    assert_eq!(model.confirm_add_project().await, None);

    assert_eq!(model.dialog(), Dialog::AddProject);
    assert_eq!(
        dialog.problem().as_deref(),
        Some("the main checkout URL must be an absolute http or https URL")
    );
    assert!(!dialog.is_adding());
    assert_eq!(sidebar(&model), [""]);
    // Changing what the core refused takes its refusal away.
    dialog.set_url("https://shop.test");
    assert_eq!(dialog.problem(), None);
    assert!(dialog.can_add());
}

#[glib::async_test]
async fn cancelling_closes_the_dialog_and_adds_nothing() {
    let core = FakeCore::new(Vec::new());
    let model = running(&core).await;
    model.open_add_project(Path::new("/code/shop")).await;

    model.close_dialog();

    assert_eq!(model.dialog(), Dialog::None);
    assert_eq!(model.add_project(), None);
    assert_eq!(model.confirm_add_project().await, None);
    assert!(
        core.calls
            .borrow()
            .iter()
            .all(|call| call.starts_with("preview"))
    );
    assert_eq!(sidebar(&model), [""]);
}

#[glib::async_test]
async fn a_typed_name_is_previewed_once_typing_pauses_and_a_taken_one_cant_be_added() {
    let core = FakeCore::new(Vec::new());
    *core.preview.borrow_mut() = Box::new(|path, choices| {
        let mut preview = preview_of(path);
        if choices.name.as_deref() == Some("blog") {
            preview.name_problem = Some("the project at /code/blog is already named blog".into());
        }
        Ok(preview)
    });
    let model = running(&core).await;
    model.open_add_project(Path::new("/code/shop")).await;
    let dialog = dialog(&model);

    dialog.set_name("blo");
    dialog.set_name("blog");
    // The preview is of the old name until the core previews the new one.
    assert!(!dialog.can_add());
    glib::timeout_future(Duration::from_millis(400)).await;

    assert_eq!(
        dialog.preview().unwrap().name_problem.as_deref(),
        Some("the project at /code/blog is already named blog")
    );
    assert!(!dialog.can_add());
    let named: Vec<_> = core
        .calls
        .borrow()
        .iter()
        .filter(|call| call.contains("name="))
        .cloned()
        .collect();
    assert_eq!(
        named,
        ["preview /code/shop name=blog stack=laravel mode=worktree"]
    );
}

#[glib::async_test]
async fn a_repository_with_its_own_dailies_toml_shows_it_and_doesnt_use_the_preset() {
    let core = FakeCore::new(Vec::new());
    *core.preview.borrow_mut() = Box::new(|path, _| {
        let mut preview = preview_of(path);
        preview.config_file = Some(ConfigFileView {
            text: "[app]\nport = 9000\n".to_owned(),
            is_existing: true,
        });
        Ok(preview)
    });
    let model = running(&core).await;

    model.open_add_project(Path::new("/code/shop")).await;

    let dialog = dialog(&model);
    assert!(dialog.uses_existing_file());
    let file = dialog.preview().unwrap().config_file.unwrap();
    assert_eq!(file.heading, ".dailies.toml · existing, read-only");
    assert_eq!(file.text, "[app]\nport = 9000\n");
    assert_eq!(
        file.note,
        "Dailies never changes this file. Edit it in your editor."
    );
    assert!(dialog.can_add());
}

#[glib::async_test]
async fn when_the_core_cant_preview_the_dialog_says_why() {
    let core = FakeCore::new(Vec::new());
    *core.preview.borrow_mut() = Box::new(|_, _| Err(CoreError::Stopped));
    let model = running(&core).await;

    model.open_add_project(Path::new("/code/shop")).await;

    let dialog = dialog(&model);
    assert_eq!(dialog.preview(), None);
    assert_eq!(
        dialog.problem().as_deref(),
        Some("the Dailies host has stopped")
    );
    assert!(!dialog.can_add());
}

#[glib::async_test]
async fn a_draft_with_nothing_but_the_defaults_says_no_file_is_written() {
    let core = FakeCore::new(Vec::new());
    *core.preview.borrow_mut() = Box::new(|path, _| {
        let mut preview = preview_of(path);
        preview.suggested_stack = None;
        preview.config_file = Some(ConfigFileView {
            text: String::new(),
            is_existing: false,
        });
        Ok(preview)
    });
    let model = running(&core).await;

    model.open_add_project(Path::new("/code/tool")).await;

    let file = dialog(&model).preview().unwrap().config_file.unwrap();
    assert_eq!(file.heading, ".dailies.toml · draft");
    assert_eq!(
        file.text,
        "Nothing differs from the defaults, so Dailies writes no file."
    );
    assert_eq!(file.note, "Personal overrides go in .dailies.local.toml.");
}

#[glib::async_test]
async fn add_project_doesnt_open_again_while_it_is_open() {
    let core = FakeCore::new(Vec::new());
    let model = running(&core).await;
    model.open_add_project(Path::new("/code/shop")).await;
    let open = dialog(&model);

    model.open_add_project(Path::new("/code/blog")).await;

    assert_eq!(dialog(&model), open);
    assert_eq!(open.folder(), "/code/shop");
}

#[glib::async_test]
async fn another_folder_gets_its_own_suggestions_but_keeps_a_typed_name() {
    let core = FakeCore::new(Vec::new());
    *core.preview.borrow_mut() = Box::new(|path, _| {
        let mut preview = preview_of(path);
        if path.ends_with("tool") {
            preview.suggested_stack = None;
        }
        Ok(preview)
    });
    let model = running(&core).await;
    model.open_add_project(Path::new("/code/shop")).await;
    let dialog = dialog(&model);
    dialog.set_name("store");

    dialog.set_folder(Path::new("/code/tool"));
    glib::timeout_future(Duration::from_millis(400)).await;

    assert_eq!(dialog.folder(), "/code/tool");
    assert_eq!(dialog.name(), "store");
    assert_eq!(dialog.stack(), None);
    assert!(dialog.can_add());
}

#[glib::async_test]
async fn a_stack_preset_the_user_picks_overrides_the_suggestion() {
    let core = FakeCore::new(Vec::new());
    let model = running(&core).await;
    model.open_add_project(Path::new("/code/shop")).await;
    let dialog = dialog(&model);

    dialog.set_stack(None::<String>);
    glib::timeout_future(Duration::from_millis(400)).await;

    assert_eq!(dialog.stack(), None);
    assert_eq!(
        core.calls.borrow().last().unwrap(),
        "preview /code/shop mode=worktree"
    );
    assert!(dialog.can_add());
}

#[glib::async_test]
async fn adding_says_when_dailies_wrote_a_dailies_toml_that_isnt_committed() {
    let core = FakeCore::new(Vec::new());
    core.writes_file.set(true);
    let model = running(&core).await;
    model.open_add_project(Path::new("/code/shop")).await;

    let added = model.confirm_add_project().await.unwrap();

    assert_eq!(
        added.message,
        "Added the project shop and wrote its .dailies.toml"
    );
    assert_eq!(added.note.as_deref(), Some(".dailies.toml isn't committed"));
}
