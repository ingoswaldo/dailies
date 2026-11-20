//! A worktree session's pull request (RV-5) in a `pull-request` project: looked up on the
//! code host of the branch's remote through `gh` or `glab`, whoever opened it, and created
//! when it has none. Dailies reads it when asked (the session opened, its own push or
//! create, a refresh), never on its own, and records what it read on the session.

use std::path::Path;

use dailies_domain::naming::SessionRef;
use dailies_domain::policies::push::push_remote;
use dailies_domain::pull_request::{
    self, LandingMode, Lookup, PullRequest, PullRequestState, RemoteLocation,
};
use tracing::{info, warn};

use super::changes::Checkout;
use super::push::{self, Plan};
use crate::api::{ApiError, Chain, ErrorKind, WorktreeCall};
use crate::app::Core;
use crate::code_host::{CodeHost, Creation};
use crate::config;
use crate::git::{self, GitError, merge};
use crate::host::env::HostEnv;
use crate::store::{SessionEntry, SessionRecord, SessionRow};
use crate::view_models::{PullRequestProposalView, PullRequestStatusView, PullRequestView};

/// What the user chose for a new pull request; a title or body left out is the proposed
/// one.
#[derive(Debug, Default)]
pub(crate) struct Request {
    pub(crate) title: Option<String>,
    pub(crate) body: Option<String>,
    pub(crate) draft: bool,
}

/// The landing mode of the project whose main checkout is `main_checkout`, from its
/// effective config.
pub(crate) async fn landing(main_checkout: &Path) -> Result<LandingMode, ApiError> {
    config::load(main_checkout, main_checkout)
        .await
        .map(|config| config.landing_mode())
        .map_err(|error| {
            ApiError::failed(
                "could not read the project's config for its landing mode",
                &error,
            )
        })
}

/// Where a session branch is pushed, as far as its pull request goes.
#[derive(Debug)]
struct Remote {
    name: String,
    /// The branch's name there.
    branch: String,
}

/// What asking the code host for a session's pull request found.
pub(crate) struct Read {
    pub(crate) lookup: Lookup,
    code_host: Option<CodeHost>,
    remote: Option<Remote>,
    /// Why there is no pull request to show, when the code host couldn't say.
    problem: Option<String>,
}

impl Read {
    pub(crate) fn pull_request(&self) -> Option<&PullRequest> {
        match &self.lookup {
            Lookup::Found(pull_request) => Some(pull_request),
            _ => None,
        }
    }
}

/// Asks the code host for the pull request of the session `row` holds, and records what it
/// says on the session. Nothing is recorded when the code host couldn't be asked.
pub(crate) async fn read(core: &Core, row: &SessionRow) -> Result<Read, ApiError> {
    let host_env = &core.host_env;
    let repo = &row.project.path;
    let failed = |error: &GitError| {
        ApiError::failed(
            format_args!("could not read where {} is pushed", row.reference()),
            error,
        )
    };
    let remote = match remote(host_env, repo, &row.branch)
        .await
        .map_err(|error| failed(&error))?
    {
        Ok(remote) => remote,
        Err(refused) => {
            return Ok(Read {
                lookup: Lookup::NoCodeHost,
                code_host: None,
                remote: None,
                problem: Some(format!("the branch has no remote to push to: {refused}")),
            });
        }
    };
    let url = git::remote_url(host_env, repo, &remote.name)
        .await
        .map_err(|error| failed(&error))?;
    let Some(location) = RemoteLocation::parse(&url) else {
        return Ok(Read {
            lookup: Lookup::NoCodeHost,
            code_host: None,
            problem: Some(format!(
                "the remote {} is at {url}, which is on no code host, so Dailies only pushes",
                remote.name
            )),
            remote: Some(remote),
        });
    };
    let host = location.host.clone();
    let Some(code_host) = CodeHost::find(host_env, location).await else {
        return Ok(Read {
            lookup: Lookup::NoCodeHost,
            code_host: None,
            remote: Some(remote),
            problem: Some(format!(
                "neither gh nor glab is logged in to {host}, so Dailies only pushes: log in \
                 with `gh auth login --hostname {host}` or `glab auth login --hostname {host}` \
                 to see the pull request here"
            )),
        });
    };
    let lookup = match code_host
        .pull_requests(host_env, repo, &remote.branch)
        .await
    {
        Ok(pull_requests) => match pull_request::pick(pull_requests) {
            Some(found) => Lookup::Found(found),
            None => Lookup::NotFound,
        },
        Err(error) => {
            warn!(session = %row.reference(), error = %Chain(&error), "could not ask the code host for a pull request");
            let said = error.to_string();
            return Ok(Read {
                problem: Some(format!(
                    "could not ask {} for the pull request: {said}",
                    code_host.name()
                )),
                lookup: Lookup::Unreachable(said),
                code_host: Some(code_host),
                remote: Some(remote),
            });
        }
    };
    let id = row.id;
    let found = match &lookup {
        Lookup::Found(found) => Some(found.clone()),
        _ => None,
    };
    core.store
        .run(move |store| store.set_pull_request(id, found.as_ref()))
        .await?;
    Ok(Read {
        lookup,
        code_host: Some(code_host),
        remote: Some(remote),
        problem: None,
    })
}

/// Reads the pull request of the session `entry` holds again after Dailies pushed its
/// branch, when it is a worktree session of a `pull-request` project. The push went in, so
/// what fails here is only logged.
pub(crate) async fn read_after_push(core: &Core, entry: &SessionEntry) {
    let SessionEntry::Worktree(record) = entry else {
        return;
    };
    let row = &record.row;
    match landing(&row.project.path).await {
        Ok(LandingMode::PullRequest) => {}
        Ok(LandingMode::Merge) => return,
        Err(error) => {
            warn!(session = %row.reference(), %error, "could not read the landing mode after a push");
            return;
        }
    }
    if let Err(error) = read(core, row).await {
        warn!(session = %row.reference(), %error, "could not read the pull request after a push");
    }
}

/// The remote the local `branch` of `repo` is pushed to, and its name there: the
/// upstream's, else the same; or why it isn't pushed anywhere.
async fn remote(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
) -> Result<Result<Remote, dailies_domain::policies::push::RemoteRefused>, GitError> {
    let remotes = git::remotes(host_env, repo).await?;
    let upstream = git::push::upstream(host_env, repo, branch).await?;
    let name = match push_remote(
        upstream.as_ref().map(|upstream| upstream.remote.as_str()),
        &remotes,
    ) {
        Ok(name) => name.to_owned(),
        Err(refused) => return Ok(Err(refused)),
    };
    let branch = upstream
        .filter(|upstream| upstream.remote == name)
        .and_then(|upstream| {
            upstream
                .merge
                .strip_prefix("refs/heads/")
                .map(str::to_owned)
        })
        .unwrap_or_else(|| branch.to_owned());
    Ok(Ok(Remote { name, branch }))
}

/// The pull request of the session `reference` names, read from its code host now.
pub(crate) async fn status(
    core: &Core,
    reference: &SessionRef,
) -> Result<PullRequestStatusView, ApiError> {
    let record = core
        .record_for(reference, WorktreeCall::PullRequest)
        .await?;
    let landing = landing(&record.row.project.path).await?;
    if landing == LandingMode::Merge {
        return Ok(merge_project(reference));
    }
    let read = read(core, &record.row).await?;
    view(core, &record, &read).await
}

fn merge_project(reference: &SessionRef) -> PullRequestStatusView {
    PullRequestStatusView {
        session: reference.to_string(),
        landing: LandingMode::Merge.into(),
        code_host: None,
        pull_request: None,
        problem: None,
        proposal: None,
    }
}

async fn view(
    core: &Core,
    record: &SessionRecord,
    read: &Read,
) -> Result<PullRequestStatusView, ApiError> {
    let proposal = match (&read.code_host, &read.lookup) {
        (Some(_), Lookup::NotFound) => Some(proposal(core, record, read).await?),
        (Some(_), Lookup::Found(found)) if found.state == PullRequestState::Closed => {
            Some(proposal(core, record, read).await?)
        }
        _ => None,
    };
    Ok(PullRequestStatusView {
        session: record.row.reference().to_string(),
        landing: LandingMode::PullRequest.into(),
        code_host: read.code_host.as_ref().map(|host| host.name().to_owned()),
        pull_request: read.pull_request().map(PullRequestView::from),
        problem: read.problem.clone(),
        proposal,
    })
}

/// What Create pull request starts from, and why it can't, if it can't.
async fn proposal(
    core: &Core,
    record: &SessionRecord,
    read: &Read,
) -> Result<PullRequestProposalView, ApiError> {
    let host_env = &core.host_env;
    let row = &record.row;
    let repo = &row.project.path;
    let failed = |error: &GitError| {
        ApiError::failed(
            format_args!("could not read the commits of {}", row.reference()),
            error,
        )
    };
    let base = merge::commit_of(host_env, repo, &format!("refs/heads/{}", row.base_branch))
        .await
        .map_err(|error| failed(&error))?;
    let tip = merge::commit_of(host_env, repo, &format!("refs/heads/{}", row.branch))
        .await
        .map_err(|error| failed(&error))?;
    let messages = match (&base, &tip) {
        (Some(base), Some(tip)) => merge::messages(host_env, repo, base, tip)
            .await
            .map_err(|error| failed(&error))?,
        _ => Vec::new(),
    };
    let mut refused = Checkout::of_worktree(row).problem().await;
    if refused.is_none() && tip.is_none() {
        refused = Some(format!("the branch {} is gone", row.branch));
    }
    if refused.is_none()
        && let Some(remote) = &read.remote
    {
        let tracking = format!("refs/remotes/{}/{}", remote.name, row.base_branch);
        if !git::ref_exists(host_env, repo, &tracking)
            .await
            .map_err(|error| failed(&error))?
        {
            refused = Some(format!(
                "the remote {} has no branch {} as of the last fetch, so a pull request has \
                 nothing to merge into: push {} there, or fetch it",
                remote.name, row.base_branch, row.base_branch
            ));
        }
    }
    Ok(PullRequestProposalView {
        title: pull_request::default_title(&row.branch, &messages),
        body: pull_request::default_body(&messages),
        base_branch: row.base_branch.clone(),
        refused,
    })
}

/// Creates the pull request of the session `reference` names, pushing its branch first
/// when it needs to, against its base branch. Refused outside `pull-request` projects,
/// without `gh` or `glab` logged in to the code host, when the branch already has a pull
/// request that isn't closed, or when the remote lacks the base branch.
pub(crate) async fn create(
    core: &Core,
    reference: &SessionRef,
    request: Request,
) -> Result<PullRequestStatusView, ApiError> {
    let record = core
        .record_for(reference, WorktreeCall::PullRequest)
        .await?;
    let row = &record.row;
    if landing(&row.project.path).await? == LandingMode::Merge {
        return Err(ApiError::conflict(format!(
            "the project of {reference} lands its sessions by merging on Keep: set landing = \
             \"pull-request\" in its .dailies.toml to land them through pull requests"
        )));
    }
    let read = read(core, row).await?;
    match &read.lookup {
        Lookup::NoCodeHost => {
            return Err(ApiError::conflict(
                read.problem
                    .clone()
                    .unwrap_or_else(|| "no code host to create it on".to_owned()),
            ));
        }
        Lookup::Unreachable(_) => {
            return Err(ApiError::new(
                ErrorKind::Failed,
                read.problem.clone().unwrap_or_default(),
            ));
        }
        Lookup::Found(found) if found.state != PullRequestState::Closed => {
            return Err(ApiError::conflict(format!(
                "{reference} already has a pull request, #{} ({}): {}",
                found.number,
                found.state.as_str(),
                found.url
            )));
        }
        Lookup::Found(_) | Lookup::NotFound => {}
    }
    let (Some(code_host), Some(remote)) = (&read.code_host, &read.remote) else {
        unreachable!("a code host that answered has a remote");
    };
    let proposal = proposal(core, &record, &read).await?;
    if let Some(refused) = proposal.refused {
        return Err(ApiError::conflict(format!(
            "can't create a pull request for {reference}: {refused}"
        )));
    }
    let chosen = |chosen: Option<String>, proposed: String| {
        chosen.map_or(proposed, |text| text.trim().to_owned())
    };
    let title = chosen(request.title, proposal.title);
    if title.is_empty() {
        return Err(ApiError::invalid(
            "the pull request's title must not be empty",
        ));
    }
    let body = chosen(request.body, proposal.body);

    let host_env = &core.host_env;
    let checkout = Checkout::of(&SessionEntry::Worktree(record.clone()));
    let plan = Plan::of(host_env, &checkout).await.map_err(|error| {
        ApiError::failed(
            format_args!("could not read what {reference} has to push"),
            &error,
        )
    })?;
    if plan.as_ref().is_some_and(Plan::is_needed) {
        push::push(host_env, &checkout).await?;
    }
    code_host
        .create(
            host_env,
            &row.project.path,
            &Creation {
                head: &remote.branch,
                base: &row.base_branch,
                title: &title,
                body: &body,
                draft: request.draft,
            },
        )
        .await
        .map_err(|error| {
            ApiError::new(
                ErrorKind::Failed,
                format!(
                    "{} didn't create the pull request of {reference}:\n{error}",
                    code_host.name()
                ),
            )
        })?;
    info!(session = %reference, code_host = code_host.name(), draft = request.draft, "created a pull request");
    let read = self::read(core, row).await?;
    view(core, &record, &read).await
}
