//! Settings (EN-7, RV-3): the browser and the editor, kept in the store for every project.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use dailies_core::api::ErrorKind;
use dailies_core::view_models::{KnownAppView, SettingsView};
use support::TestHost;

fn chosen(settings: &SettingsView) -> (Option<&str>, Option<&str>) {
    (
        settings.browser.as_ref().map(|app| app.key.as_str()),
        settings.editor.as_ref().map(|app| app.key.as_str()),
    )
}

#[tokio::test]
async fn the_browser_is_system_default_and_the_editor_first_detected_at_first() {
    let host = TestHost::start().await;

    let settings = host.core().settings().await.unwrap();

    assert_eq!(chosen(&settings), (None, None));
}

#[tokio::test]
async fn a_chosen_browser_and_editor_read_back_with_their_names() {
    let host = TestHost::start().await;

    host.core().set_browser(Some("firefox")).await.unwrap();
    let set = host.core().set_editor(Some("phpstorm")).await.unwrap();
    let read = host.core().settings().await.unwrap();

    assert_eq!(chosen(&set), (Some("firefox"), Some("phpstorm")));
    assert_eq!(chosen(&read), (Some("firefox"), Some("phpstorm")));
    assert_eq!(
        read.browser,
        Some(KnownAppView {
            key: "firefox".to_owned(),
            name: "Firefox".to_owned()
        })
    );
    assert_eq!(read.editor.unwrap().name, "PhpStorm");
}

#[tokio::test]
async fn an_unknown_key_is_refused_and_changes_nothing() {
    let host = TestHost::start().await;
    host.core().set_browser(Some("arc")).await.unwrap();
    host.core().set_editor(Some("zed")).await.unwrap();

    let browser = host.core().set_browser(Some("netscape")).await.unwrap_err();
    let editor = host.core().set_editor(Some("vim")).await.unwrap_err();

    assert_eq!(browser.kind, ErrorKind::Invalid, "{browser:?}");
    assert!(browser.message.contains("netscape"), "{browser:?}");
    assert_eq!(editor.kind, ErrorKind::Invalid, "{editor:?}");
    let settings = host.core().settings().await.unwrap();
    assert_eq!(chosen(&settings), (Some("arc"), Some("zed")));
}

#[tokio::test]
async fn each_setting_goes_back_to_its_default() {
    let host = TestHost::start().await;
    host.core().set_browser(Some("safari")).await.unwrap();
    host.core().set_editor(Some("sublime")).await.unwrap();

    host.core().set_browser(None).await.unwrap();
    let settings = host.core().set_editor(None).await.unwrap();

    assert_eq!(chosen(&settings), (None, None));
}

#[tokio::test]
async fn the_settings_survive_a_new_host() {
    let host = TestHost::start().await;
    host.core().set_browser(Some("brave")).await.unwrap();
    host.core().set_editor(Some("cursor")).await.unwrap();

    let host = host.restart().await;

    let settings = host.core().settings().await.unwrap();
    assert_eq!(chosen(&settings), (Some("brave"), Some("cursor")));
}
