//! Adding projects (PR-1) through the core's API.

mod support;

use dailies_core::api::ErrorKind;
use support::TestHost;

#[tokio::test]
async fn a_project_is_named_after_its_folder() {
    let host = TestHost::start().await;
    let repo = host.repo("My Shop");

    let project = host.core().add_project(&repo).await.unwrap();

    assert_eq!(project.name, "my-shop");
    assert_eq!(project.path, repo);
}

#[tokio::test]
async fn a_folder_that_is_not_a_git_repository_is_refused() {
    let host = TestHost::start().await;
    let folder = host.dir.path().join("plain");
    std::fs::create_dir(&folder).unwrap();

    let error = host.core().add_project(&folder).await.unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid);
    assert!(error.message.contains("is not a git repository"), "{error}");
}

#[tokio::test]
async fn a_folder_inside_a_repository_is_refused_and_the_repository_named() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    let inner = repo.join("src");
    std::fs::create_dir(&inner).unwrap();

    let error = host.core().add_project(&inner).await.unwrap_err();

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
    host.core().add_project(&repo).await.unwrap();

    let error = host.core().add_project(&repo).await.unwrap_err();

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
    host.core().add_project(&first).await.unwrap();

    let project = host.core().add_project(&second).await.unwrap();

    assert!(project.name.starts_with("shop-"), "{}", project.name);
    assert_ne!(project.name, "shop");
}
