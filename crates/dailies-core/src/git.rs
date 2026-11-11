//! Git, by running the `git` binary with the host's variables (architecture §4.2).

mod status;

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use tracing::debug;

use crate::host::env::HostEnv;

pub(crate) use status::{uncommitted_files, unmerged_commits};

/// The top-level folder of the work tree that contains `path`.
pub(crate) async fn toplevel(host_env: &HostEnv, path: &Path) -> Result<PathBuf, GitError> {
    git(host_env, path, ["rev-parse", "--show-toplevel"])
        .await
        .map(PathBuf::from)
}

/// The branch the work tree at `repo` has checked out, or `None` when `HEAD` is detached.
pub(crate) async fn current_branch(
    host_env: &HostEnv,
    repo: &Path,
) -> Result<Option<String>, GitError> {
    git_if(
        host_env,
        repo,
        ["symbolic-ref", "--quiet", "--short", "HEAD"],
    )
    .await
}

/// The abbreviated hash of the commit `HEAD` names in `repo`.
pub(crate) async fn short_head(host_env: &HostEnv, repo: &Path) -> Result<String, GitError> {
    git(host_env, repo, ["rev-parse", "--short", "HEAD"]).await
}

pub(crate) async fn branch_exists(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
) -> Result<bool, GitError> {
    let reference = format!("refs/heads/{branch}");
    let found = git_if(
        host_env,
        repo,
        ["show-ref", "--verify", "--quiet", reference.as_str()],
    )
    .await?;
    Ok(found.is_some())
}

/// Whether the commit `HEAD` names in `repo` has the file at `path`, relative to the top
/// of the work tree. A file that is only staged, untracked or ignored isn't there, nor is
/// any file before the first commit.
pub(crate) async fn is_committed(
    host_env: &HostEnv,
    repo: &Path,
    path: &str,
) -> Result<bool, GitError> {
    let object = format!("HEAD:{path}");
    let found = git_if(
        host_env,
        repo,
        ["rev-parse", "--verify", "--quiet", object.as_str()],
    )
    .await?;
    Ok(found.is_some())
}

/// Whether git accepts `name` as the name of a new branch.
pub(crate) async fn is_valid_branch_name(
    host_env: &HostEnv,
    repo: &Path,
    name: &str,
) -> Result<bool, GitError> {
    // `git branch` reads a leading `-` as an option and refuses `HEAD`; check-ref-format
    // accepts both as parts of a ref name.
    if name.starts_with('-') || name == "HEAD" {
        return Ok(false);
    }
    let reference = format!("refs/heads/{name}");
    Ok(
        git_if(host_env, repo, ["check-ref-format", reference.as_str()])
            .await?
            .is_some(),
    )
}

/// Creates `branch` at the tip of the local branch `base`, without tracking it.
pub(crate) async fn create_branch(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
    base: &str,
) -> Result<(), GitError> {
    let base = format!("refs/heads/{base}");
    git(
        host_env,
        repo,
        ["branch", "--no-track", branch, base.as_str()],
    )
    .await
    .map(drop)
}

/// Checks the existing `branch` out in a new worktree at `path`.
pub(crate) async fn add_worktree(
    host_env: &HostEnv,
    repo: &Path,
    path: &Path,
    branch: &str,
) -> Result<(), GitError> {
    git(
        host_env,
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

/// Removes the worktree at `path`, uncommitted changes included. A worktree git no longer
/// knows is already gone. Never `git worktree prune`: that forgets every worktree whose
/// folder is missing, including ones Dailies didn't create.
pub(crate) async fn remove_worktree(
    host_env: &HostEnv,
    repo: &Path,
    path: &Path,
) -> Result<(), GitError> {
    if !has_worktree(host_env, repo, path).await? {
        return Ok(());
    }
    git(
        host_env,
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
}

/// Whether git lists a worktree at `path` for `repo`, folder present or not.
async fn has_worktree(host_env: &HostEnv, repo: &Path, path: &Path) -> Result<bool, GitError> {
    let list = git(host_env, repo, ["worktree", "list", "--porcelain"]).await?;
    Ok(list
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .any(|listed| Path::new(listed) == path))
}

/// Deletes `branch`, merged or not. A branch that is already gone is left that way.
pub(crate) async fn delete_branch(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
) -> Result<(), GitError> {
    if branch_exists(host_env, repo, branch).await? {
        git(host_env, repo, ["branch", "-D", branch])
            .await
            .map(drop)
    } else {
        Ok(())
    }
}

/// Runs `git -C <repo> <args>` and returns its trimmed standard output.
async fn git<I, S>(host_env: &HostEnv, repo: &Path, args: I) -> Result<String, GitError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    git_untrimmed(host_env, repo, args)
        .await
        .map(|output| output.trim().to_owned())
}

/// Like [`git`], but its standard output exactly as git wrote it, for output whose leading
/// spaces mean something.
async fn git_untrimmed<I, S>(host_env: &HostEnv, repo: &Path, args: I) -> Result<String, GitError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args: Vec<S> = args.into_iter().collect();
    let output = run(host_env, repo, &args).await?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(GitError::failed(&args, &output))
    }
}

/// Like [`git`], but exit status 1 means "no" (`None`) rather than failure.
async fn git_if<I, S>(host_env: &HostEnv, repo: &Path, args: I) -> Result<Option<String>, GitError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args: Vec<S> = args.into_iter().collect();
    let output = run(host_env, repo, &args).await?;
    match output.status.code() {
        Some(0) => Ok(Some(
            String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        )),
        Some(1) => Ok(None),
        _ => Err(GitError::failed(&args, &output)),
    }
}

async fn run<S: AsRef<OsStr>>(
    host_env: &HostEnv,
    repo: &Path,
    args: &[S],
) -> Result<Output, GitError> {
    debug!(repo = %repo.display(), args = %shown(args), "running git");
    host_env
        .command("git")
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
