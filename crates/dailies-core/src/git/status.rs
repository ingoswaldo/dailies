//! What a session's branch and worktree hold that a cut would lose (SE-8, NF-6).

use std::path::Path;

use dailies_domain::policies::destructive::Commit;

use super::changes::{LoggedCommit, log};
use super::{GitError, HostEnv, branch_exists, git_untrimmed};

/// The commits on `branch` that a cut loses, newest first: those `base` doesn't have, or
/// no other local branch when `base` no longer exists, that no remote-tracking branch has
/// either, as the last fetch left them.
pub(crate) async fn lost_commits(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
    base: &str,
) -> Result<Vec<Commit>, GitError> {
    Ok(log_not_in(host_env, repo, branch, base, &["--remotes"])
        .await?
        .into_iter()
        .map(|commit| Commit {
            id: commit.id,
            subject: commit.subject,
        })
        .collect())
}

/// [`unmerged_commits`], with who made each commit and when: the commits on a worktree
/// session's branch that the Changes tab lists.
pub(crate) async fn unmerged_log(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
    base: &str,
) -> Result<Vec<LoggedCommit>, GitError> {
    log_not_in(host_env, repo, branch, base, &[]).await
}

/// The commits on `branch` that `base` doesn't have, or no other local branch when `base`
/// no longer exists, nor any of the refs `also` names, such as `--remotes`.
async fn log_not_in(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
    base: &str,
    also: &[&str],
) -> Result<Vec<LoggedCommit>, GitError> {
    let branch_ref = format!("refs/heads/{branch}");
    let base_ref = format!("refs/heads/{base}");
    // Relative to refs/heads, as --branches wants it; a branch name has no glob characters.
    let others = format!("--exclude={branch}");
    let mut range = vec![branch_ref.as_str(), "--not"];
    if branch_exists(host_env, repo, base).await? {
        range.push(base_ref.as_str());
    } else {
        range.extend([others.as_str(), "--branches"]);
    }
    range.extend(also);
    log(host_env, repo, &range).await
}

/// The files in the worktree at `worktree` whose changes aren't committed, staged or not,
/// untracked ones included and ignored ones left out, relative to the worktree.
pub(crate) async fn uncommitted_files(
    host_env: &HostEnv,
    worktree: &Path,
) -> Result<Vec<String>, GitError> {
    let status = git_untrimmed(
        host_env,
        worktree,
        [
            // Leaves the index alone, so an agent using git in the worktree isn't locked out.
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--no-renames",
        ],
    )
    .await?;
    // Each entry is `XY <path>`; without renames there is never a second path.
    Ok(status
        .split('\0')
        .filter_map(|entry| entry.get(3..))
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect())
}
