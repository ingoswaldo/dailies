//! Plain HTTP on loopback (EN-6): sends each request for a session host on to the same path
//! of its HTTPS session URL, so an `http://` link or a URL typed without `https://` still
//! arrives. Hosts without a session get a plain not-found.

use std::convert::Infallible;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use dailies_domain::session_url::https_url;
use hyper::body::Incoming;
use hyper::header::{self, HeaderValue};
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;
use tracing::{debug, warn};

use super::routes::{Routes, host_of};
use super::server::{ProxyBody, requested_authority, text};
use crate::clean_urls::UrlPort;

/// The HTTP listener, bound to its loopback port and ready to [`run`](Self::run).
#[derive(Debug)]
pub(crate) struct Redirect {
    listener: TcpListener,
    addr: SocketAddr,
    routes: Routes,
    /// The port session URLs have now.
    https_port: UrlPort,
}

impl Redirect {
    /// Binds `127.0.0.1:<port>`; port 0 picks a free one. Never another address (NF-7).
    pub(crate) async fn bind(port: u16, routes: Routes, https_port: UrlPort) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        let addr = listener.local_addr()?;
        Ok(Self {
            listener,
            addr,
            routes,
            https_port,
        })
    }

    pub(crate) fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Serves connections until the task running it is aborted.
    pub(crate) async fn run(self) {
        loop {
            let stream = match self.listener.accept().await {
                Ok((stream, _)) => stream,
                Err(error) => {
                    warn!(%error, "the HTTP redirect could not accept a connection");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            let routes = self.routes.clone();
            let https_port = self.https_port.clone();
            tokio::spawn(async move {
                let service = service_fn(move |request| {
                    let response = redirect(&request, &routes, https_port.get());
                    async move { Ok::<_, Infallible>(response) }
                });
                let connection = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service);
                if let Err(error) = connection.await {
                    debug!(%error, "an HTTP redirect connection ended with an error");
                }
            });
        }
    }
}

/// A temporary redirect, so a browser doesn't remember it if the HTTPS port changes.
fn redirect(request: &Request<Incoming>, routes: &Routes, https_port: u16) -> Response<ProxyBody> {
    let Some(authority) = requested_authority(request) else {
        return text(
            StatusCode::BAD_REQUEST,
            "the request names no host\n".to_owned(),
        );
    };
    let host = host_of(&authority);
    if routes.port_for(&authority).is_none() {
        return text(
            StatusCode::NOT_FOUND,
            format!("no Dailies session at {host}\n"),
        );
    }
    let path = request
        .uri()
        .path_and_query()
        .map_or("/", |path| path.as_str());
    let location = format!("{}{path}", https_url(&host, https_port));
    let mut response = text(
        StatusCode::TEMPORARY_REDIRECT,
        format!("the session is at {location}\n"),
    );
    if let Ok(value) = HeaderValue::from_str(&location) {
        response.headers_mut().insert(header::LOCATION, value);
    }
    response
}
