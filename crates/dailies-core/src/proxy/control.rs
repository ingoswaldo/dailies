//! The control endpoint (NF-7, NF-10): the core's API as JSON over HTTP on loopback, for
//! the CLI and agent hooks. Every request needs the per-install token, except on a
//! session's hook route, which takes only the hook token of that session's running agent
//! (AG-5). It adds no logic of its own: each route calls one [`Core`] method, and the hook
//! route one more to check its token before it reads the body.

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

use super::auth::{self, Token};
use crate::api::{
    AgentEdit, ApiError, BeforeDelete, Core, ErrorKind, KeepChoices, NewAgent, NewPullRequest,
    ProjectChoices, SessionChoices,
};
use crate::view_models::{ChangesKindView, UnknownChangesKind};

/// The largest request body the endpoint reads, except on the hook route.
const MAX_BODY_BYTES: usize = 64 * 1024;

/// The largest body the hook route reads: Claude Code's tool events carry whole tool
/// inputs and outputs. A larger one is ignored.
const MAX_HOOK_BODY_BYTES: usize = 8 * 1024 * 1024;

/// `POST /v1/projects` adds a project.
pub(crate) const PROJECTS: &str = "/v1/projects";

/// `POST /v1/projects/preview` previews adding one.
pub(crate) const PROJECT_PREVIEW: &str = "/v1/projects/preview";

/// `GET` shows a project's effective config.
pub(crate) fn config_path(project: &str) -> String {
    format!("{PROJECTS}/{project}/config")
}

/// `GET` lists a project's active single sessions (SE-5).
pub(crate) fn single_sessions_path(project: &str) -> String {
    format!("{PROJECTS}/{project}/single-sessions")
}

/// `DELETE` removes a project from Dailies.
pub(crate) fn project_path(project: &str) -> String {
    format!("{PROJECTS}/{project}")
}

/// `PUT` sets or clears a project's main checkout URL.
pub(crate) fn main_checkout_url_path(project: &str) -> String {
    format!("{PROJECTS}/{project}/url")
}

/// `POST` opens a project's main checkout URL in the browser.
pub(crate) fn open_main_checkout_path(project: &str) -> String {
    format!("{PROJECTS}/{project}/open")
}

/// `GET /v1/overview` shows every project with its main checkout and sessions, and the
/// sessions needing input.
pub(crate) const OVERVIEW: &str = "/v1/overview";
/// `POST /v1/trust` trusts the certificate authority; `DELETE` stops trusting it.
pub(crate) const TRUST: &str = "/v1/trust";

/// `GET /v1/quit` lists what quitting the host stops.
pub(crate) const QUIT: &str = "/v1/quit";

/// `GET /v1/agents` lists agent definitions; `POST` adds a custom one.
pub(crate) const AGENTS: &str = "/v1/agents";

/// `PATCH` edits one custom agent; `DELETE` removes it.
pub(crate) fn agent_path(key: &str) -> String {
    format!("{AGENTS}/{key}")
}

/// `GET /v1/settings` shows the settings; `GET …/browsers` and `…/editors` list the known
/// browsers and editors; `PUT …/browser`, `…/editor`, `…/session-url-port` and
/// `…/resolver-port` change one.
/// Clean URLs have no route here: only the app can set them up.
pub(crate) const SETTINGS: &str = "/v1/settings";

/// `POST /v1/editor` opens a checkout, or a path inside it, in the editor.
pub(crate) const EDITOR: &str = "/v1/editor";

/// The body of `PUT /v1/settings/browser` and `…/editor`: a known app's key, or `None` for
/// the default.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SetApp {
    pub(crate) key: Option<String>,
}

/// The body of `PUT /v1/settings/session-url-port` and `…/resolver-port`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SetPort {
    pub(crate) port: u16,
}

/// The body of `POST /v1/editor`: `<project>` or `<project>/<slug>`, and a path inside its
/// checkout.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct OpenInEditor {
    pub(crate) target: String,
    pub(crate) path: Option<String>,
}

/// `GET /v1/sessions` lists sessions; `POST` creates one.
pub(crate) const SESSIONS: &str = "/v1/sessions";

/// `POST /v1/sessions/preview` previews creating one.
pub(crate) const SESSION_PREVIEW: &str = "/v1/sessions/preview";

/// `POST /v1/single-sessions` creates a single session.
pub(crate) const SINGLE_SESSIONS: &str = "/v1/single-sessions";

/// `GET` shows one session; `GET …/cut` lists what cutting it loses and `POST …/cut` cuts
/// it; `GET …/keep` reads its Keep check, `POST …/keep` keeps it and `POST …/agent/rebase`
/// asks its agent to rebase; `POST …/stop` stops it and `POST …/start`
/// starts it again; `POST …/open` opens its URL in the browser; `POST …/restart` restarts
/// its processes; `POST …/environment/stop` and `…/environment/start` stop and start its
/// environment or one process, leaving its agent alone; `GET …/logs` reads their logs;
/// `GET …/environment` shows its environment and `GET …/database-url` its session
/// database's connection URL; `POST …/end` ends a single session; `GET …/changes` shows its
/// changes, `POST …/changes/diff` one file's diff, `POST …/changes/stage`, `…/unstage`,
/// `…/discard` and `…/commit` act on its uncommitted changes, and `POST …/changes/push`
/// pushes its branch; `GET …/pull-request` reads its pull request from the code host and
/// `POST …/pull-request` creates one.
pub(crate) fn session_path(project: &str, slug: &str) -> String {
    format!("{SESSIONS}/{project}/{slug}")
}

/// The URL of the hook route of the session `project`/`slug` on the control endpoint at
/// `addr`: `POST` takes a Claude Code hook event's JSON input from the session's agent.
pub(crate) fn hook_url(addr: SocketAddr, project: &str, slug: &str) -> String {
    format!("http://{addr}{}/agent/hook", session_path(project, slug))
}

/// The body of `POST /v1/projects` and `POST /v1/projects/preview`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ProjectRequest {
    pub(crate) path: PathBuf,
    #[serde(flatten)]
    pub(crate) choices: ProjectChoices,
}

/// The body of `PUT …/url`: the main checkout URL, or `None` to clear it.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SetMainCheckoutUrl {
    pub(crate) url: Option<String>,
}

/// The body of `POST /v1/sessions`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct CreateSession {
    pub(crate) project: String,
    pub(crate) branch: String,
    #[serde(flatten)]
    pub(crate) choices: SessionChoices,
}

/// The body of `POST /v1/sessions/preview`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct PreviewSession {
    pub(crate) project: String,
    /// `worktree` or `single`; the project's default mode when `None`.
    #[serde(default)]
    pub(crate) mode: Option<String>,
    /// The branch typed so far, if any.
    #[serde(default)]
    pub(crate) branch: String,
    #[serde(flatten)]
    pub(crate) choices: SessionChoices,
}

/// The body of `POST /v1/single-sessions`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct CreateSingleSession {
    pub(crate) project: String,
    /// The key of the session's agent.
    pub(crate) agent: String,
    /// The agent's first prompt.
    #[serde(default)]
    pub(crate) prompt: Option<String>,
    /// The caller knows about the project's active single sessions, and starts another
    /// one all the same.
    #[serde(default)]
    pub(crate) acknowledge_active: bool,
}

/// The body of `POST …/cut`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Cut {
    pub(crate) before_delete: BeforeDelete,
}

/// The body of `POST …/restart`, `POST …/environment/stop` and `POST …/environment/start`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ProcessChoice {
    /// The process to act on; every process, or the whole environment, when `None`.
    pub(crate) process: Option<String>,
}

/// The query of `GET …/changes`: `?view=uncommitted` or `?view=branch`, uncommitted when
/// it is left out.
pub(crate) fn changes_query(view: ChangesKindView) -> String {
    format!("?view={}", view.as_str())
}

fn parse_changes_query(query: Option<&str>) -> Result<ChangesKindView, ApiError> {
    let mut view = ChangesKindView::Uncommitted;
    for pair in query
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
    {
        match pair.split_once('=') {
            Some(("view", text)) => {
                view = text
                    .parse()
                    .map_err(|error: UnknownChangesKind| ApiError::invalid(error.to_string()))?;
            }
            _ => return Err(ApiError::invalid(format!("unknown query `{pair}`"))),
        }
    }
    Ok(view)
}

/// The body of `POST …/changes/diff`: a file one view lists. Paths go in the body, so they
/// never need escaping in a URL.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct DiffRequest {
    pub(crate) view: ChangesKindView,
    pub(crate) path: String,
}

/// The body of `POST …/changes/stage` and `…/unstage`: the files, or every one when `None`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct FilesChoice {
    #[serde(default)]
    pub(crate) paths: Option<Vec<String>>,
}

/// The body of `POST …/changes/discard`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct DiscardRequest {
    pub(crate) paths: Vec<String>,
}

/// The body of `POST …/changes/commit`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct CommitRequest {
    pub(crate) message: String,
    /// Commit & push: push the branch once the commit went in.
    #[serde(default)]
    pub(crate) push: bool,
}

/// The query of `GET …/logs`: `?process=<name>&after=<number>`, both optional. Process names
/// and numbers hold nothing a URL has to escape.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct LogsQuery {
    pub(crate) process: Option<String>,
    pub(crate) after: Option<u64>,
}

impl LogsQuery {
    pub(crate) fn to_query(&self) -> String {
        let mut pairs = Vec::new();
        if let Some(process) = &self.process {
            pairs.push(format!("process={process}"));
        }
        if let Some(after) = self.after {
            pairs.push(format!("after={after}"));
        }
        if pairs.is_empty() {
            String::new()
        } else {
            format!("?{}", pairs.join("&"))
        }
    }

    fn parse(query: Option<&str>) -> Result<Self, ApiError> {
        let mut parsed = Self::default();
        for pair in query
            .unwrap_or_default()
            .split('&')
            .filter(|pair| !pair.is_empty())
        {
            match pair.split_once('=') {
                Some(("process", process)) => parsed.process = Some(process.to_owned()),
                Some(("after", after)) => {
                    parsed.after = Some(after.parse().map_err(|_| {
                        ApiError::invalid(format!("`{after}` is not a log line number"))
                    })?);
                }
                _ => return Err(ApiError::invalid(format!("unknown query `{pair}`"))),
            }
        }
        Ok(parsed)
    }
}

/// The control endpoint, bound to its loopback port and ready to [`run`](Self::run).
#[derive(Debug)]
pub(crate) struct ControlServer {
    listener: TcpListener,
    addr: SocketAddr,
    token: Token,
}

impl ControlServer {
    /// Binds a free port on 127.0.0.1, never another address (NF-7).
    pub(crate) async fn bind(token: Token) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?;
        Ok(Self {
            listener,
            addr,
            token,
        })
    }

    pub(crate) fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Serves `core` until the task running it is aborted.
    pub(crate) async fn run(self, core: Arc<Core>) {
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
            let core = Arc::clone(&core);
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
    if let Some(reference) = hook_route(&request) {
        return agent_hook(request, &reference, core).await;
    }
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
        (method, ["v1", "projects", rest @ ..]) => projects(method, rest, body, core).await,
        (&Method::GET, ["v1", "overview"]) => reply(StatusCode::OK, core.overview().await),
        (&Method::POST, ["v1", "trust"]) => reply(StatusCode::OK, core.trust().await),
        (&Method::DELETE, ["v1", "trust"]) => reply(StatusCode::OK, core.untrust().await),
        (&Method::GET, ["v1", "quit"]) => reply(StatusCode::OK, core.quit_stops().await),
        (method, ["v1", "agents", key @ ..]) if key.len() <= 1 => {
            agents(method, key.first().copied(), body, core).await
        }
        (method, ["v1", "settings", rest @ ..]) => settings(method, rest, body, core).await,
        (&Method::POST, ["v1", "editor"]) => open_in_editor(body, core).await,
        (&Method::GET, ["v1", "sessions"]) => reply(StatusCode::OK, core.sessions().await),
        (&Method::POST, ["v1", "sessions"]) => create_session(body, core).await,
        (&Method::POST, ["v1", "sessions", "preview"]) => preview_session(body, core).await,
        (&Method::POST, ["v1", "single-sessions"]) => create_single_session(body, core).await,
        (&Method::POST, ["v1", "sessions", project, slug, "end"]) => reply(
            StatusCode::OK,
            core.end_session(&format!("{project}/{slug}")).await,
        ),
        (&Method::GET, ["v1", "sessions", project, slug]) => reply(
            StatusCode::OK,
            core.session(&format!("{project}/{slug}")).await,
        ),
        (method, ["v1", "sessions", project, slug, outcome @ ("cut" | "keep")]) => {
            session_outcome(method, outcome, &format!("{project}/{slug}"), body, core).await
        }
        (&Method::POST, ["v1", "sessions", project, slug, "agent", "rebase"]) => reply(
            StatusCode::OK,
            core.ask_agent_to_rebase(&format!("{project}/{slug}")).await,
        ),
        (&Method::GET, ["v1", "sessions", project, slug, "environment"]) => reply(
            StatusCode::OK,
            core.environment(&format!("{project}/{slug}")).await,
        ),
        (&Method::GET, ["v1", "sessions", project, slug, "database-url"]) => reply(
            StatusCode::OK,
            core.database_url(&format!("{project}/{slug}")).await,
        ),
        (&Method::GET, ["v1", "sessions", project, slug, "changes"]) => {
            match parse_changes_query(parts.uri.query()) {
                Ok(view) => reply(
                    StatusCode::OK,
                    core.changes(&format!("{project}/{slug}"), view).await,
                ),
                Err(failure) => error(&failure),
            }
        }
        (method, ["v1", "sessions", project, slug, "pull-request"]) => {
            pull_request(method, &format!("{project}/{slug}"), body, core).await
        }
        (&Method::POST, ["v1", "sessions", project, slug, "changes", action]) => {
            changes_action(action, &format!("{project}/{slug}"), body, core).await
        }
        (&Method::POST, ["v1", "sessions", project, slug, action @ ..]) => {
            session_action(action, &format!("{project}/{slug}"), body, core).await
        }
        (&Method::GET, ["v1", "sessions", project, slug, "logs"]) => {
            match LogsQuery::parse(parts.uri.query()) {
                Ok(query) => reply(
                    StatusCode::OK,
                    core.logs(
                        &format!("{project}/{slug}"),
                        query.process.as_deref(),
                        query.after,
                    )
                    .await,
                ),
                Err(failure) => error(&failure),
            }
        }
        _ => error(&ApiError::not_found(format!(
            "the control endpoint has no {} {path}",
            parts.method
        ))),
    }
}

/// `GET …/cut` and `…/keep` read what cutting or keeping the session `reference` does, and
/// `POST` does it.
async fn session_outcome(
    method: &Method,
    outcome: &str,
    reference: &str,
    body: Incoming,
    core: &Core,
) -> Response<Full<Bytes>> {
    match (method, outcome) {
        (&Method::GET, "cut") => reply(StatusCode::OK, core.cut_losses(reference).await),
        (&Method::GET, "keep") => reply(StatusCode::OK, core.keep_check(reference).await),
        (&Method::POST, "cut") => match read_json::<Cut>(body).await {
            Ok(cut) => reply(
                StatusCode::OK,
                core.cut_session(reference, cut.before_delete).await,
            ),
            Err(failure) => error(&failure),
        },
        (&Method::POST, "keep") => match read_json::<KeepChoices>(body).await {
            Ok(choices) => reply(StatusCode::OK, core.keep_session(reference, &choices).await),
            Err(failure) => error(&failure),
        },
        _ => error(&ApiError::not_found(format!(
            "the control endpoint has no {method} {outcome} for {reference}"
        ))),
    }
}

/// `POST /v1/editor`.
async fn open_in_editor(body: Incoming, core: &Core) -> Response<Full<Bytes>> {
    match read_json::<OpenInEditor>(body).await {
        Ok(open) => reply(
            StatusCode::OK,
            core.open_in_editor(&open.target, open.path.as_deref())
                .await,
        ),
        Err(failure) => error(&failure),
    }
}

/// `POST /v1/sessions`.
async fn create_session(body: Incoming, core: &Core) -> Response<Full<Bytes>> {
    match read_json::<CreateSession>(body).await {
        Ok(create) => reply(
            StatusCode::CREATED,
            core.create_session(&create.project, &create.branch, &create.choices)
                .await,
        ),
        Err(failure) => error(&failure),
    }
}

/// `POST /v1/sessions/preview`.
async fn preview_session(body: Incoming, core: &Core) -> Response<Full<Bytes>> {
    match read_json::<PreviewSession>(body).await {
        Ok(preview) => reply(
            StatusCode::OK,
            core.preview_session(
                &preview.project,
                preview.mode.as_deref(),
                &preview.branch,
                &preview.choices,
            )
            .await,
        ),
        Err(failure) => error(&failure),
    }
}

/// `POST /v1/single-sessions`.
async fn create_single_session(body: Incoming, core: &Core) -> Response<Full<Bytes>> {
    match read_json::<CreateSingleSession>(body).await {
        Ok(create) => reply(
            StatusCode::CREATED,
            core.create_single_session(
                &create.project,
                &create.agent,
                create.prompt.as_deref(),
                create.acknowledge_active,
            )
            .await,
        ),
        Err(failure) => error(&failure),
    }
}

/// `POST …/restart`, `POST …/environment/stop` and `POST …/environment/start`, which take
/// the process to act on.
async fn process_action(
    action: ProcessAction,
    reference: &str,
    body: Incoming,
    core: &Core,
) -> Response<Full<Bytes>> {
    let choice = match read_json::<ProcessChoice>(body).await {
        Ok(choice) => choice,
        Err(failure) => return error(&failure),
    };
    let process = choice.process.as_deref();
    let result = match action {
        ProcessAction::Restart => core.restart(reference, process).await,
        ProcessAction::Stop => core.stop_environment(reference, process).await,
        ProcessAction::Start => core.start_environment(reference, process).await,
    };
    reply(StatusCode::OK, result)
}

/// What [`process_action`] does.
#[derive(Debug, Clone, Copy)]
enum ProcessAction {
    Restart,
    Stop,
    Start,
}

/// `POST /v1/sessions/<project>/<slug>/<action…>`: the actions on a session that take no
/// body, and those that take the process to act on.
async fn session_action(
    action: &[&str],
    reference: &str,
    body: Incoming,
    core: &Core,
) -> Response<Full<Bytes>> {
    let process_action_of = match action {
        ["restart"] => Some(ProcessAction::Restart),
        ["environment", "stop"] => Some(ProcessAction::Stop),
        ["environment", "start"] => Some(ProcessAction::Start),
        _ => None,
    };
    if let Some(process_action_of) = process_action_of {
        return process_action(process_action_of, reference, body, core).await;
    }
    if action == ["open"] {
        return reply(StatusCode::OK, core.open_session(reference).await);
    }
    let result = match action {
        ["stop"] => core.stop_session(reference).await,
        ["start"] => core.start_session(reference).await,
        ["agent", "start"] => core.start_agent(reference).await,
        ["agent", "new-conversation"] => core.start_new_conversation(reference).await,
        ["agent", "stop"] => core.stop_agent(reference).await,
        _ => Err(ApiError::not_found(format!(
            "the control endpoint has no POST {SESSIONS}/{reference}/{}",
            action.join("/")
        ))),
    };
    reply(StatusCode::OK, result)
}

/// `GET /v1/sessions/<project>/<slug>/pull-request` reads the session's pull request from
/// its code host; `POST` creates one.
async fn pull_request(
    method: &Method,
    reference: &str,
    body: Incoming,
    core: &Core,
) -> Response<Full<Bytes>> {
    match *method {
        Method::GET => reply(StatusCode::OK, core.pull_request(reference).await),
        Method::POST => match read_json::<NewPullRequest>(body).await {
            Ok(new) => reply(
                StatusCode::OK,
                core.create_pull_request(reference, &new).await,
            ),
            Err(failure) => error(&failure),
        },
        _ => error(&ApiError::not_found(format!(
            "the control endpoint has no {method} {SESSIONS}/{reference}/pull-request"
        ))),
    }
}

/// `POST /v1/sessions/<project>/<slug>/changes/<action>`: a file's diff, the actions on
/// uncommitted changes, and pushing the branch.
async fn changes_action(
    action: &str,
    reference: &str,
    body: Incoming,
    core: &Core,
) -> Response<Full<Bytes>> {
    match action {
        "diff" => match read_json::<DiffRequest>(body).await {
            Ok(diff) => reply(
                StatusCode::OK,
                core.file_diff(reference, diff.view, &diff.path).await,
            ),
            Err(failure) => error(&failure),
        },
        "stage" | "unstage" => match read_json::<FilesChoice>(body).await {
            Ok(choice) => {
                let paths = choice.paths.as_deref();
                let result = if action == "stage" {
                    core.stage(reference, paths).await
                } else {
                    core.unstage(reference, paths).await
                };
                reply(StatusCode::OK, result)
            }
            Err(failure) => error(&failure),
        },
        "discard" => match read_json::<DiscardRequest>(body).await {
            Ok(discard) => reply(
                StatusCode::OK,
                core.discard(reference, &discard.paths).await,
            ),
            Err(failure) => error(&failure),
        },
        "commit" => match read_json::<CommitRequest>(body).await {
            Ok(commit) if commit.push => reply(
                StatusCode::OK,
                core.commit_and_push(reference, &commit.message).await,
            ),
            Ok(commit) => reply(
                StatusCode::OK,
                core.commit(reference, &commit.message).await,
            ),
            Err(failure) => error(&failure),
        },
        "push" => reply(StatusCode::OK, core.push(reference).await),
        _ => error(&ApiError::not_found(format!(
            "the control endpoint has no POST {SESSIONS}/{reference}/changes/{action}"
        ))),
    }
}

/// The session `<project>/<slug>` when `request` is `POST …/<project>/<slug>/agent/hook`.
fn hook_route(request: &Request<Incoming>) -> Option<String> {
    if request.method() != Method::POST {
        return None;
    }
    let segments: Vec<&str> = request
        .uri()
        .path()
        .trim_start_matches('/')
        .split('/')
        .collect();
    match segments.as_slice() {
        ["v1", "sessions", project, slug, "agent", "hook"] => Some(format!("{project}/{slug}")),
        _ => None,
    }
}

/// `POST /v1/sessions/<project>/<slug>/agent/hook`: a hook event from the session's agent.
/// Only its hook token gets in. Once in, the reply is always a 200 with an empty body, so
/// the agent never sees a decision or an error: input that can't be read changes nothing.
async fn agent_hook(
    request: Request<Incoming>,
    reference: &str,
    core: &Core,
) -> Response<Full<Bytes>> {
    let presented = auth::presented_in(request.headers()).unwrap_or_default();
    let launch = match core.hook_launch(reference, presented) {
        Ok(launch) => launch,
        Err(failure) => return error(&failure),
    };
    match Limited::new(request.into_body(), MAX_HOOK_BODY_BYTES)
        .collect()
        .await
    {
        Ok(body) => core.report_agent_hook(launch, &body.to_bytes()).await,
        Err(failure) => debug!(%failure, "could not read an agent hook's input; ignoring it"),
    }
    Response::new(Full::new(Bytes::new()))
}

/// `/v1/projects` and what is under it.
async fn projects(
    method: &Method,
    rest: &[&str],
    body: Incoming,
    core: &Core,
) -> Response<Full<Bytes>> {
    match (method, rest) {
        (&Method::POST, []) => match read_json::<ProjectRequest>(body).await {
            Ok(add) => reply(
                StatusCode::CREATED,
                core.add_project(&add.path, add.choices).await,
            ),
            Err(failure) => error(&failure),
        },
        (&Method::POST, ["preview"]) => match read_json::<ProjectRequest>(body).await {
            Ok(add) => reply(
                StatusCode::OK,
                core.preview_project(&add.path, &add.choices).await,
            ),
            Err(failure) => error(&failure),
        },
        (&Method::PUT, [project, "url"]) => match read_json::<SetMainCheckoutUrl>(body).await {
            Ok(set) => reply(
                StatusCode::OK,
                core.set_main_checkout_url(project, set.url.as_deref())
                    .await,
            ),
            Err(failure) => error(&failure),
        },
        (&Method::DELETE, [project]) => reply(StatusCode::OK, core.remove_project(project).await),
        (&Method::POST, [project, "open"]) => {
            reply(StatusCode::OK, core.open_main_checkout(project).await)
        }
        (&Method::GET, [project, "config"]) => reply(StatusCode::OK, core.config(project).await),
        (&Method::GET, [project, "single-sessions"]) => {
            reply(StatusCode::OK, core.active_single_sessions(project).await)
        }
        _ => error(&ApiError::not_found(format!(
            "the control endpoint has no {method} {PROJECTS}/{}",
            rest.join("/")
        ))),
    }
}

/// `/v1/settings` and what is under it.
async fn settings(
    method: &Method,
    rest: &[&str],
    body: Incoming,
    core: &Core,
) -> Response<Full<Bytes>> {
    match (method, rest) {
        (&Method::GET, []) => reply(StatusCode::OK, core.settings().await),
        (&Method::GET, ["browsers"]) => reply(StatusCode::OK, core.browsers().await),
        (&Method::GET, ["editors"]) => reply(StatusCode::OK, core.editors().await),
        (&Method::PUT, ["browser"]) => match read_json::<SetApp>(body).await {
            Ok(set) => reply(StatusCode::OK, core.set_browser(set.key.as_deref()).await),
            Err(failure) => error(&failure),
        },
        (&Method::PUT, ["editor"]) => match read_json::<SetApp>(body).await {
            Ok(set) => reply(StatusCode::OK, core.set_editor(set.key.as_deref()).await),
            Err(failure) => error(&failure),
        },
        (&Method::PUT, ["session-url-port"]) => match read_json::<SetPort>(body).await {
            Ok(set) => reply(StatusCode::OK, core.set_session_url_port(set.port).await),
            Err(failure) => error(&failure),
        },
        (&Method::PUT, ["resolver-port"]) => match read_json::<SetPort>(body).await {
            Ok(set) => reply(StatusCode::OK, core.set_resolver_port(set.port).await),
            Err(failure) => error(&failure),
        },
        _ => error(&ApiError::not_found(format!(
            "the control endpoint has no {method} {SETTINGS}/{}",
            rest.join("/")
        ))),
    }
}

/// `/v1/agents` and `/v1/agents/<key>`.
async fn agents(
    method: &Method,
    key: Option<&str>,
    body: Incoming,
    core: &Core,
) -> Response<Full<Bytes>> {
    match (method, key) {
        (&Method::GET, None) => reply(StatusCode::OK, core.agents().await),
        (&Method::POST, None) => match read_json::<NewAgent>(body).await {
            Ok(agent) => reply(StatusCode::CREATED, core.add_agent(agent).await),
            Err(failure) => error(&failure),
        },
        (&Method::PATCH, Some(key)) => match read_json::<AgentEdit>(body).await {
            Ok(edit) => reply(StatusCode::OK, core.edit_agent(key, edit).await),
            Err(failure) => error(&failure),
        },
        (&Method::DELETE, Some(key)) => reply(StatusCode::OK, core.remove_agent(key).await),
        _ => error(&ApiError::not_found(format!(
            "the control endpoint has no {method} {AGENTS}{}",
            key.map(|key| format!("/{key}")).unwrap_or_default()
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
        // A failed hook, like a conflict, leaves things as they were for the caller to decide.
        ErrorKind::Conflict | ErrorKind::HookFailed | ErrorKind::SingleSessionActive => {
            StatusCode::CONFLICT
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_logs_query_reads_back_as_itself() {
        for query in [
            LogsQuery::default(),
            LogsQuery {
                process: Some("queue-high".to_owned()),
                after: Some(42),
            },
            LogsQuery {
                process: None,
                after: Some(0),
            },
        ] {
            let text = query.to_query();
            let parsed = LogsQuery::parse(text.strip_prefix('?')).unwrap();
            assert_eq!(parsed, query, "{text}");
        }
    }

    #[test]
    fn a_changes_query_reads_back_as_its_view_and_defaults_to_uncommitted() {
        for view in [ChangesKindView::Uncommitted, ChangesKindView::Branch] {
            let query = changes_query(view);
            assert_eq!(
                parse_changes_query(query.strip_prefix('?')),
                Ok(view),
                "{query}"
            );
        }
        assert_eq!(parse_changes_query(None), Ok(ChangesKindView::Uncommitted));
        for query in ["view=staged", "files=all"] {
            let error = parse_changes_query(Some(query)).unwrap_err();
            assert_eq!(error.kind, ErrorKind::Invalid, "{query}");
        }
    }

    #[test]
    fn a_logs_query_with_a_bad_number_or_key_is_invalid() {
        for query in ["after=x", "lines=10"] {
            let error = LogsQuery::parse(Some(query)).unwrap_err();
            assert_eq!(error.kind, ErrorKind::Invalid, "{query}");
        }
    }
}
