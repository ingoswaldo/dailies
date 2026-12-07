//! Opening the main checkout in the browser (EN-7): its main checkout URL, which the
//! user's own setup serves, and what a single session opens, as it has no session URL.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use dailies_core::api::{ErrorKind, NewAgent, ProjectChoices};
use dailies_core::view_models::{PromptArgumentView, ResumeArgumentView, SessionView};
use support::{TestHost, wait_for_file, with_url};

#[tokio::test]
async fn a_project_with_a_main_checkout_url_opens_it_in_the_browser() {
    let (host, opened) = TestHost::with_recording_browser().await;
    let repo = host.repo("shop");
    host.core()
        .add_project(&repo, with_url("http://shop.test:8080/admin"))
        .await
        .unwrap();

    let shown = host.core().open_main_checkout("shop").await.unwrap();

    assert_eq!(shown.url, "http://shop.test:8080/admin");
    assert_eq!(
        wait_for_file(&opened).await,
        "http://shop.test:8080/admin\n"
    );
}

#[tokio::test]
async fn a_project_without_a_main_checkout_url_is_refused_and_nothing_opens() {
    let (host, opened) = TestHost::with_recording_browser().await;
    let repo = host.repo("shop");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let refused = host.core().open_main_checkout("shop").await.unwrap_err();

    assert_eq!(refused.kind, ErrorKind::Invalid, "{refused:?}");
    assert!(
        refused.message.contains("shop has no main checkout URL")
            && refused.message.contains("`dailies project url shop <url>`"),
        "{refused:?}"
    );
    assert!(!opened.exists(), "the browser was opened");
}

#[tokio::test]
async fn opening_the_main_checkout_of_a_project_that_does_not_exist_is_not_found() {
    let (host, opened) = TestHost::with_recording_browser().await;

    let refused = host.core().open_main_checkout("shop").await.unwrap_err();

    assert_eq!(refused.kind, ErrorKind::NotFound, "{refused:?}");
    assert!(!opened.exists(), "the browser was opened");
}

#[tokio::test]
async fn a_single_session_opens_its_projects_main_checkout_url() {
    let (host, opened) = TestHost::with_recording_browser().await;
    let repo = host.repo("shop");
    host.core()
        .add_project(&repo, with_url("https://shop.test"))
        .await
        .unwrap();
    let session = single_session(&host).await;

    let shown = host
        .core()
        .open_session(&session.reference())
        .await
        .unwrap();

    assert_eq!(shown.url, "https://shop.test");
    assert_eq!(wait_for_file(&opened).await, "https://shop.test\n");
}

#[tokio::test]
async fn a_single_session_of_a_project_without_a_main_checkout_url_is_refused() {
    let (host, opened) = TestHost::with_recording_browser().await;
    let repo = host.repo("shop");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = single_session(&host).await;

    let refused = host
        .core()
        .open_session(&session.reference())
        .await
        .unwrap_err();

    assert_eq!(refused.kind, ErrorKind::Invalid, "{refused:?}");
    assert!(
        refused.message.contains("is a single session")
            && refused.message.contains("`dailies project url shop <url>`"),
        "{refused:?}"
    );
    assert!(!opened.exists(), "the browser was opened");
}

/// A single session of `shop`, with an agent that only waits.
async fn single_session(host: &TestHost) -> SessionView {
    let agent = host.dir.path().join("bin/waiting-agent");
    support::write(&agent, "#!/bin/sh\nexec cat\n");
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
    host.core()
        .add_agent(NewAgent {
            name: "Waiting".to_owned(),
            command: agent.display().to_string(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::None,
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();
    host.core()
        .create_single_session("shop", "waiting", None, false)
        .await
        .unwrap()
}
