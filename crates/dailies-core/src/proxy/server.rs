//! The reverse proxy for session URLs: HTTPS on loopback (EN-6). The TLS handshake picks
//! the session host's certificate by the name the client asks for (SNI), and requests are
//! HTTP/1.1.
//!
//! Each request gets its own connection to the session's app; WebSocket and other upgrades
//! are tunnelled byte for byte once the app agrees to them.

use std::convert::Infallible;
use std::fmt::Display;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::header::{self, HeaderMap, HeaderValue};
use hyper::http::uri::PathAndQuery;
use hyper::service::service_fn;
use hyper::upgrade::OnUpgrade;
use hyper::{Request, Response, StatusCode, Uri};
use hyper_util::rt::TokioIo;
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tracing::{debug, warn};

use super::ca::Certificates;
use super::routes::{Routes, host_of};

/// How long a client gets to finish the TLS handshake.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// Headers that describe one connection rather than the request, so a proxy must not pass
/// them on (RFC 9110 §7.6.1).
const HOP_BY_HOP: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

pub(super) type ProxyBody = BoxBody<Bytes, hyper::Error>;

/// The proxy, bound to its loopback port and ready to [`run`](Self::run).
pub(crate) struct Proxy {
    /// On `127.0.0.1`, then on `[::1]` when that could be bound too.
    listeners: Vec<TcpListener>,
    addr: SocketAddr,
    routes: Routes,
    tls: TlsAcceptor,
}

impl std::fmt::Debug for Proxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Proxy")
            .field("addr", &self.addr)
            .field("routes", &self.routes)
            .finish_non_exhaustive()
    }
}

impl Proxy {
    /// Binds `127.0.0.1:<port>`; port 0 picks a free one. Then the same port on `[::1]`,
    /// which macOS 26 resolves `*.localhost` to as well (ADR-0014), unless it can't, as
    /// where IPv6 is off. Never another address (NF-7). Serves the certificates in
    /// `certificates`, as they are issued and removed.
    pub(crate) async fn bind(
        port: u16,
        routes: Routes,
        certificates: &Certificates,
    ) -> io::Result<Self> {
        let tls = TlsAcceptor::from(certificates.server_config().map_err(io::Error::other)?);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        let addr = listener.local_addr()?;
        let mut listeners = vec![listener];
        match TcpListener::bind((Ipv6Addr::LOCALHOST, addr.port())).await {
            Ok(listener) => listeners.push(listener),
            Err(error) => debug!(%error, port = addr.port(), "the proxy doesn't listen on [::1]"),
        }
        Ok(Self {
            listeners,
            addr,
            routes,
            tls,
        })
    }

    pub(crate) fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Serves connections on every address until the task running it is aborted.
    pub(crate) async fn run(self) {
        let mut serving = tokio::task::JoinSet::new();
        for listener in self.listeners {
            serving.spawn(serve(listener, self.routes.clone(), self.tls.clone()));
        }
        // Aborting this task drops the set, which aborts each address's task.
        while serving.join_next().await.is_some() {}
    }
}

/// Serves connections on `listener` until the task running it is aborted.
async fn serve(listener: TcpListener, routes: Routes, tls: TlsAcceptor) {
    loop {
        let (stream, client) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                // Usually out of file descriptors; give connections time to close.
                warn!(%error, "the proxy could not accept a connection");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let routes = routes.clone();
        let tls = tls.clone();
        tokio::spawn(async move {
            let stream = match tokio::time::timeout(HANDSHAKE_TIMEOUT, tls.accept(stream)).await {
                Ok(Ok(stream)) => stream,
                Ok(Err(error)) => {
                    debug!(%error, "a TLS handshake with the proxy failed");
                    return;
                }
                Err(_) => {
                    debug!("a client took too long to finish its TLS handshake");
                    return;
                }
            };
            let service = service_fn(move |request| {
                let routes = routes.clone();
                async move { Ok::<_, Infallible>(forward(request, client, &routes).await) }
            });
            let connection = hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .with_upgrades();
            if let Err(error) = connection.await {
                debug!(%error, "a proxy connection ended with an error");
            }
        });
    }
}

/// Sends `request` to the app of the session it names and returns the app's response.
async fn forward(
    mut request: Request<Incoming>,
    client: SocketAddr,
    routes: &Routes,
) -> Response<ProxyBody> {
    let Some(authority) = requested_authority(&request) else {
        return text(
            StatusCode::BAD_REQUEST,
            "the request names no host\n".to_owned(),
        );
    };
    let Some(port) = routes.port_for(&authority) else {
        let host = host_of(&authority);
        return text(
            StatusCode::NOT_FOUND,
            format!("no Dailies session at {host}\n"),
        );
    };

    let upgrade = upgrade_protocol(request.headers());
    let headers = request.headers_mut();
    remove_hop_by_hop(headers);
    if let Some(protocol) = &upgrade {
        headers.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
        headers.insert(header::UPGRADE, protocol.clone());
    }
    add_forwarded(headers, client, &authority);
    if request.uri().authority().is_some() {
        // An absolute-form target (`GET http://host/path`) names the host the request is
        // for; the app gets the usual origin form and that host in `Host`.
        if let Ok(host) = HeaderValue::from_str(&authority) {
            request.headers_mut().insert(header::HOST, host);
        }
        let path = request
            .uri()
            .path_and_query()
            .cloned()
            .unwrap_or_else(|| PathAndQuery::from_static("/"));
        *request.uri_mut() = Uri::from(path);
    }
    let client_upgrade = upgrade.is_some().then(|| hyper::upgrade::on(&mut request));

    let upstream = match TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await {
        Ok(stream) => stream,
        Err(error) => return bad_gateway(&authority, port, &error),
    };
    let (mut sender, connection) =
        match hyper::client::conn::http1::handshake(TokioIo::new(upstream)).await {
            Ok(handshake) => handshake,
            Err(error) => return bad_gateway(&authority, port, &error),
        };
    tokio::spawn(async move {
        if let Err(error) = connection.with_upgrades().await {
            debug!(%error, "a connection to a session app ended with an error");
        }
    });
    let mut response = match sender.send_request(request).await {
        Ok(response) => response,
        Err(error) => return bad_gateway(&authority, port, &error),
    };

    if response.status() == StatusCode::SWITCHING_PROTOCOLS {
        if let Some(client_upgrade) = client_upgrade {
            tokio::spawn(tunnel(client_upgrade, hyper::upgrade::on(&mut response)));
        }
    } else {
        remove_hop_by_hop(response.headers_mut());
    }
    response.map(BodyExt::boxed)
}

/// The host (and port) the request is for: the target's authority in absolute form,
/// otherwise the `Host` header.
pub(super) fn requested_authority(request: &Request<Incoming>) -> Option<String> {
    if let Some(authority) = request.uri().authority() {
        return Some(authority.as_str().to_owned());
    }
    let host = request.headers().get(header::HOST)?.to_str().ok()?;
    Some(host.to_owned())
}

/// The protocol the client asks to switch to, if it asks for an upgrade.
fn upgrade_protocol(headers: &HeaderMap) -> Option<HeaderValue> {
    connection_tokens(headers)
        .any(|token| token.eq_ignore_ascii_case("upgrade"))
        .then(|| headers.get(header::UPGRADE).cloned())
        .flatten()
}

/// The comma-separated tokens of every `Connection` header.
fn connection_tokens(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
}

fn remove_hop_by_hop(headers: &mut HeaderMap) {
    let listed: Vec<String> = connection_tokens(headers)
        .map(str::to_ascii_lowercase)
        .collect();
    for name in listed
        .iter()
        .map(String::as_str)
        .chain(HOP_BY_HOP.iter().copied())
    {
        headers.remove(name);
    }
}

/// Tells the app who asked, for which host, over which scheme: HTTPS, which the proxy ended.
/// Dailies is the first proxy a browser's request meets, so these replace whatever the
/// client sent.
fn add_forwarded(headers: &mut HeaderMap, client: SocketAddr, authority: &str) {
    let client_ip = HeaderValue::from_str(&client.ip().to_string())
        .expect("an IP address is a valid header value");
    headers.insert("x-forwarded-for", client_ip);
    headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
    if let Ok(host) = HeaderValue::from_str(authority) {
        headers.insert("x-forwarded-host", host);
    }
}

/// Copies bytes both ways between the client and the app once both connections upgraded.
async fn tunnel(client: OnUpgrade, app: OnUpgrade) {
    match tokio::try_join!(client, app) {
        Ok((client, app)) => {
            let mut client = TokioIo::new(client);
            let mut app = TokioIo::new(app);
            if let Err(error) = tokio::io::copy_bidirectional(&mut client, &mut app).await {
                debug!(%error, "an upgraded connection ended with an error");
            }
        }
        Err(error) => debug!(%error, "a connection upgrade failed"),
    }
}

fn bad_gateway(authority: &str, port: u16, error: &dyn Display) -> Response<ProxyBody> {
    let host = host_of(authority);
    debug!(host, port, %error, "a session app is unreachable");
    text(
        StatusCode::BAD_GATEWAY,
        format!("the app of {host} isn't accepting connections on port {port}: {error}\n"),
    )
}

pub(super) fn text(status: StatusCode, body: String) -> Response<ProxyBody> {
    let mut response = Response::new(
        Full::new(Bytes::from(body))
            .map_err(|never| match never {})
            .boxed(),
    );
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::sync::Arc;

    use dailies_domain::naming::{ProjectName, SessionSlug};
    use dailies_domain::session_url::SessionHost;
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, ServerName};
    use rustls::{ClientConfig, RootCertStore};
    use tempfile::TempDir;
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::oneshot;
    use tokio_rustls::TlsConnector;
    use tokio_rustls::client::TlsStream;

    use super::*;
    use crate::proxy::Routes;
    use crate::proxy::ca::{Authority, Certificates};

    fn session_host(slug: &str) -> SessionHost {
        let project: ProjectName = "fixture".parse().unwrap();
        let slug: SessionSlug = slug.parse().unwrap();
        SessionHost::new(&project, &slug)
    }

    fn feat_x() -> SessionHost {
        session_host("feat-x")
    }

    /// A proxy on a free loopback port, with its own certificate authority in a temporary
    /// folder.
    struct TestProxy {
        addr: SocketAddr,
        routes: Routes,
        certificates: Certificates,
        dir: TempDir,
    }

    impl TestProxy {
        async fn start() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let authority = Authority::load_or_create(&dir.path().join("ca")).unwrap();
            let certificates = Certificates::new(authority, dir.path().join("certs"));
            let routes = Routes::default();
            let proxy = Proxy::bind(0, routes.clone(), &certificates).await.unwrap();
            let addr = proxy.local_addr();
            tokio::spawn(proxy.run());
            Self {
                addr,
                routes,
                certificates,
                dir,
            }
        }

        /// Routes `host` to `port`, with a certificate for it.
        async fn route(&self, host: &SessionHost, port: u16) {
            self.certificates.issue(host).await.unwrap();
            self.routes.insert(host, port);
        }

        /// A client that trusts this proxy's CA and offers `alpn`.
        fn client(&self, alpn: &[&[u8]]) -> TlsConnector {
            let ca = CertificateDer::from_pem_file(self.dir.path().join("ca/ca.crt")).unwrap();
            let mut roots = RootCertStore::empty();
            roots.add(ca).unwrap();
            let mut config =
                ClientConfig::builder_with_provider(Arc::new(crate::proxy::ca::crypto_provider()))
                    .with_safe_default_protocol_versions()
                    .unwrap()
                    .with_root_certificates(roots)
                    .with_no_client_auth();
            config.alpn_protocols = alpn.iter().map(|protocol| protocol.to_vec()).collect();
            TlsConnector::from(Arc::new(config))
        }

        /// A TLS connection whose handshake names `server_name`.
        async fn connect(&self, server_name: &str) -> io::Result<TlsStream<TcpStream>> {
            let tcp = TcpStream::connect(self.addr).await?;
            let name = ServerName::try_from(server_name.to_owned()).unwrap();
            self.client(&[b"http/1.1"]).connect(name, tcp).await
        }

        /// Sends `request` over TLS to `server_name` and returns the whole response, read
        /// until the proxy closes the connection.
        async fn send(&self, server_name: &str, request: &str) -> String {
            let mut stream = self.connect(server_name).await.unwrap();
            stream.write_all(request.as_bytes()).await.unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).await.unwrap();
            response
        }
    }

    /// An upstream that answers one request with `ok` and hands back the request head it
    /// received, lowercased.
    async fn recording_upstream() -> (u16, oneshot::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (head_tx, head_rx) = oneshot::channel();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let head = read_head(&mut stream).await;
            stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok")
                .await
                .unwrap();
            head_tx.send(head.to_lowercase()).unwrap();
        });
        (port, head_rx)
    }

    /// Reads up to and including the blank line that ends an HTTP head.
    async fn read_head(stream: &mut (impl AsyncRead + Unpin)) -> String {
        let mut head = Vec::new();
        let mut byte = [0_u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            assert_eq!(
                stream.read(&mut byte).await.unwrap(),
                1,
                "connection closed early"
            );
            head.push(byte[0]);
        }
        String::from_utf8(head).unwrap()
    }

    fn get(host: &str, path: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nhost: {host}\r\nconnection: close\r\n\r\n")
    }

    #[tokio::test]
    async fn a_request_for_a_session_host_reaches_its_port_with_the_host_header_kept() {
        let proxy = TestProxy::start().await;
        let (port, head) = recording_upstream().await;
        proxy.route(&feat_x(), port).await;

        let response = proxy
            .send(
                "feat-x.fixture.localhost",
                &get("feat-x.fixture.localhost:7443", "/cart?page=2"),
            )
            .await;

        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        assert!(response.ends_with("ok"), "{response}");
        let head = head.await.unwrap();
        assert!(head.starts_with("get /cart?page=2 http/1.1\r\n"), "{head}");
        assert!(
            head.contains("\r\nhost: feat-x.fixture.localhost:7443\r\n"),
            "{head}"
        );
    }

    #[tokio::test]
    async fn requests_reaching_the_app_say_who_asked_for_what_over_https() {
        let proxy = TestProxy::start().await;
        let (port, head) = recording_upstream().await;
        proxy.route(&feat_x(), port).await;

        proxy
            .send(
                "feat-x.fixture.localhost",
                &get("feat-x.fixture.localhost:7443", "/"),
            )
            .await;

        let head = head.await.unwrap();
        assert!(
            head.contains("\r\nx-forwarded-for: 127.0.0.1\r\n"),
            "{head}"
        );
        assert!(head.contains("\r\nx-forwarded-proto: https\r\n"), "{head}");
        assert!(
            head.contains("\r\nx-forwarded-host: feat-x.fixture.localhost:7443\r\n"),
            "{head}"
        );
    }

    #[tokio::test]
    async fn each_session_host_is_served_its_own_certificate() {
        let proxy = TestProxy::start().await;
        let (x_port, _x) = recording_upstream().await;
        let (y_port, _y) = recording_upstream().await;
        proxy.route(&feat_x(), x_port).await;
        proxy.route(&session_host("feat-y"), y_port).await;

        // The client checks that the certificate names the host it asked for.
        for host in ["feat-x.fixture.localhost", "feat-y.fixture.localhost"] {
            let response = proxy.send(host, &get(host, "/")).await;
            assert!(
                response.starts_with("HTTP/1.1 200 OK"),
                "{host}: {response}"
            );
        }
    }

    #[tokio::test]
    async fn the_handshake_fails_for_a_host_without_a_certificate() {
        let proxy = TestProxy::start().await;

        let handshake = proxy.connect("nope.fixture.localhost").await;

        assert!(handshake.is_err(), "the handshake succeeded");
    }

    #[tokio::test]
    async fn the_proxy_speaks_http_1_1_even_to_a_client_that_prefers_http_2() {
        let proxy = TestProxy::start().await;
        proxy.certificates.issue(&feat_x()).await.unwrap();
        let tcp = TcpStream::connect(proxy.addr).await.unwrap();

        let stream = proxy
            .client(&[b"h2", b"http/1.1"])
            .connect(
                ServerName::try_from("feat-x.fixture.localhost").unwrap(),
                tcp,
            )
            .await
            .unwrap();

        assert_eq!(stream.get_ref().1.alpn_protocol(), Some(&b"http/1.1"[..]));
    }

    #[tokio::test]
    async fn the_host_matches_without_a_port_and_in_any_case() {
        let proxy = TestProxy::start().await;
        let (port, _head) = recording_upstream().await;
        proxy.route(&feat_x(), port).await;

        let response = proxy
            .send(
                "Feat-X.Fixture.Localhost",
                &get("Feat-X.Fixture.Localhost", "/"),
            )
            .await;

        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    }

    #[tokio::test]
    async fn a_host_without_a_session_gets_not_found() {
        let proxy = TestProxy::start().await;
        proxy.certificates.issue(&feat_x()).await.unwrap();

        let response = proxy
            .send(
                "feat-x.fixture.localhost",
                &get("nope.fixture.localhost:7443", "/"),
            )
            .await;

        assert!(response.starts_with("HTTP/1.1 404"), "{response}");
        assert!(response.contains("nope.fixture.localhost"), "{response}");
    }

    #[tokio::test]
    async fn a_session_whose_app_is_not_listening_gets_bad_gateway() {
        let proxy = TestProxy::start().await;
        let closed_port = {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            listener.local_addr().unwrap().port()
        };
        proxy.route(&feat_x(), closed_port).await;

        let response = proxy
            .send(
                "feat-x.fixture.localhost",
                &get("feat-x.fixture.localhost", "/"),
            )
            .await;

        assert!(response.starts_with("HTTP/1.1 502"), "{response}");
    }

    #[tokio::test]
    async fn a_removed_route_is_no_longer_served() {
        let proxy = TestProxy::start().await;
        let (port, _head) = recording_upstream().await;
        proxy.route(&feat_x(), port).await;

        proxy.routes.remove(feat_x().as_str());
        let response = proxy
            .send(
                "feat-x.fixture.localhost",
                &get("feat-x.fixture.localhost", "/"),
            )
            .await;

        assert!(response.starts_with("HTTP/1.1 404"), "{response}");
    }

    #[tokio::test]
    async fn a_websocket_round_trips_a_message_over_tls() {
        let proxy = TestProxy::start().await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        proxy
            .route(&feat_x(), listener.local_addr().unwrap().port())
            .await;
        let (head_tx, head_rx) = oneshot::channel();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let head = read_head(&mut stream).await;
            head_tx.send(head.to_lowercase()).unwrap();
            stream
                .write_all(
                    b"HTTP/1.1 101 Switching Protocols\r\n\
                      upgrade: websocket\r\nconnection: upgrade\r\n\r\n",
                )
                .await
                .unwrap();
            // Echo whatever arrives after the upgrade.
            let mut buf = [0_u8; 64];
            let n = stream.read(&mut buf).await.unwrap();
            stream.write_all(&buf[..n]).await.unwrap();
        });
        let mut client = proxy.connect("feat-x.fixture.localhost").await.unwrap();

        client
            .write_all(
                b"GET /socket HTTP/1.1\r\nhost: feat-x.fixture.localhost:7443\r\n\
                  connection: upgrade\r\nupgrade: websocket\r\n\
                  sec-websocket-version: 13\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
            )
            .await
            .unwrap();
        let response = read_head(&mut client).await;
        client.write_all(b"ping").await.unwrap();
        let mut echoed = [0_u8; 4];
        client.read_exact(&mut echoed).await.unwrap();

        assert!(response.starts_with("HTTP/1.1 101"), "{response}");
        assert!(
            response.to_lowercase().contains("upgrade: websocket"),
            "{response}"
        );
        assert_eq!(&echoed, b"ping");
        let head = head_rx.await.unwrap();
        assert!(head.contains("\r\nupgrade: websocket\r\n"), "{head}");
        assert!(head.contains("\r\nconnection: upgrade\r\n"), "{head}");
        assert!(head.contains("\r\nx-forwarded-proto: https\r\n"), "{head}");
    }
}
