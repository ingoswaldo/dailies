//! What a session's branch and worktree hold that a cut would lose (SE-8, NF-6).

use std::path::Path;

use dailies_domain::policies::destructive::Commit;

use super::{GitError, HostEnv, branch_exists, git, git_untrimmed};

/// The commits on `branch` that `base` doesn't have, newest first. When `base` no longer
/// exists, the commits no other local branch has.
pub(crate) async fn unmerged_commits(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
    base: &str,
) -> Result<Vec<Commit>, GitError> {
    let format = "--format=%h%x00%s";
    let branch_ref = format!("refs/heads/{branch}");
    let log = if branch_exists(host_env, repo, base).await? {
        let range = format!("refs/heads/{base}..{branch_ref}");
        git(host_env, repo, ["log", format, range.as_str(), "--"]).await?
    } else {
        // Relative to refs/heads, as --branches wants it; a branch name has no glob characters.
        let others = format!("--exclude={branch}");
        git(
            host_env,
            repo,
            [
                "log",
                format,
                branch_ref.as_str(),
                "--not",
                others.as_str(),
                "--branches",
                "--",
            ],
        )
        .await?
    };
    Ok(log
        .lines()
        .filter_map(|line| line.split_once('\0'))
        .map(|(id, subject)| Commit {
            id: id.to_owned(),
            subject: subject.to_owned(),
        })
        .collect())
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
