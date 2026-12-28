//! Git, by running the `git` binary with the host's variables (architecture §4.2).

pub(crate) mod changes;
pub(crate) mod merge;
pub(crate) mod push;
mod status;

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use tracing::debug;

use crate::host::env::HostEnv;

pub(crate) use status::{lost_commits, uncommitted_files, unmerged_log};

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
    ref_exists(host_env, repo, &format!("refs/heads/{branch}")).await
}

/// Whether `reference`, a full ref name such as `refs/remotes/origin/main`, exists in
/// `repo`.
pub(crate) async fn ref_exists(
    host_env: &HostEnv,
    repo: &Path,
    reference: &str,
) -> Result<bool, GitError> {
    let found = git_if(
        host_env,
        repo,
        ["show-ref", "--verify", "--quiet", reference],
    )
    .await?;
    Ok(found.is_some())
}

/// The remotes of `repo`, as `git remote` lists them.
pub(crate) async fn remotes(host_env: &HostEnv, repo: &Path) -> Result<Vec<String>, GitError> {
    let listed = git(host_env, repo, ["remote"]).await?;
    Ok(listed
        .lines()
        .filter(|remote| !remote.is_empty())
        .map(str::to_owned)
        .collect())
}

/// The URL of `remote` in `repo`, as `git remote get-url` gives it: the fetch URL, with
/// `insteadOf` rewrites applied.
pub(crate) async fn remote_url(
    host_env: &HostEnv,
    repo: &Path,
    remote: &str,
) -> Result<String, GitError> {
    git(host_env, repo, ["remote", "get-url", remote]).await
}

/// Whether the commit `HEAD` names in `repo` has the file at `path`, relative to the top
/// of the work tree. A file that is only staged, untracked or ignored isn't there, nor is
/// any file before the first commit.
pub(crate) async fn is_committed(
    host_env: &HostEnv,
    repo: &Path,
    path: &str,
) -> Result<bool, GitError> {
    has_file_at(host_env, repo, "HEAD", path).await
}

/// Whether the commit `revision` names in `repo` has the file at `path`, relative to the
/// top of the work tree.
pub(crate) async fn has_file_at(
    host_env: &HostEnv,
    repo: &Path,
    revision: &str,
    path: &str,
) -> Result<bool, GitError> {
    let object = format!("{revision}:{path}");
    let found = git_if(
        host_env,
        repo,
        ["rev-parse", "--verify", "--quiet", object.as_str()],
    )
    .await?;
    Ok(found.is_some())
}

/// The text of the file at `path`, relative to the top of the work tree, in the commit
/// `revision` names in `repo`, trimmed; `None` when the commit has no such file.
pub(crate) async fn file_at(
    host_env: &HostEnv,
    repo: &Path,
    revision: &str,
    path: &str,
) -> Result<Option<String>, GitError> {
    if !has_file_at(host_env, repo, revision, path).await? {
        return Ok(None);
    }
    let object = format!("{revision}:{path}");
    git(host_env, repo, ["cat-file", "blob", object.as_str()])
        .await
        .map(Some)
}

/// The local branches of `repo`, sorted by name.
pub(crate) async fn local_branches(
    host_env: &HostEnv,
    repo: &Path,
) -> Result<Vec<String>, GitError> {
    let listed = git(
        host_env,
        repo,
        ["for-each-ref", "--format=%(refname)", "refs/heads"],
    )
    .await?;
    Ok(listed
        .lines()
        .filter_map(|line| line.strip_prefix("refs/heads/"))
        .map(str::to_owned)
        .collect())
}

/// Where `branch` is checked out among the work trees of `repo`, the main checkout's
/// first: the folder of each work tree that has it checked out.
pub(crate) async fn checked_out_at(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
) -> Result<Vec<PathBuf>, GitError> {
    let list = git(host_env, repo, ["worktree", "list", "--porcelain"]).await?;
    let wanted = format!("refs/heads/{branch}");
    let mut found = Vec::new();
    let mut folder = None;
    for line in list.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            folder = Some(PathBuf::from(path));
        } else if line.strip_prefix("branch ") == Some(wanted.as_str())
            && let Some(path) = folder.take()
        {
            found.push(path);
        }
    }
    Ok(found)
}

/// The remotes of `repo` with a remote-tracking branch `branch`, as the last fetch left
/// them. Nothing is fetched.
pub(crate) async fn remotes_with_branch(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
) -> Result<Vec<String>, GitError> {
    let mut found = Vec::new();
    for remote in remotes(host_env, repo).await? {
        if ref_exists(host_env, repo, &format!("refs/remotes/{remote}/{branch}")).await? {
            found.push(remote);
        }
    }
    Ok(found)
}

/// Creates the local `branch` at the tip of `remote`'s branch of the same name, tracking
/// it.
pub(crate) async fn create_tracking_branch(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
    remote: &str,
) -> Result<(), GitError> {
    let upstream = format!("refs/remotes/{remote}/{branch}");
    git(
        host_env,
        repo,
        ["branch", "--track", branch, upstream.as_str()],
    )
    .await
    .map(drop)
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
    run_with(host_env, repo, &[], args).await
}

/// Like [`run`], with `envs` set on top of the host's variables, such as a `GIT_INDEX_FILE`.
async fn run_with<S: AsRef<OsStr>>(
    host_env: &HostEnv,
    repo: &Path,
    envs: &[(&str, &OsStr)],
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
        .envs(envs.iter().copied())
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
