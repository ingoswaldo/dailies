//! Cut a worktree session (SE-8, NF-6): run its `before_delete` hooks (EN-8), stop its
//! agent and its processes, then remove what it owns, newest first, and nothing else. Each
//! ownership record is dropped only once its resource is gone, so a cut that stops halfway
//! can simply be run again.

use std::path::Path;

use dailies_domain::naming::SessionRef;
use dailies_domain::policies::destructive::{self, Commit, Listing, Loss, SessionWork};
use dailies_domain::session::ResourceKind;
use tracing::{info, warn};

use crate::api::{ApiError, BeforeDelete, Chain, WorktreeCall};
use crate::app::Core;
use crate::git::{self, GitError, push};
use crate::host::env::HostEnv;
use crate::store::SessionRow;
use crate::workflows::{removal, session_branch};

/// The exact list of what cutting the session `reference` names loses (NF-6): what it owns,
/// with the commits on its branch that its base branch doesn't have and the changes in its
/// worktree that aren't committed. Only an owned branch or worktree is looked into. What git
/// can't read is listed as unknown, with why, so a broken session can still be cut.
pub(crate) async fn losses(core: &Core, reference: &SessionRef) -> Result<Vec<Loss>, ApiError> {
    let record = core.record_for(reference, WorktreeCall::Cut).await?;
    let session = &record.row;
    let owned = |kind, name: &str| {
        record
            .owned
            .iter()
            .any(|resource| resource.kind == kind && resource.name == name)
    };
    let (lost, pushed) = if owned(ResourceKind::Branch, &session.branch) {
        (
            listing(lost(&core.host_env, session).await),
            pushed(&core.host_env, session).await,
        )
    } else {
        (Listing::default(), Vec::new())
    };
    let uncommitted = if owned(ResourceKind::Worktree, &session.worktree.to_string_lossy()) {
        listing(uncommitted(&core.host_env, &session.worktree).await)
    } else {
        Listing::default()
    };
    let work = SessionWork {
        base_branch: &session.base_branch,
        lost: &lost,
        pushed: &pushed,
        uncommitted: &uncommitted,
    };
    Ok(destructive::losses(&record.owned, &work, core.url_port()))
}

/// The branch of the session `reference` names when it exists but Dailies doesn't own it,
/// as it was a local branch before the session: a cut leaves it.
pub(crate) async fn kept_branch(
    core: &Core,
    reference: &SessionRef,
) -> Result<Option<String>, ApiError> {
    let record = core.record_for(reference, WorktreeCall::Cut).await?;
    let session = &record.row;
    let is_owned = record
        .owned
        .iter()
        .any(|resource| resource.kind == ResourceKind::Branch && resource.name == session.branch);
    if is_owned {
        return Ok(None);
    }
    let exists = git::branch_exists(&core.host_env, &session.project.path, &session.branch)
        .await
        .map_err(|error| session_branch::git_failed(&error))?;
    Ok(exists.then(|| session.branch.clone()))
}

/// What git listed, or why it couldn't.
fn listing<T>(listed: Result<Vec<T>, WorkError>) -> Listing<T> {
    match listed {
        Ok(items) => Listing::Listed(items),
        Err(error) => Listing::Unknown(Chain(&error).to_string()),
    }
}

/// The commits on the session's branch that neither its base branch nor any remote branch
/// has; none once the branch is gone.
async fn lost(host_env: &HostEnv, session: &SessionRow) -> Result<Vec<Commit>, WorkError> {
    let repo = &session.project.path;
    if !git::branch_exists(host_env, repo, &session.branch).await? {
        return Ok(Vec::new());
    }
    Ok(git::lost_commits(host_env, repo, &session.branch, &session.base_branch).await?)
}

/// The remote branches the session's branch was pushed to, as `<remote>/<branch>`, as the
/// last fetch left them: its upstream, and any remote's branch of the same name. They stay
/// on the remote. What git can't read is logged and left out: the list only says what a
/// cut leaves, and a cut never touches a remote.
async fn pushed(host_env: &HostEnv, session: &SessionRow) -> Vec<String> {
    match remote_branches(host_env, session).await {
        Ok(pushed) => pushed,
        Err(error) => {
            warn!(session = %session.reference(), error = %Chain(&error), "could not read where a session's branch was pushed");
            Vec::new()
        }
    }
}

async fn remote_branches(
    host_env: &HostEnv,
    session: &SessionRow,
) -> Result<Vec<String>, GitError> {
    let repo = &session.project.path;
    let mut pushed = Vec::new();
    if let Some(upstream) = push::upstream(host_env, repo, &session.branch).await?
        && let Some(short) = upstream.tracking.strip_prefix("refs/remotes/")
        && git::ref_exists(host_env, repo, &upstream.tracking).await?
    {
        pushed.push(short.to_owned());
    }
    for remote in git::remotes_with_branch(host_env, repo, &session.branch).await? {
        let short = format!("{remote}/{}", session.branch);
        if !pushed.contains(&short) {
            pushed.push(short);
        }
    }
    Ok(pushed)
}

/// The files in `worktree` whose changes aren't committed; none once the worktree is gone.
async fn uncommitted(host_env: &HostEnv, worktree: &Path) -> Result<Vec<String>, WorkError> {
    if !tokio::fs::try_exists(worktree).await? {
        return Ok(Vec::new());
    }
    // Without it, git would look in the folders above, and could list another repository.
    if !tokio::fs::try_exists(worktree.join(".git")).await? {
        return Err(WorkError::NoGitLink);
    }
    Ok(git::uncommitted_files(host_env, worktree).await?)
}

/// Why git couldn't list part of a session's work.
#[derive(Debug, thiserror::Error)]
enum WorkError {
    #[error("could not look in the worktree")]
    Io(#[from] std::io::Error),
    #[error("the worktree's .git file is missing, so git can't say what isn't committed")]
    NoGitLink,
    #[error(transparent)]
    Git(#[from] GitError),
}

pub(crate) use super::removal::Outcome;

/// Cuts the session `reference` names. A failing `before_delete` hook stops it before it
/// stops or removes anything. After that, a resource that can't be removed is reported and
/// the cut goes on with the next; the session then stays, stopped, owning only what is
/// left, and leaves the store once a cut removes everything.
pub(crate) async fn run(
    core: &Core,
    reference: &SessionRef,
    before_delete: BeforeDelete,
) -> Result<Outcome, ApiError> {
    let _workflow = core.begin_workflow().await?;
    let record = core.record_for(reference, WorktreeCall::Cut).await?;
    let session = &record.row;

    if before_delete == BeforeDelete::Run {
        removal::before_delete(
            core,
            reference,
            &record,
            &format!("cutting {reference} stopped before it removed anything"),
        )
        .await?;
    }

    removal::stop(core, session.id).await;
    let outcome = removal::remove_owned(core, reference, session, &record.owned).await?;
    let problem = format!(
        "cutting it left {} of what Dailies created; cut it again to retry",
        outcome.left.len()
    );
    if removal::finish(core, reference, session.id, &outcome, problem).await? {
        core.publish_cut(session.id, reference);
        info!(session = %reference, "cut a worktree session");
    }
    Ok(outcome)
}
