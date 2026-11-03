//! The control endpoint (NF-7, NF-10): the core's API as JSON over HTTP on loopback, for
//! the CLI and, later, agent hooks. Every request needs the per-install token. It adds no
//! logic of its own: each route calls one [`Core`] method.

use std::convert::Infallible;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::header::{self, HeaderValue};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tracing::{debug, warn};

use super::auth::Token;
use crate::api::{ApiError, Core, ErrorKind};

/// The largest request body the endpoint reads.
const MAX_BODY_BYTES: usize = 64 * 1024;

/// `POST /v1/projects` adds a project.
pub(crate) const PROJECTS: &str = "/v1/projects";

/// `GET` shows a project's effective config.
pub(crate) fn config_path(project: &str) -> String {
    format!("{PROJECTS}/{project}/config")
}
/// `POST /v1/trust` trusts the certificate authority; `DELETE` stops trusting it.
pub(crate) const TRUST: &str = "/v1/trust";

/// `GET /v1/sessions` lists sessions; `POST` creates one.
pub(crate) const SESSIONS: &str = "/v1/sessions";

/// `GET` shows one session; `POST …/cut` cuts it; `POST …/open` opens its URL in the
/// browser.
pub(crate) fn session_path(project: &str, slug: &str) -> String {
    format!("{SESSIONS}/{project}/{slug}")
}

/// The body of `POST /v1/projects`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct AddProject {
    pub(crate) path: PathBuf,
}

/// The body of `POST /v1/sessions`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct CreateSession {
    pub(crate) project: String,
    pub(crate) branch: String,
}

/// The control endpoint, bound to its loopback port and ready to [`run`](Self::run).
#[derive(Debug)]
pub(crate) struct ControlServer {
    listener: TcpListener,
    addr: SocketAddr,
    token: Token,
    core: Arc<Core>,
}

impl ControlServer {
    /// Binds a free port on 127.0.0.1, never another address (NF-7).
    pub(crate) async fn bind(token: Token, core: Arc<Core>) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?;
        Ok(Self {
            listener,
            addr,
            token,
            core,
        })
    }

    pub(crate) fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Serves connections until the task running it is aborted.
    pub(crate) async fn run(self) {
        let token = Arc::new(self.token);
        loop {
            let stream = match self.listener.accept().await {
                Ok((stream, _)) => stream,
                Err(error) => {
                    warn!(%error, "the control endpoint could not accept a connection");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            let token = Arc::clone(&token);
            let core = Arc::clone(&self.core);
            tokio::spawn(async move {
                let service = service_fn(move |request| {
                    let token = Arc::clone(&token);
                    let core = Arc::clone(&core);
                    async move { Ok::<_, Infallible>(handle(request, &token, &core).await) }
                });
                let connection = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service);
                if let Err(error) = connection.await {
                    debug!(%error, "a control connection ended with an error");
                }
            });
        }
    }
}

async fn handle(request: Request<Incoming>, token: &Token, core: &Core) -> Response<Full<Bytes>> {
    if !token.is_presented_in(request.headers()) {
        return error(&ApiError::new(
            ErrorKind::Unauthorized,
            "the control token is missing or wrong",
        ));
    }
    let (parts, body) = request.into_parts();
    let path = parts.uri.path().to_owned();
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match (&parts.method, segments.as_slice()) {
        (&Method::POST, ["v1", "projects"]) => match read_json::<AddProject>(body).await {
            Ok(add) => reply(StatusCode::CREATED, core.add_project(&add.path).await),
            Err(failure) => error(&failure),
        },
        (&Method::GET, ["v1", "projects", project, "config"]) => {
            reply(StatusCode::OK, core.config(project).await)
        }
        (&Method::POST, ["v1", "trust"]) => reply(StatusCode::OK, core.trust().await),
        (&Method::DELETE, ["v1", "trust"]) => reply(StatusCode::OK, core.untrust().await),
        (&Method::GET, ["v1", "sessions"]) => reply(StatusCode::OK, core.sessions().await),
        (&Method::POST, ["v1", "sessions"]) => match read_json::<CreateSession>(body).await {
            Ok(create) => reply(
                StatusCode::CREATED,
                core.create_session(&create.project, &create.branch).await,
            ),
            Err(failure) => error(&failure),
        },
        (&Method::GET, ["v1", "sessions", project, slug]) => reply(
            StatusCode::OK,
            core.session(&format!("{project}/{slug}")).await,
        ),
        (&Method::POST, ["v1", "sessions", project, slug, "cut"]) => reply(
            StatusCode::OK,
            core.cut_session(&format!("{project}/{slug}")).await,
        ),
        (&Method::POST, ["v1", "sessions", project, slug, "open"]) => reply(
            StatusCode::OK,
            core.open_session(&format!("{project}/{slug}")).await,
        ),
        _ => error(&ApiError::not_found(format!(
            "the control endpoint has no {} {path}",
            parts.method
        ))),
    }
}

async fn read_json<T: DeserializeOwned>(body: Incoming) -> Result<T, ApiError> {
    let bytes = Limited::new(body, MAX_BODY_BYTES)
        .collect()
        .await
        .map_err(|failure| ApiError::invalid(format!("could not read the request: {failure}")))?
        .to_bytes();
    serde_json::from_slice(&bytes)
        .map_err(|failure| ApiError::invalid(format!("the request is not valid: {failure}")))
}

fn reply<T: Serialize>(status: StatusCode, result: Result<T, ApiError>) -> Response<Full<Bytes>> {
    match result {
        Ok(value) => match serde_json::to_vec(&value) {
            Ok(json) => json_response(status, json),
            Err(failure) => error(&ApiError::new(
                ErrorKind::Failed,
                format!("could not encode the reply: {failure}"),
            )),
        },
        Err(failure) => error(&failure),
    }
}

fn error(failure: &ApiError) -> Response<Full<Bytes>> {
    let status = match failure.kind {
        ErrorKind::NotFound => StatusCode::NOT_FOUND,
        ErrorKind::Conflict => StatusCode::CONFLICT,
        ErrorKind::Invalid => StatusCode::UNPROCESSABLE_ENTITY,
        ErrorKind::Unauthorized => StatusCode::UNAUTHORIZED,
        ErrorKind::Failed => StatusCode::INTERNAL_SERVER_ERROR,
    };
    let json = serde_json::to_vec(failure).unwrap_or_else(|_| failure.message.clone().into_bytes());
    json_response(status, json)
}

fn json_response(status: StatusCode, json: Vec<u8>) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(json)));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}
