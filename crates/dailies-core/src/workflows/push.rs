//! Push a session's branch (RV-8): a worktree session's session branch, or a single
//! session's main checkout's current branch, to its upstream's remote, else the only
//! remote, else `origin`, setting the upstream when it has none. Pushing changes no files,
//! so a single session's main checkout is left as it is (ADR-0004). Dailies never forces
//! and never fetches; the remote branch is never an owned resource.

use dailies_domain::naming::SessionRef;
use dailies_domain::policies::push::{RemoteRefused, push_remote};
use tracing::{info, warn};

use super::changes::{self, Checkout};
use super::pull_request;
use crate::api::{ApiError, Chain, ErrorKind};
use crate::app::Core;
use crate::git::GitError;
use crate::git::push::{self as git, Against, PushError};
use crate::host::env::HostEnv;
use crate::view_models::{CommittedView, PushView, PushedView};

/// Where pushing a checkout's branch goes, and what it sends.
#[derive(Debug)]
pub(crate) struct Plan {
    pub(crate) branch: String,
    pub(crate) remote: Result<String, RemoteRefused>,
    /// The branch on the remote, such as `refs/heads/feat-x`: the upstream's, else one of
    /// the same name.
    destination: String,
    /// The branch's config names an upstream on that remote.
    upstream_set: bool,
    /// That upstream's remote-tracking branch exists, as the last fetch left it.
    has_upstream: bool,
    /// The commits the upstream lacks or, without one, those on no branch of the remote.
    pub(crate) commits: u32,
}

impl Plan {
    /// What pushing `checkout`'s branch would do, or `None` when it has no branch.
    pub(crate) async fn of(
        host_env: &HostEnv,
        checkout: &Checkout,
    ) -> Result<Option<Self>, GitError> {
        let repo = checkout.path();
        let Some(branch) = checkout.branch(host_env).await? else {
            return Ok(None);
        };
        let remotes = crate::git::remotes(host_env, repo).await?;
        let upstream = git::upstream(host_env, repo, &branch).await?;
        let remote = push_remote(
            upstream.as_ref().map(|upstream| upstream.remote.as_str()),
            &remotes,
        )
        .map(str::to_owned);
        // An upstream on no remote, such as a local branch, isn't where the push goes.
        let upstream =
            upstream.filter(|upstream| matches!(&remote, Ok(remote) if *remote == upstream.remote));
        let has_upstream = match &upstream {
            Some(upstream) => crate::git::ref_exists(host_env, repo, &upstream.tracking).await?,
            None => false,
        };
        let against = match (&upstream, &remote) {
            (Some(upstream), _) if has_upstream => Against::Tracking(&upstream.tracking),
            (_, Ok(remote)) => Against::Remote(remote),
            (_, Err(_)) => Against::AnyRemote,
        };
        let commits = git::commits_missing(host_env, repo, &branch, against).await?;
        Ok(Some(Self {
            destination: upstream.as_ref().map_or_else(
                || format!("refs/heads/{branch}"),
                |upstream| upstream.merge.clone(),
            ),
            upstream_set: upstream.is_some(),
            branch,
            remote,
            has_upstream,
            commits,
        }))
    }

    /// Whether there is something to push: commits the upstream lacks, or no upstream.
    pub(crate) fn is_needed(&self) -> bool {
        self.commits > 0 || !self.has_upstream
    }

    /// The branch's name on the remote, such as `feat-x`.
    pub(crate) fn remote_branch(&self) -> &str {
        self.destination
            .strip_prefix("refs/heads/")
            .unwrap_or(&self.destination)
    }
}

/// What pushing `checkout`'s branch would send, for its changes view; `None` when there is
/// nothing to push or no branch. What git can't read is logged and shows nothing to push,
/// so it never hides the changes themselves; Push says why when it is tried.
pub(crate) async fn state(host_env: &HostEnv, checkout: &Checkout) -> Option<PushView> {
    let plan = match Plan::of(host_env, checkout).await {
        Ok(plan) => plan,
        Err(error) => {
            warn!(session = %checkout.reference(), error = %Chain(&error), "could not read what a session has to push");
            return None;
        }
    };
    plan.filter(Plan::is_needed).map(|plan| {
        let (remote, refused) = match plan.remote {
            Ok(remote) => (Some(remote), None),
            Err(refused) => (None, Some(refused.to_string())),
        };
        PushView {
            branch: plan.branch,
            remote,
            commits: plan.commits,
            has_upstream: plan.has_upstream,
            refused,
        }
    })
}

/// Pushes the branch of the session `reference` names.
pub(crate) async fn run(core: &Core, reference: &SessionRef) -> Result<PushedView, ApiError> {
    let entry = core.entry(reference).await?;
    let pushed = push(&core.host_env, &Checkout::of(&entry)).await?;
    pull_request::read_after_push(core, &entry).await;
    Ok(pushed)
}

/// Commits what is staged in the checkout of the session `reference` names, with
/// `message`, then pushes its branch. A push that fails after the commit went in is the
/// view's `push_failure`, not an error.
pub(crate) async fn commit_and_push(
    core: &Core,
    reference: &SessionRef,
    message: &str,
) -> Result<CommittedView, ApiError> {
    // Read first: once the commit is in, nothing may fail as if it weren't.
    let entry = core.entry(reference).await?;
    let checkout = Checkout::of(&entry);
    let mut committed = changes::commit(core, reference, message).await?;
    match push(&core.host_env, &checkout).await {
        Ok(pushed) => {
            committed.pushed = Some(pushed);
            pull_request::read_after_push(core, &entry).await;
        }
        Err(error) => {
            committed.push_failure = Some(format!(
                "Committed {} in {reference}, but didn't push it: {}",
                committed.commit, error.message
            ));
        }
    }
    Ok(committed)
}

/// Pushes `checkout`'s branch: refused when the checkout is broken or missing, has no
/// branch, or no remote to push to.
pub(crate) async fn push(host_env: &HostEnv, checkout: &Checkout) -> Result<PushedView, ApiError> {
    let reference = checkout.reference();
    if let Some(problem) = checkout.problem().await {
        return Err(ApiError::conflict(problem));
    }
    let plan = Plan::of(host_env, checkout)
        .await
        .map_err(|error| read_failed(reference, &error))?
        .ok_or_else(|| {
            ApiError::conflict(format!(
                "{reference} has no branch to push: HEAD is detached, or its branch is gone"
            ))
        })?;
    let remote_branch = plan.remote_branch().to_owned();
    let remote = plan
        .remote
        .map_err(|refused| ApiError::conflict(format!("{reference} can't be pushed: {refused}")))?;
    git::push(
        host_env,
        checkout.path(),
        &remote,
        &plan.branch,
        &plan.destination,
    )
    .await
    .map_err(|error| match error {
        PushError::Refused(said) => ApiError::new(
            ErrorKind::Failed,
            format!("could not push {reference} to {remote}:\n{said}"),
        ),
        PushError::Git(error) => ApiError::failed(format!("could not push {reference}"), &error),
    })?;
    info!(session = %reference, %remote, branch = %plan.branch, commits = plan.commits, "pushed a session's branch");
    Ok(PushedView {
        session: reference.to_string(),
        branch: plan.branch,
        remote,
        remote_branch,
        commits: plan.commits,
        set_upstream: !plan.upstream_set,
    })
}

fn read_failed(reference: &SessionRef, error: &GitError) -> ApiError {
    ApiError::failed(
        format!("could not read what {reference} has to push"),
        error,
    )
}
