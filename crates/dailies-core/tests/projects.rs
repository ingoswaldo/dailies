//! Adding projects (PR-1) through the core's API.

mod support;

use dailies_core::api::ErrorKind;
use support::TestHost;

#[tokio::test]
async fn a_project_is_named_after_its_folder() {
    let host = TestHost::start().await;
    let repo = host.repo("My Shop");

    let project = host.core().add_project(&repo, None).await.unwrap();

    assert_eq!(project.name, "my-shop");
    assert_eq!(project.path, repo);
}

#[tokio::test]
async fn a_folder_that_is_not_a_git_repository_is_refused() {
    let host = TestHost::start().await;
    let folder = host.dir.path().join("plain");
    std::fs::create_dir(&folder).unwrap();

    let error = host.core().add_project(&folder, None).await.unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid);
    assert!(error.message.contains("is not a git repository"), "{error}");
}

#[tokio::test]
async fn a_folder_inside_a_repository_is_refused_and_the_repository_named() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    let inner = repo.join("src");
    std::fs::create_dir(&inner).unwrap();

    let error = host.core().add_project(&inner, None).await.unwrap_err();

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
    host.core().add_project(&repo, None).await.unwrap();

    let error = host.core().add_project(&repo, None).await.unwrap_err();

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
    host.core().add_project(&first, None).await.unwrap();

    let project = host.core().add_project(&second, None).await.unwrap();

    assert!(project.name.starts_with("shop-"), "{}", project.name);
    assert_ne!(project.name, "shop");
}

#[tokio::test]
async fn a_project_can_be_added_with_its_main_checkout_url() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");

    let project = host
        .core()
        .add_project(&repo, Some("https://shop.test"))
        .await
        .unwrap();

    assert_eq!(
        project.main_checkout_url.as_deref(),
        Some("https://shop.test")
    );
}

#[tokio::test]
async fn a_main_checkout_url_can_be_set_and_cleared_later() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    let added = host.core().add_project(&repo, None).await.unwrap();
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
        .add_project(&repo, Some("https://shop.test"))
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
        .add_project(&other, Some("billing.test"))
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
