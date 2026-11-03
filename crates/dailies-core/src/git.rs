//! Git, by running the `git` binary (architecture §4.2).

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use tokio::process::Command;
use tracing::debug;

/// The top-level folder of the work tree that contains `path`.
pub(crate) async fn toplevel(path: &Path) -> Result<PathBuf, GitError> {
    git(path, ["rev-parse", "--show-toplevel"])
        .await
        .map(PathBuf::from)
}

/// The branch the work tree at `repo` has checked out, or `None` when `HEAD` is detached.
pub(crate) async fn current_branch(repo: &Path) -> Result<Option<String>, GitError> {
    git_if(repo, ["symbolic-ref", "--quiet", "--short", "HEAD"]).await
}

pub(crate) async fn branch_exists(repo: &Path, branch: &str) -> Result<bool, GitError> {
    let reference = format!("refs/heads/{branch}");
    let found = git_if(
        repo,
        ["show-ref", "--verify", "--quiet", reference.as_str()],
    )
    .await?;
    Ok(found.is_some())
}

/// Whether git accepts `name` as the name of a new branch.
pub(crate) async fn is_valid_branch_name(repo: &Path, name: &str) -> Result<bool, GitError> {
    // `git branch` reads a leading `-` as an option and refuses `HEAD`; check-ref-format
    // accepts both as parts of a ref name.
    if name.starts_with('-') || name == "HEAD" {
        return Ok(false);
    }
    let reference = format!("refs/heads/{name}");
    Ok(git_if(repo, ["check-ref-format", reference.as_str()])
        .await?
        .is_some())
}

/// Creates `branch` at the tip of the local branch `base`, without tracking it.
pub(crate) async fn create_branch(repo: &Path, branch: &str, base: &str) -> Result<(), GitError> {
    let base = format!("refs/heads/{base}");
    git(repo, ["branch", "--no-track", branch, base.as_str()])
        .await
        .map(drop)
}

/// Checks the existing `branch` out in a new worktree at `path`.
pub(crate) async fn add_worktree(repo: &Path, path: &Path, branch: &str) -> Result<(), GitError> {
    git(
        repo,
        [
            OsStr::new("worktree"),
            OsStr::new("add"),
            path.as_os_str(),
            OsStr::new(branch),
        ],
    )
    .await
    .map(drop)
}

/// Removes the worktree at `path`, uncommitted changes included. A worktree whose folder is
/// already gone is only forgotten.
pub(crate) async fn remove_worktree(repo: &Path, path: &Path) -> Result<(), GitError> {
    if tokio::fs::try_exists(path).await.unwrap_or(true) {
        git(
            repo,
            [
                OsStr::new("worktree"),
                OsStr::new("remove"),
                OsStr::new("--force"),
                path.as_os_str(),
            ],
        )
        .await
        .map(drop)
    } else {
        git(repo, ["worktree", "prune"]).await.map(drop)
    }
}

/// Deletes `branch`, merged or not. A branch that is already gone is left that way.
pub(crate) async fn delete_branch(repo: &Path, branch: &str) -> Result<(), GitError> {
    if branch_exists(repo, branch).await? {
        git(repo, ["branch", "-D", branch]).await.map(drop)
    } else {
        Ok(())
    }
}

/// Runs `git -C <repo> <args>` and returns its trimmed standard output.
async fn git<I, S>(repo: &Path, args: I) -> Result<String, GitError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args: Vec<S> = args.into_iter().collect();
    let output = run(repo, &args).await?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(GitError::failed(&args, &output))
    }
}

/// Like [`git`], but exit status 1 means "no" (`None`) rather than failure.
async fn git_if<I, S>(repo: &Path, args: I) -> Result<Option<String>, GitError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args: Vec<S> = args.into_iter().collect();
    let output = run(repo, &args).await?;
    match output.status.code() {
        Some(0) => Ok(Some(
            String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        )),
        Some(1) => Ok(None),
        _ => Err(GitError::failed(&args, &output)),
    }
}

async fn run<S: AsRef<OsStr>>(repo: &Path, args: &[S]) -> Result<Output, GitError> {
    debug!(repo = %repo.display(), args = %shown(args), "running git");
    Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        // A `dailies` started from a git hook inherits these; they would point every
        // command at that repository instead of `repo`.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(GitError::Spawn)
}

fn shown<S: AsRef<OsStr>>(args: &[S]) -> String {
    args.iter()
        .map(|arg| arg.as_ref().to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum GitError {
    #[error("could not run git")]
    Spawn(#[source] io::Error),
    #[error("`git {args}` failed: {stderr}")]
    Failed { args: String, stderr: String },
}

impl GitError {
    fn failed<S: AsRef<OsStr>>(args: &[S], output: &Output) -> Self {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Self::Failed {
            args: shown(args),
            stderr: if stderr.is_empty() {
                output.status.to_string()
            } else {
                stderr
            },
        }
    }
}
