//! The control endpoint (NF-7): clients reach the API only with the per-install token.

mod support;

use std::os::unix::fs::PermissionsExt;

use dailies_core::DailiesHome;
use dailies_core::client::{ClientError, ControlClient};
use support::TestHost;

fn list_sessions(authorization: Option<&str>) -> String {
    let authorization = authorization
        .map(|value| format!("authorization: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "GET /v1/sessions HTTP/1.1\r\nhost: 127.0.0.1\r\n{authorization}connection: close\r\n\r\n"
    )
}

#[tokio::test]
async fn a_request_without_the_token_is_refused() {
    let host = TestHost::start().await;

    let response = support::send_raw(host.host.control_addr(), &list_sessions(None)).await;

    assert!(response.starts_with("HTTP/1.1 401"), "{response}");
}

#[tokio::test]
async fn a_request_with_a_wrong_token_is_refused() {
    let host = TestHost::start().await;
    let wrong = format!("Bearer {}", "0".repeat(64));

    let response = support::send_raw(host.host.control_addr(), &list_sessions(Some(&wrong))).await;

    assert!(response.starts_with("HTTP/1.1 401"), "{response}");
}

#[tokio::test]
async fn a_request_with_the_install_token_is_served() {
    let host = TestHost::start().await;
    let token = std::fs::read_to_string(host.home().join("token")).unwrap();
    let bearer = format!("Bearer {}", token.trim());

    let response = support::send_raw(host.host.control_addr(), &list_sessions(Some(&bearer))).await;

    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
}

#[tokio::test]
async fn the_token_file_is_readable_by_its_owner_only() {
    let host = TestHost::start().await;

    let mode = std::fs::metadata(host.home().join("token"))
        .unwrap()
        .permissions()
        .mode();

    assert_eq!(mode & 0o777, 0o600, "mode {mode:o}");
}

#[tokio::test]
async fn a_client_reaches_the_api_of_the_running_host() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    let home = DailiesHome::new(host.home());

    let project = tokio::task::spawn_blocking(move || {
        ControlClient::connect(&home)
            .unwrap()
            .add_project(&repo)
            .unwrap()
    })
    .await
    .unwrap();

    assert_eq!(project.name, "shop");
}

#[tokio::test]
async fn a_client_says_to_start_the_host_when_none_has_run() {
    let dir = tempfile::tempdir().unwrap();

    let error = ControlClient::connect(&DailiesHome::new(dir.path())).unwrap_err();

    assert!(matches!(error, ClientError::NoHost), "{error:?}");
    assert!(
        error.to_string().contains("run `dailies serve` first"),
        "{error}"
    );
}

#[tokio::test]
async fn a_client_says_to_start_the_host_once_it_stopped() {
    let host = TestHost::start().await;
    let home = DailiesHome::new(host.home());
    host.host.shutdown().await;

    let error = ControlClient::connect(&home).unwrap_err();

    assert!(matches!(error, ClientError::NoHost), "{error:?}");
}
