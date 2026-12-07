//! A client of the running host (ADR-0001): every `dailies` command except `serve` calls
//! the host's control endpoint through this. It blocks, so it suits a command line.

use std::error::Error;
use std::io;
use std::net::SocketAddr;
use std::path::Path;

use bytes::Bytes;
use dailies_domain::agent::AgentKey;
use dailies_domain::environment::ProcessName;
use dailies_domain::naming::{NameError, ProjectName, SessionRef};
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
use crate::api::{
    AgentEdit, ApiError, BeforeDelete, KeepChoices, NewAgent, NewPullRequest, ProjectChoices,
    SessionChoices,
};
use crate::host::lock::HostInfo;
use crate::proxy::auth::Token;
use crate::proxy::control::{
    self, CommitRequest, CreateSession, CreateSingleSession, Cut, DiffRequest, DiscardRequest,
    FilesChoice, LogsQuery, OpenInEditor, PreviewSession, ProcessChoice, ProjectRequest, SetApp,
    SetMainCheckoutUrl,
};
use crate::view_models::{
    ActiveSingleView, AddedProjectView, AgentView, BrowserOpenedView, BrowserView, ChangesKindView,
    ChangesView, CommittedView, ConfigView, CutView, DiffView, EditorOpenedView, EditorView,
    EndedView, EnvironmentView, KeepCheckView, KeepOutcomeView, LogsView, LossesView, OverviewView,
    ProjectPreviewView, ProjectView, PullRequestStatusView, PushedView, QuitView,
    RebaseRequestView, SessionPreviewView, SessionView, SettingsView, TrustView,
};

/// `path` made absolute against this process's current directory, not the host's.
fn absolute(path: &Path) -> Result<std::path::PathBuf, ClientError> {
    std::path::absolute(path)
        .map_err(|source| ClientError::io("could not resolve the path", source))
}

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

    /// Adds the git repository at `path` as a project, with `choices`. A relative `path` is
    /// taken from this process's current directory, not the host's.
    pub fn add_project(
        &self,
        path: &Path,
        choices: ProjectChoices,
    ) -> Result<AddedProjectView, ClientError> {
        let body = ProjectRequest {
            path: absolute(path)?,
            choices,
        };
        self.call(Method::POST, control::PROJECTS, Some(&body))
    }

    /// A project preview of the folder at `path` with `choices`. Stores and writes nothing.
    pub fn preview_project(
        &self,
        path: &Path,
        choices: ProjectChoices,
    ) -> Result<ProjectPreviewView, ClientError> {
        let body = ProjectRequest {
            path: absolute(path)?,
            choices,
        };
        self.call(Method::POST, control::PROJECT_PREVIEW, Some(&body))
    }

    /// Sets `project`'s main checkout URL to `url`, or clears it when `url` is `None`.
    pub fn set_main_checkout_url(
        &self,
        project: &str,
        url: Option<&str>,
    ) -> Result<ProjectView, ClientError> {
        let project: ProjectName = project.parse().map_err(invalid_name)?;
        let body = SetMainCheckoutUrl {
            url: url.map(str::to_owned),
        };
        self.call(
            Method::PUT,
            &control::main_checkout_url_path(project.as_str()),
            Some(&body),
        )
    }

    /// Removes `project` from Dailies, leaving its main checkout untouched (PR-6).
    pub fn remove_project(&self, project: &str) -> Result<ProjectView, ClientError> {
        let project: ProjectName = project.parse().map_err(invalid_name)?;
        self.call(
            Method::DELETE,
            &control::project_path(project.as_str()),
            None::<&()>,
        )
    }

    /// Every project with its main checkout and sessions, and the sessions needing input.
    pub fn overview(&self) -> Result<OverviewView, ClientError> {
        self.call(Method::GET, control::OVERVIEW, None::<&()>)
    }

    /// The effective config of `project`, with where each value came from (PR-5).
    pub fn config(&self, project: &str) -> Result<ConfigView, ClientError> {
        let project: ProjectName = project.parse().map_err(invalid_name)?;
        self.call(
            Method::GET,
            &control::config_path(project.as_str()),
            None::<&()>,
        )
    }

    /// Makes the OS trust the certificate authority, or says how to (EN-6).
    pub fn trust(&self) -> Result<TrustView, ClientError> {
        self.call(Method::POST, control::TRUST, None::<&()>)
    }

    /// Stops the OS trusting the certificate authority, or says how to.
    pub fn untrust(&self) -> Result<TrustView, ClientError> {
        self.call(Method::DELETE, control::TRUST, None::<&()>)
    }

    /// What quitting the host stops: each session whose environment has processes up, and
    /// each session whose setup is running.
    pub fn quit_stops(&self) -> Result<QuitView, ClientError> {
        self.call(Method::GET, control::QUIT, None::<&()>)
    }

    /// Every agent definition, built in first, each with where its command was found on
    /// the host's `PATH` (AG-1, AG-3).
    pub fn agents(&self) -> Result<Vec<AgentView>, ClientError> {
        self.call(Method::GET, control::AGENTS, None::<&()>)
    }

    /// Adds a custom agent.
    pub fn add_agent(&self, agent: &NewAgent) -> Result<AgentView, ClientError> {
        self.call(Method::POST, control::AGENTS, Some(agent))
    }

    /// Changes the custom agent `key` names.
    pub fn edit_agent(&self, key: &str, edit: &AgentEdit) -> Result<AgentView, ClientError> {
        self.call(Method::PATCH, &agent_path(key)?, Some(edit))
    }

    /// Removes the custom agent `key` names, and returns it.
    pub fn remove_agent(&self, key: &str) -> Result<AgentView, ClientError> {
        self.call(Method::DELETE, &agent_path(key)?, None::<&()>)
    }

    /// The browser and the editor in use, and the editor First detected opens in now.
    pub fn settings(&self) -> Result<SettingsView, ClientError> {
        self.call(Method::GET, control::SETTINGS, None::<&()>)
    }

    /// Every known browser, with whether it is detected and chosen.
    pub fn browsers(&self) -> Result<Vec<BrowserView>, ClientError> {
        let path = format!("{}/browsers", control::SETTINGS);
        self.call(Method::GET, &path, None::<&()>)
    }

    /// Every known editor, with whether it is detected and chosen.
    pub fn editors(&self) -> Result<Vec<EditorView>, ClientError> {
        let path = format!("{}/editors", control::SETTINGS);
        self.call(Method::GET, &path, None::<&()>)
    }

    /// Sets the browser to the known browser `key` names, or System default for `None`.
    pub fn set_browser(&self, key: Option<&str>) -> Result<SettingsView, ClientError> {
        let path = format!("{}/browser", control::SETTINGS);
        let body = SetApp {
            key: key.map(str::to_owned),
        };
        self.call(Method::PUT, &path, Some(&body))
    }

    /// Sets the editor to the known editor `key` names, or First detected for `None`.
    pub fn set_editor(&self, key: Option<&str>) -> Result<SettingsView, ClientError> {
        let path = format!("{}/editor", control::SETTINGS);
        let body = SetApp {
            key: key.map(str::to_owned),
        };
        self.call(Method::PUT, &path, Some(&body))
    }

    /// Sets the session URL port, which the proxy listens on from the next host start.
    pub fn set_session_url_port(&self, port: u16) -> Result<SettingsView, ClientError> {
        let path = format!("{}/session-url-port", control::SETTINGS);
        self.call(Method::PUT, &path, Some(&control::SetPort { port }))
    }

    /// Sets the port the clean URLs resolver answers on; refused while clean URLs are on.
    pub fn set_resolver_port(&self, port: u16) -> Result<SettingsView, ClientError> {
        let path = format!("{}/resolver-port", control::SETTINGS);
        self.call(Method::PUT, &path, Some(&control::SetPort { port }))
    }

    /// Opens the checkout `target` names in the editor (RV-3): a project's main checkout
    /// (`<project>`) or a session's (`<project>/<slug>`), or `path` inside it.
    pub fn open_in_editor(
        &self,
        target: &str,
        path: Option<&str>,
    ) -> Result<EditorOpenedView, ClientError> {
        let body = OpenInEditor {
            target: target.to_owned(),
            path: path.map(str::to_owned),
        };
        self.call(Method::POST, control::EDITOR, Some(&body))
    }

    /// Creates a worktree session of `project` on `branch`, new or existing, with
    /// `choices`, then starts its agent, if it has one (SE-10). Returns once setup ended.
    pub fn create_session(
        &self,
        project: &str,
        branch: &str,
        choices: &SessionChoices,
    ) -> Result<SessionView, ClientError> {
        let body = CreateSession {
            project: project.to_owned(),
            branch: branch.to_owned(),
            choices: choices.clone(),
        };
        self.call(Method::POST, control::SESSIONS, Some(&body))
    }

    /// A session preview of `project` for `mode` (the project's default when `None`),
    /// `branch` and `choices`. Creates, stores and writes nothing.
    pub fn preview_session(
        &self,
        project: &str,
        mode: Option<&str>,
        branch: &str,
        choices: &SessionChoices,
    ) -> Result<SessionPreviewView, ClientError> {
        let body = PreviewSession {
            project: project.to_owned(),
            mode: mode.map(str::to_owned),
            branch: branch.to_owned(),
            choices: choices.clone(),
        };
        self.call(Method::POST, control::SESSION_PREVIEW, Some(&body))
    }

    /// Creates a single session of `project` (SE-1), whose agent `agent` names starts in the
    /// main checkout with `first_prompt`. Refused while another single session of the
    /// project is active, unless `acknowledge_active` (SE-5).
    pub fn create_single_session(
        &self,
        project: &str,
        agent: &str,
        first_prompt: Option<&str>,
        acknowledge_active: bool,
    ) -> Result<SessionView, ClientError> {
        let body = CreateSingleSession {
            project: project.to_owned(),
            agent: agent.to_owned(),
            prompt: first_prompt.map(str::to_owned),
            acknowledge_active,
        };
        self.call(Method::POST, control::SINGLE_SESSIONS, Some(&body))
    }

    /// The active single sessions of `project` (SE-5).
    pub fn active_single_sessions(
        &self,
        project: &str,
    ) -> Result<Vec<ActiveSingleView>, ClientError> {
        let project: ProjectName = project.parse().map_err(invalid_name)?;
        self.call(
            Method::GET,
            &control::single_sessions_path(project.as_str()),
            None::<&()>,
        )
    }

    /// Ends the single session `reference` (`<project>/<slug>`) names (SE-8).
    pub fn end_session(&self, reference: &str) -> Result<EndedView, ClientError> {
        let path = format!("{}/end", session_path(reference)?);
        self.call(Method::POST, &path, None::<&()>)
    }

    pub fn sessions(&self) -> Result<Vec<SessionView>, ClientError> {
        self.call(Method::GET, control::SESSIONS, None::<&()>)
    }

    /// The session `reference` (`<project>/<slug>`) names.
    pub fn session(&self, reference: &str) -> Result<SessionView, ClientError> {
        let path = session_path(reference)?;
        self.call(Method::GET, &path, None::<&()>)
    }

    /// The exact list of what cutting the session `reference` (`<project>/<slug>`) names
    /// loses (NF-6), for the user to confirm.
    pub fn cut_losses(&self, reference: &str) -> Result<LossesView, ClientError> {
        let path = format!("{}/cut", session_path(reference)?);
        self.call(Method::GET, &path, None::<&()>)
    }

    /// Cuts the session `reference` (`<project>/<slug>`) names (SE-8), after its
    /// `before_delete` hooks unless `before_delete` skips them.
    pub fn cut_session(
        &self,
        reference: &str,
        before_delete: BeforeDelete,
    ) -> Result<CutView, ClientError> {
        let path = format!("{}/cut", session_path(reference)?);
        self.call(Method::POST, &path, Some(&Cut { before_delete }))
    }

    /// The Keep check of the worktree session `reference` (`<project>/<slug>`) names (RV-6).
    pub fn keep_check(&self, reference: &str) -> Result<KeepCheckView, ClientError> {
        let path = format!("{}/keep", session_path(reference)?);
        self.call(Method::GET, &path, None::<&()>)
    }

    /// Keeps the worktree session `reference` (`<project>/<slug>`) names with `choices`
    /// (RV-6): merged, or a conflict that changed nothing.
    pub fn keep_session(
        &self,
        reference: &str,
        choices: &KeepChoices,
    ) -> Result<KeepOutcomeView, ClientError> {
        let path = format!("{}/keep", session_path(reference)?);
        self.call(Method::POST, &path, Some(choices))
    }

    /// The pull request of the worktree session `reference` names (RV-5), read from its
    /// code host now.
    pub fn pull_request(&self, reference: &str) -> Result<PullRequestStatusView, ClientError> {
        let path = format!("{}/pull-request", session_path(reference)?);
        self.call(Method::GET, &path, None::<&()>)
    }

    /// Creates the pull request of the worktree session `reference` names (RV-5).
    pub fn create_pull_request(
        &self,
        reference: &str,
        new: &NewPullRequest,
    ) -> Result<PullRequestStatusView, ClientError> {
        let path = format!("{}/pull-request", session_path(reference)?);
        self.call(Method::POST, &path, Some(new))
    }

    /// Asks the agent of the session `reference` (`<project>/<slug>`) names to rebase onto
    /// its base branch and resolve the conflicts merging it has.
    pub fn ask_agent_to_rebase(&self, reference: &str) -> Result<RebaseRequestView, ClientError> {
        let path = format!("{}/agent/rebase", session_path(reference)?);
        self.call(Method::POST, &path, None::<&()>)
    }

    /// Stops the session `reference` (`<project>/<slug>`) names, keeping everything else
    /// (SE-8).
    pub fn stop_session(&self, reference: &str) -> Result<SessionView, ClientError> {
        let path = format!("{}/stop", session_path(reference)?);
        self.call(Method::POST, &path, None::<&()>)
    }

    /// Starts the session `reference` (`<project>/<slug>`) names again, on the same ports
    /// (SE-8).
    pub fn start_session(&self, reference: &str) -> Result<SessionView, ClientError> {
        let path = format!("{}/start", session_path(reference)?);
        self.call(Method::POST, &path, None::<&()>)
    }

    /// Starts the agent of the session `reference` (`<project>/<slug>`) names (SE-10),
    /// resuming its conversation once it has launched before (AG-7).
    pub fn start_agent(&self, reference: &str) -> Result<SessionView, ClientError> {
        let path = format!("{}/agent/start", session_path(reference)?);
        self.call(Method::POST, &path, None::<&()>)
    }

    /// Starts the agent of the session `reference` (`<project>/<slug>`) names in a new
    /// conversation, which becomes its current one (AG-7).
    pub fn start_new_conversation(&self, reference: &str) -> Result<SessionView, ClientError> {
        let path = format!("{}/agent/new-conversation", session_path(reference)?);
        self.call(Method::POST, &path, None::<&()>)
    }

    /// Stops the agent of the session `reference` (`<project>/<slug>`) names, leaving its
    /// environment running.
    pub fn stop_agent(&self, reference: &str) -> Result<SessionView, ClientError> {
        let path = format!("{}/agent/stop", session_path(reference)?);
        self.call(Method::POST, &path, None::<&()>)
    }

    /// Opens the session `reference` (`<project>/<slug>`) names in the browser (EN-7): a
    /// worktree session's session URL, or a single session's main checkout URL.
    pub fn open_session(&self, reference: &str) -> Result<BrowserOpenedView, ClientError> {
        let path = format!("{}/open", session_path(reference)?);
        self.call(Method::POST, &path, None::<&()>)
    }

    /// Opens the main checkout URL of `project` in the browser (EN-7).
    pub fn open_main_checkout(&self, project: &str) -> Result<BrowserOpenedView, ClientError> {
        let project: ProjectName = project.parse().map_err(invalid_name)?;
        let path = control::open_main_checkout_path(project.as_str());
        self.call(Method::POST, &path, None::<&()>)
    }

    /// Restarts `process` of the session `reference` (`<project>/<slug>`) names, or every
    /// process of it when `process` is `None` (EN-9).
    pub fn restart(
        &self,
        reference: &str,
        process: Option<&str>,
    ) -> Result<SessionView, ClientError> {
        self.process_call(reference, "restart", process)
    }

    /// Stops `process` of the session `reference` (`<project>/<slug>`) names, which stays
    /// down until it is started, or its whole environment when `process` is `None`. Its
    /// agent keeps running.
    pub fn stop_environment(
        &self,
        reference: &str,
        process: Option<&str>,
    ) -> Result<SessionView, ClientError> {
        self.process_call(reference, "environment/stop", process)
    }

    /// Starts `process` of the session `reference` names, or its whole environment when
    /// `process` is `None`, as starting the session does but never its agent.
    pub fn start_environment(
        &self,
        reference: &str,
        process: Option<&str>,
    ) -> Result<SessionView, ClientError> {
        self.process_call(reference, "environment/start", process)
    }

    /// Everything the Environment tab shows of the session `reference` names. Never
    /// logged: it can hold credentials.
    pub fn environment(&self, reference: &str) -> Result<EnvironmentView, ClientError> {
        let path = format!("{}/environment", session_path(reference)?);
        self.call(Method::GET, &path, None::<&()>)
    }

    /// The connection URL of the session database of the session `reference` names. It
    /// holds a password: never print or log it unasked.
    pub fn database_url(&self, reference: &str) -> Result<String, ClientError> {
        let path = format!("{}/database-url", session_path(reference)?);
        self.call(Method::GET, &path, None::<&()>)
    }

    /// `POST …/<action>` with the process to act on.
    fn process_call(
        &self,
        reference: &str,
        action: &str,
        process: Option<&str>,
    ) -> Result<SessionView, ClientError> {
        let path = format!("{}/{action}", session_path(reference)?);
        let body = ProcessChoice {
            process: process.map(process_name).transpose()?,
        };
        self.call(Method::POST, &path, Some(&body))
    }

    /// The logs of `process` of the session `reference` names, or of every process of it
    /// when `process` is `None`, numbered after `after` (EN-9).
    pub fn logs(
        &self,
        reference: &str,
        process: Option<&str>,
        after: Option<u64>,
    ) -> Result<LogsView, ClientError> {
        let process = process.map(process_name).transpose()?;
        let query = LogsQuery { process, after };
        let path = format!("{}/logs{}", session_path(reference)?, query.to_query());
        self.call(Method::GET, &path, None::<&()>)
    }

    /// The `view` of the changes of the session `reference` names (RV-1).
    pub fn changes(
        &self,
        reference: &str,
        view: ChangesKindView,
    ) -> Result<ChangesView, ClientError> {
        let path = format!(
            "{}/changes{}",
            session_path(reference)?,
            control::changes_query(view)
        );
        self.call(Method::GET, &path, None::<&()>)
    }

    /// The diff of `file`, which the `view` of the changes of the session `reference` names
    /// lists.
    pub fn file_diff(
        &self,
        reference: &str,
        view: ChangesKindView,
        file: &str,
    ) -> Result<DiffView, ClientError> {
        let body = DiffRequest {
            view,
            path: file.to_owned(),
        };
        self.changes_call(reference, "diff", &body)
    }

    /// Stages `paths` of the uncommitted changes of the session `reference` names, or all of
    /// them when `None` (RV-2).
    pub fn stage(&self, reference: &str, paths: Option<&[String]>) -> Result<(), ClientError> {
        let body = FilesChoice {
            paths: paths.map(<[String]>::to_vec),
        };
        self.changes_call(reference, "stage", &body)
    }

    /// Takes `paths` of the uncommitted changes of the session `reference` names, or all of
    /// them when `None`, out of the index.
    pub fn unstage(&self, reference: &str, paths: Option<&[String]>) -> Result<(), ClientError> {
        let body = FilesChoice {
            paths: paths.map(<[String]>::to_vec),
        };
        self.changes_call(reference, "unstage", &body)
    }

    /// Returns `paths` of the uncommitted changes of the session `reference` names to
    /// `HEAD`. It can't be undone.
    pub fn discard(&self, reference: &str, paths: &[String]) -> Result<(), ClientError> {
        let body = DiscardRequest {
            paths: paths.to_vec(),
        };
        self.changes_call(reference, "discard", &body)
    }

    /// Commits what is staged in the checkout of the session `reference` names.
    pub fn commit(&self, reference: &str, message: &str) -> Result<CommittedView, ClientError> {
        let body = CommitRequest {
            message: message.to_owned(),
            push: false,
        };
        self.changes_call(reference, "commit", &body)
    }

    /// Pushes the branch of the session `reference` names (RV-8).
    pub fn push(&self, reference: &str) -> Result<PushedView, ClientError> {
        let path = format!("{}/changes/push", session_path(reference)?);
        self.call(Method::POST, &path, None::<&()>)
    }

    /// `POST …/changes/<action>` with `body`.
    fn changes_call<T: DeserializeOwned, B: Serialize>(
        &self,
        reference: &str,
        action: &str,
        body: &B,
    ) -> Result<T, ClientError> {
        let path = format!("{}/changes/{action}", session_path(reference)?);
        self.call(Method::POST, &path, Some(body))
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

/// The path of the agent `key` names, refused before it is sent when Dailies could not
/// have given that key, so it never needs escaping in a URL.
fn agent_path(key: &str) -> Result<String, ClientError> {
    let key: AgentKey = key.parse().map_err(invalid_name)?;
    Ok(control::agent_path(key.as_str()))
}

fn session_path(reference: &str) -> Result<String, ClientError> {
    let reference: SessionRef = reference.parse().map_err(invalid_name)?;
    Ok(control::session_path(
        reference.project.as_str(),
        reference.slug.as_str(),
    ))
}

/// A process name the caller typed, refused before it is sent when Dailies could not have
/// given it, so it never needs escaping in a URL.
fn process_name(name: &str) -> Result<String, ClientError> {
    name.parse::<ProcessName>()
        .map(|name| name.to_string())
        .map_err(|error| ClientError::Api(ApiError::invalid(error.to_string())))
}

/// A name the caller typed that Dailies could not have given, refused before it is sent.
#[expect(
    clippy::needless_pass_by_value,
    reason = "taken by value so it fits map_err"
)]
fn invalid_name(error: NameError) -> ClientError {
    ClientError::Api(ApiError::invalid(error.to_string()))
}

/// Why a call to the host failed.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("no Dailies host is running: open the Dailies app or run `dailies serve`")]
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
