//! The control endpoint (NF-7): clients reach the API only with the per-install token.

mod support;

use dailies_core::api::ProjectChoices;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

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
            .add_project(&repo, ProjectChoices::default())
            .unwrap()
    })
    .await
    .unwrap();

    assert_eq!(project.project.name, "shop");
}

#[tokio::test]
async fn a_client_says_to_start_the_host_when_none_has_run() {
    let dir = tempfile::tempdir().unwrap();

    let error = ControlClient::connect(&DailiesHome::new(dir.path())).unwrap_err();

    assert!(matches!(error, ClientError::NoHost), "{error:?}");
    assert!(
        error
            .to_string()
            .contains("open the Dailies app or run `dailies serve`"),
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

#[tokio::test]
async fn a_client_sends_nothing_to_the_port_a_crashed_host_left_in_its_lock_file() {
    let dir = tempfile::tempdir().unwrap();
    // Something else now listens on the port the crashed host used.
    let impostor = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = impostor.local_addr().unwrap();
    let reached = Arc::new(AtomicBool::new(false));
    tokio::spawn({
        let reached = Arc::clone(&reached);
        async move {
            let _connection = impostor.accept().await;
            reached.store(true, Ordering::SeqCst);
        }
    });
    // What a crashed host leaves behind: a lock file nobody holds, and the token.
    let lock = format!(r#"{{"pid":1,"control":"{addr}","proxy":"{addr}"}}"#);
    std::fs::write(dir.path().join("host.lock"), lock).unwrap();
    std::fs::write(dir.path().join("token"), "a".repeat(64)).unwrap();
    let home = DailiesHome::new(dir.path());

    let result = tokio::task::spawn_blocking(move || {
        ControlClient::connect(&home).and_then(|client| client.sessions().map(drop))
    })
    .await
    .unwrap();

    assert!(matches!(result, Err(ClientError::NoHost)), "{result:?}");
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(
        !reached.load(Ordering::SeqCst),
        "the client connected to the old port"
    );
}
