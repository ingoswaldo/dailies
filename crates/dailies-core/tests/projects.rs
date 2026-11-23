//! Adding (PR-1) and removing (PR-6) projects through the core's API.

mod support;

use dailies_core::api::{BeforeDelete, ErrorKind, ProjectChoices, SessionChoices};
use support::{TestHost, commit_config, with_url};

#[tokio::test]
async fn a_project_is_named_after_its_folder() {
    let host = TestHost::start().await;
    let repo = host.repo("My Shop");

    let project = host
        .core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap()
        .project;

    assert_eq!(project.name, "my-shop");
    assert_eq!(project.path, repo);
}

#[tokio::test]
async fn a_folder_that_is_not_a_git_repository_is_refused() {
    let host = TestHost::start().await;
    let folder = host.dir.path().join("plain");
    std::fs::create_dir(&folder).unwrap();

    let error = host
        .core()
        .add_project(&folder, ProjectChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid);
    assert!(error.message.contains("is not a git repository"), "{error}");
}

#[tokio::test]
async fn a_folder_inside_a_repository_is_refused_and_the_repository_named() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    let inner = repo.join("src");
    std::fs::create_dir(&inner).unwrap();

    let error = host
        .core()
        .add_project(&inner, ProjectChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid);
    assert!(
        error.message.contains(&repo.display().to_string()),
        "{error}"
    );
}

#[tokio::test]
async fn the_same_repository_cannot_be_added_twice() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let error = host
        .core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Conflict);
    assert!(
        error.message.contains("already the project shop"),
        "{error}"
    );
}

#[tokio::test]
async fn a_project_whose_folder_name_is_taken_gets_a_suffix() {
    let host = TestHost::start().await;
    let first = host.repo("shop");
    let second = host.repo("other/shop");
    host.core()
        .add_project(&first, ProjectChoices::default())
        .await
        .unwrap();

    let project = host
        .core()
        .add_project(&second, ProjectChoices::default())
        .await
        .unwrap()
        .project;

    assert!(project.name.starts_with("shop-"), "{}", project.name);
    assert_ne!(project.name, "shop");
}

#[tokio::test]
async fn a_project_can_be_added_with_its_main_checkout_url() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");

    let project = host
        .core()
        .add_project(&repo, with_url("https://shop.test"))
        .await
        .unwrap()
        .project;

    assert_eq!(
        project.main_checkout_url.as_deref(),
        Some("https://shop.test")
    );
}

#[tokio::test]
async fn a_main_checkout_url_can_be_set_and_cleared_later() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    let added = host
        .core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap()
        .project;
    assert_eq!(added.main_checkout_url, None);

    let set = host
        .core()
        .set_main_checkout_url("shop", Some("http://localhost:3000"))
        .await
        .unwrap();
    assert_eq!(
        set.main_checkout_url.as_deref(),
        Some("http://localhost:3000")
    );
    let overview = host.core().overview().await.unwrap();
    assert_eq!(
        overview.projects[0].main_checkout.url.as_deref(),
        Some("http://localhost:3000")
    );

    let cleared = host
        .core()
        .set_main_checkout_url("shop", None)
        .await
        .unwrap();
    assert_eq!(cleared.main_checkout_url, None);
    let overview = host.core().overview().await.unwrap();
    assert_eq!(overview.projects[0].main_checkout.url, None);
}

#[tokio::test]
async fn a_main_checkout_url_that_is_not_absolute_http_is_refused_and_changes_nothing() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    host.core()
        .add_project(&repo, with_url("https://shop.test"))
        .await
        .unwrap();

    for url in ["ftp://shop.test", "/shop", "shop.test"] {
        let error = host
            .core()
            .set_main_checkout_url("shop", Some(url))
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Invalid, "{url}");
        assert!(
            error.message.contains("absolute http or https URL"),
            "{error}"
        );
    }
    let overview = host.core().overview().await.unwrap();
    assert_eq!(
        overview.projects[0].main_checkout.url.as_deref(),
        Some("https://shop.test")
    );

    let other = host.repo("billing");
    let error = host
        .core()
        .add_project(&other, with_url("billing.test"))
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Invalid);
    let overview = host.core().overview().await.unwrap();
    assert_eq!(overview.projects.len(), 1, "the refused project was added");
}

#[tokio::test]
async fn the_main_checkout_url_of_a_project_that_does_not_exist_is_not_found() {
    let host = TestHost::start().await;

    let error = host
        .core()
        .set_main_checkout_url("shop", Some("https://shop.test"))
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::NotFound);
}

fn choices(name: Option<&str>, stack: Option<&str>, mode: Option<&str>) -> ProjectChoices {
    ProjectChoices {
        name: name.map(str::to_owned),
        stack: stack.map(str::to_owned),
        default_mode: mode.map(str::to_owned),
        url: None,
    }
}

#[tokio::test]
async fn a_project_can_be_given_its_own_name() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");

    let added = host
        .core()
        .add_project(&repo, choices(Some("storefront"), None, None))
        .await
        .unwrap();

    assert_eq!(added.project.name, "storefront");
    let overview = host.core().overview().await.unwrap();
    assert_eq!(overview.projects[0].name, "storefront");
}

#[tokio::test]
async fn a_taken_or_invalid_name_is_refused_and_nothing_is_stored_or_written() {
    let host = TestHost::start().await;
    let first = host.repo("shop");
    host.core()
        .add_project(&first, ProjectChoices::default())
        .await
        .unwrap();
    let repo = host.repo("billing");

    for (name, kind, says) in [
        ("shop", ErrorKind::Conflict, "already named shop"),
        ("My Shop", ErrorKind::Invalid, "not a valid project name"),
    ] {
        let error = host
            .core()
            .add_project(&repo, choices(Some(name), Some("laravel"), Some("single")))
            .await
            .unwrap_err();

        assert_eq!(error.kind, kind, "{name}");
        assert!(error.message.contains(says), "{error}");
        assert!(!repo.join(".dailies.toml").exists());
        assert_eq!(host.core().overview().await.unwrap().projects.len(), 1);
    }
}

#[tokio::test]
async fn laravel_and_single_write_exactly_their_draft_with_the_uncommitted_note() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");

    let added = host
        .core()
        .add_project(&repo, choices(None, Some("laravel"), Some("single")))
        .await
        .unwrap();

    let file = repo.join(".dailies.toml");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "stack = \"laravel\"\ndefault_mode = \"single\"\n"
    );
    assert_eq!(added.written_file, Some(file));
    let note = added.note.expect("an uncommitted note");
    assert!(note.contains("isn't committed"), "{note}");
}

#[tokio::test]
async fn no_preset_and_worktree_write_no_file() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");

    let added = host
        .core()
        .add_project(&repo, choices(None, None, Some("worktree")))
        .await
        .unwrap();

    assert!(!repo.join(".dailies.toml").exists());
    assert_eq!(added.written_file, None);
    assert_eq!(added.note, None);
}

#[tokio::test]
async fn an_existing_dailies_toml_is_never_modified() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    let mine = b"# mine\ndefault_mode = \"worktree\"\n";
    std::fs::write(repo.join(".dailies.toml"), mine).unwrap();

    let added = host
        .core()
        .add_project(&repo, choices(None, Some("laravel"), Some("single")))
        .await
        .unwrap();

    assert_eq!(std::fs::read(repo.join(".dailies.toml")).unwrap(), mine);
    assert_eq!(added.written_file, None);
}

#[tokio::test]
async fn removing_a_project_forgets_it_and_leaves_its_folder_untouched() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    host.core()
        .add_project(&repo, choices(None, Some("laravel"), None))
        .await
        .unwrap();
    host.core()
        .set_main_checkout_url("shop", Some("https://shop.test"))
        .await
        .unwrap();
    let draft = std::fs::read_to_string(repo.join(".dailies.toml")).unwrap();

    let removed = host.core().remove_project("shop").await.unwrap();

    assert_eq!(removed.name, "shop");
    assert_eq!(host.core().overview().await.unwrap().projects.len(), 0);
    assert_eq!(
        std::fs::read_to_string(repo.join(".dailies.toml")).unwrap(),
        draft
    );
    let readded = host
        .core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap()
        .project;
    assert_eq!(readded.name, "shop");
    assert_eq!(readded.main_checkout_url, None);
}

#[tokio::test]
async fn a_project_with_sessions_is_not_removed_and_its_sessions_are_named() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    commit_config(&repo, "[processes]\nworker = \"exec sleep 60\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let error = host.core().remove_project("shop").await.unwrap_err();

    assert_eq!(error.kind, ErrorKind::Conflict);
    assert!(error.message.contains("feat-x"), "{error}");
    assert_eq!(host.core().overview().await.unwrap().projects.len(), 1);

    host.core()
        .cut_session("shop/feat-x", BeforeDelete::Run)
        .await
        .unwrap();
    host.core().remove_project("shop").await.unwrap();
}

#[tokio::test]
async fn removing_a_project_that_does_not_exist_is_not_found() {
    let host = TestHost::start().await;

    let error = host.core().remove_project("shop").await.unwrap_err();

    assert_eq!(error.kind, ErrorKind::NotFound);
}
