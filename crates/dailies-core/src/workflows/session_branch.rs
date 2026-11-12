//! Which branch a new worktree session checks out, and its base branch (SE-11, SE-12).
//! Creating a session and previewing one both ask here, so the dialog shows exactly what
//! creating would do. Only reads: nothing is fetched, created or changed.

use std::path::{Path, PathBuf};

use dailies_domain::config::merge::Config;
use dailies_domain::config::schema::BaseBranch;

use crate::api::ApiError;
use crate::app::Core;
use crate::git::{self, GitError};
use crate::store::ProjectRow;

/// How a new worktree session gets its branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Checkout {
    /// A new branch, made at the tip of the base branch. Dailies owns it.
    New,
    /// A local branch that already exists, checked out as it is. Dailies doesn't own it,
    /// so a cut leaves it.
    Local,
    /// A new local branch that tracks this remote's branch of the same name. Dailies
    /// owns the local branch it made, never the remote one.
    Remote(String),
}

impl Checkout {
    /// The revision the session's worktree starts at, for `branch` from `base`.
    pub(crate) fn revision(&self, branch: &str, base: &str) -> String {
        match self {
            Self::New => format!("refs/heads/{base}"),
            Self::Local => format!("refs/heads/{branch}"),
            Self::Remote(remote) => format!("refs/remotes/{remote}/{branch}"),
        }
    }

    /// The branch whose commit the session's worktree starts at, for a message saying to
    /// commit a file to it: the base branch for a new branch, otherwise the session's own.
    pub(crate) fn committed_to<'a>(&self, branch: &'a str, base: &'a str) -> &'a str {
        match self {
            Self::New => base,
            Self::Local | Self::Remote(_) => branch,
        }
    }
}

/// The base branch of a new session of `project`: `given`, or else the effective
/// config's `base_branch` when it names one, or else the main checkout's branch. `config`
/// is `None` when the main checkout's config can't be read. A branch that is given or
/// configured must exist locally; a detached main checkout gives none.
pub(crate) async fn base_branch(
    core: &Core,
    project: &ProjectRow,
    config: Option<&Config>,
    given: Option<&str>,
) -> Result<String, ApiError> {
    let repo = &project.path;
    let configured = config
        .and_then(|config| config.base_branch.as_ref())
        .and_then(|base| match &base.value {
            BaseBranch::Named(name) => Some((name.as_str(), base.origin)),
            BaseBranch::MainCheckout => None,
        });
    let (name, from) = match (given, configured) {
        (Some(name), _) => (name, String::new()),
        (None, Some((name, origin))) => (name, format!(" (base_branch, from the {origin})")),
        (None, None) => {
            return git::current_branch(&core.host_env, repo)
                .await
                .map_err(|error| git_failed(&error))?
                .ok_or_else(|| {
                    ApiError::invalid(format!(
                        "the main checkout of {} is not on a branch, so there is no base \
                         branch; choose one",
                        project.name
                    ))
                });
        }
    };
    if git::branch_exists(&core.host_env, repo, name)
        .await
        .map_err(|error| git_failed(&error))?
    {
        Ok(name.to_owned())
    } else {
        Err(ApiError::invalid(format!(
            "there is no local branch {name}{from} to use as the base branch"
        )))
    }
}

/// How a new session of `project` on `branch`, from `base`, gets its branch. Refuses a
/// name git doesn't take, the base branch itself, a branch checked out in the main
/// checkout or another worktree, and a branch only remotes have when more than one has it.
pub(crate) async fn check(
    core: &Core,
    project: &ProjectRow,
    branch: &str,
    base: &str,
) -> Result<Checkout, ApiError> {
    let (host_env, repo) = (&core.host_env, project.path.as_path());
    if !git::is_valid_branch_name(host_env, repo, branch)
        .await
        .map_err(|error| git_failed(&error))?
    {
        return Err(ApiError::invalid(format!(
            "`{branch}` is not a valid branch name"
        )));
    }
    if branch == base {
        return Err(ApiError::invalid(format!(
            "{branch} is the session's base branch; choose another branch, or another base \
             branch"
        )));
    }
    if git::branch_exists(host_env, repo, branch)
        .await
        .map_err(|error| git_failed(&error))?
    {
        let checked_out = git::checked_out_at(host_env, repo, branch)
            .await
            .map_err(|error| git_failed(&error))?;
        if checked_out.is_empty() {
            return Ok(Checkout::Local);
        }
        return Err(ApiError::conflict(format!(
            "{branch} is already checked out in {}; a worktree session needs a branch no \
             other checkout has",
            places(repo, &checked_out)
        )));
    }
    let remotes = git::remotes_with_branch(host_env, repo, branch)
        .await
        .map_err(|error| git_failed(&error))?;
    match <[String; 1]>::try_from(remotes) {
        Ok([remote]) => Ok(Checkout::Remote(remote)),
        Err(remotes) if remotes.is_empty() => Ok(Checkout::New),
        Err(remotes) => Err(ApiError::conflict(format!(
            "{branch} is on more than one remote ({}), so Dailies can't tell which to use; \
             create the local branch yourself, such as with `git branch --track {branch} \
             {}/{branch}`",
            remotes.join(", "),
            remotes[0]
        ))),
    }
}

/// `the main checkout (<path>)` or `the worktree <path>`, for each of `folders`.
fn places(main_checkout: &Path, folders: &[PathBuf]) -> String {
    folders
        .iter()
        .map(|folder| {
            if folder == main_checkout {
                format!("the main checkout ({})", folder.display())
            } else {
                format!("the worktree {}", folder.display())
            }
        })
        .collect::<Vec<_>>()
        .join(" and ")
}

pub(crate) fn git_failed(error: &GitError) -> ApiError {
    ApiError::failed("git failed", error)
}
