//! A client of the running host (ADR-0001): every `dailies` command except `serve` calls
//! the host's control endpoint through this. It blocks, so it suits a command line.

use std::error::Error;
use std::io;
use std::net::SocketAddr;
use std::path::Path;

use bytes::Bytes;
use dailies_domain::naming::SessionRef;
use http_body_util::{BodyExt, Full};
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request};
use hyper_util::rt::TokioIo;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::net::TcpStream;
use tokio::runtime::Runtime;
use tracing::debug;

use crate::DailiesHome;
use crate::api::ApiError;
use crate::host::lock::HostInfo;
use crate::proxy::auth::Token;
use crate::proxy::control::{self, AddProject, CreateSession};
use crate::view_models::{CutView, ProjectView, SessionView};

/// A connection to the host that runs on a `DAILIES_HOME`.
#[derive(Debug)]
pub struct ControlClient {
    addr: SocketAddr,
    token: Token,
    runtime: Runtime,
}

impl ControlClient {
    /// Finds the host running on `home`. Fails with [`ClientError::NoHost`] when none is.
    pub fn connect(home: &DailiesHome) -> Result<Self, ClientError> {
        let info = HostInfo::read(&home.lock_file())
            .map_err(|source| ClientError::io("could not read the host lock file", source))?
            .ok_or(ClientError::NoHost)?;
        let token = Token::read(&home.token_file())
            .map_err(|source| ClientError::io("could not read the control token", source))?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|source| ClientError::io("could not start the async runtime", source))?;
        Ok(Self {
            addr: info.control,
            token,
            runtime,
        })
    }

    /// Adds the git repository at `path` as a project. A relative `path` is taken from this
    /// process's current directory, not the host's.
    pub fn add_project(&self, path: &Path) -> Result<ProjectView, ClientError> {
        let path = std::path::absolute(path)
            .map_err(|source| ClientError::io("could not resolve the path", source))?;
        self.call(Method::POST, control::PROJECTS, Some(&AddProject { path }))
    }

    /// Creates a worktree session of `project` on the new branch `branch`.
    pub fn create_session(&self, project: &str, branch: &str) -> Result<SessionView, ClientError> {
        let body = CreateSession {
            project: project.to_owned(),
            branch: branch.to_owned(),
        };
        self.call(Method::POST, control::SESSIONS, Some(&body))
    }

    pub fn sessions(&self) -> Result<Vec<SessionView>, ClientError> {
        self.call(Method::GET, control::SESSIONS, None::<&()>)
    }

    /// The session `reference` (`<project>/<slug>`) names.
    pub fn session(&self, reference: &str) -> Result<SessionView, ClientError> {
        let path = session_path(reference)?;
        self.call(Method::GET, &path, None::<&()>)
    }

    /// Cuts the session `reference` (`<project>/<slug>`) names (SE-8).
    pub fn cut_session(&self, reference: &str) -> Result<CutView, ClientError> {
        let path = format!("{}/cut", session_path(reference)?);
        self.call(Method::POST, &path, None::<&()>)
    }

    fn call<T, B>(&self, method: Method, path: &str, body: Option<&B>) -> Result<T, ClientError>
    where
        T: DeserializeOwned,
        B: Serialize,
    {
        let body = match body {
            Some(body) => serde_json::to_vec(body).map_err(ClientError::protocol)?,
            None => Vec::new(),
        };
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, self.addr.to_string())
            .header(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            )
            .header(header::AUTHORIZATION, self.token.bearer())
            .body(Full::new(Bytes::from(body)))
            .map_err(ClientError::protocol)?;
        self.runtime.block_on(async {
            let stream = match TcpStream::connect(self.addr).await {
                Ok(stream) => stream,
                // The lock file outlived a host that crashed.
                Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
                    return Err(ClientError::NoHost);
                }
                Err(source) => {
                    return Err(ClientError::io("could not reach the Dailies host", source));
                }
            };
            let (mut sender, connection) =
                hyper::client::conn::http1::handshake(TokioIo::new(stream))
                    .await
                    .map_err(ClientError::connection)?;
            tokio::spawn(async move {
                if let Err(error) = connection.await {
                    debug!(%error, "the control connection ended with an error");
                }
            });
            let response = sender
                .send_request(request)
                .await
                .map_err(ClientError::connection)?;
            let status = response.status();
            let bytes = response
                .into_body()
                .collect()
                .await
                .map_err(ClientError::connection)?
                .to_bytes();
            if status.is_success() {
                serde_json::from_slice(&bytes).map_err(ClientError::protocol)
            } else {
                let failure: ApiError =
                    serde_json::from_slice(&bytes).map_err(ClientError::protocol)?;
                Err(ClientError::Api(failure))
            }
        })
    }
}

fn session_path(reference: &str) -> Result<String, ClientError> {
    let reference: SessionRef =
        reference
            .parse()
            .map_err(|error: dailies_domain::naming::NameError| {
                ClientError::Api(ApiError::invalid(error.to_string()))
            })?;
    Ok(control::session_path(
        reference.project.as_str(),
        reference.slug.as_str(),
    ))
}

/// Why a call to the host failed.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("no Dailies host is running: run `dailies serve` first")]
    NoHost,
    /// The host carried the call out and it failed.
    #[error(transparent)]
    Api(ApiError),
    #[error("{context}")]
    Io {
        context: &'static str,
        #[source]
        source: io::Error,
    },
    #[error("lost the connection to the Dailies host")]
    Connection(#[source] Box<dyn Error + Send + Sync>),
    #[error("the Dailies host's reply made no sense")]
    Protocol(#[source] Box<dyn Error + Send + Sync>),
}

impl ClientError {
    fn io(context: &'static str, source: io::Error) -> Self {
        Self::Io { context, source }
    }

    fn connection(source: impl Error + Send + Sync + 'static) -> Self {
        Self::Connection(Box::new(source))
    }

    fn protocol(source: impl Error + Send + Sync + 'static) -> Self {
        Self::Protocol(Box::new(source))
    }
}
