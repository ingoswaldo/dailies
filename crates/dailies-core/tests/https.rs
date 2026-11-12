//! HTTPS session URLs (EN-6): the local certificate authority, a certificate for each
//! session host, and plain HTTP sent on to HTTPS.

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use dailies_core::api::{BeforeDelete, ProjectChoices, SessionChoices};
use dailies_core::host::Host;
use support::TestHost;

/// The permission bits of `path`.
fn mode(path: &std::path::Path) -> u32 {
    let metadata = fs::metadata(path).expect("the file exists");
    metadata.permissions().mode() & 0o777
}

#[tokio::test]
async fn the_host_creates_its_certificate_authority_with_a_key_only_its_owner_can_read() {
    let host = TestHost::start().await;

    let ca = host.home().join("ca");
    let certificate = fs::read_to_string(ca.join("ca.crt")).unwrap();
    assert!(
        certificate.starts_with("-----BEGIN CERTIFICATE-----"),
        "{certificate}"
    );
    assert!(
        fs::read_to_string(ca.join("ca.key"))
            .unwrap()
            .starts_with("-----BEGIN PRIVATE KEY-----")
    );
    assert_eq!(mode(&ca.join("ca.key")), 0o600);
    assert_eq!(mode(&ca), 0o700);
}

#[tokio::test]
async fn a_restarted_host_keeps_its_certificate_authority() {
    let first = TestHost::start().await;
    let home = first.home();
    let certificate = fs::read(home.join("ca/ca.crt")).unwrap();
    let key = fs::read(home.join("ca/ca.key")).unwrap();
    let TestHost { host, dir: _dir } = first;
    host.shutdown().await;

    let _second = Host::start(support::options(&home)).await.unwrap();

    assert_eq!(fs::read(home.join("ca/ca.crt")).unwrap(), certificate);
    assert_eq!(fs::read(home.join("ca/ca.key")).unwrap(), key);
}

#[tokio::test]
async fn a_session_url_gets_a_certificate_and_key_its_processes_can_use() {
    let host = TestHost::start().await;
    let repo = host.repo("tls-files");
    support::add_php_app(
        &repo,
        "worker = \"echo '{{tls.cert}} {{tls.key}}' > tls.txt; exec sleep 60\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("tls-files", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let certs = host.home().join("certs");
    let certificate = certs.join("feat-x.tls-files.localhost.crt");
    let key = certs.join("feat-x.tls-files.localhost.key");
    let used = support::wait_for_file(&session.worktree.as_deref().unwrap().join("tls.txt")).await;
    assert_eq!(
        used.trim(),
        format!("{} {}", certificate.display(), key.display())
    );
    assert!(
        fs::read_to_string(&certificate)
            .unwrap()
            .starts_with("-----BEGIN CERTIFICATE-----")
    );
    assert!(
        fs::read_to_string(&key)
            .unwrap()
            .starts_with("-----BEGIN PRIVATE KEY-----")
    );
    assert_eq!(mode(&key), 0o600);
}

#[tokio::test]
async fn cutting_a_session_removes_its_certificate_and_key() {
    let host = TestHost::start().await;
    let repo = host.repo("tls-cut");
    support::add_php_app(&repo, "");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .create_session("tls-cut", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let certs = host.home().join("certs");
    assert!(certs.join("feat-x.tls-cut.localhost.crt").exists());

    host.core()
        .cut_session("tls-cut/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert!(!certs.join("feat-x.tls-cut.localhost.crt").exists());
    assert!(!certs.join("feat-x.tls-cut.localhost.key").exists());
}

/// `GET <path>` with the `Host` header `host`, over plain HTTP to the host's HTTP port.
async fn plain_get(host: &TestHost, authority: &str, path: &str) -> String {
    support::send_raw(
        host.host.http_addr(),
        &format!("GET {path} HTTP/1.1\r\nhost: {authority}\r\nconnection: close\r\n\r\n"),
    )
    .await
}

#[tokio::test]
async fn plain_http_to_a_session_host_redirects_to_the_same_path_on_its_session_url() {
    let host = TestHost::start().await;
    let repo = host.repo("redirect");
    support::add_php_app(&repo, "");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("redirect", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let http_port = host.host.http_addr().port();

    let response = plain_get(
        &host,
        &format!("feat-x.redirect.localhost:{http_port}"),
        "/cart?page=2",
    )
    .await;

    assert!(response.starts_with("HTTP/1.1 307"), "{response}");
    let location = format!("{}/cart?page=2", session.url.unwrap());
    assert!(
        response
            .to_lowercase()
            .contains(&format!("\r\nlocation: {location}\r\n")),
        "{response}"
    );
}

#[tokio::test]
async fn plain_http_to_a_host_without_a_session_gets_not_found() {
    let host = TestHost::start().await;

    let response = plain_get(&host, "nope.fixture.localhost", "/").await;

    assert!(response.starts_with("HTTP/1.1 404"), "{response}");
    assert!(response.contains("nope.fixture.localhost"), "{response}");
}
