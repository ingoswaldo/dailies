//! Pushing a branch (RV-8): its upstream, the repository's remotes, the commits a remote
//! lacks as the last fetch left it, and the push itself. Nothing here fetches or forces.

use std::path::Path;

use super::{GitError, HostEnv, git, run};

/// A branch's upstream, as its config names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Upstream {
    /// The remote, or `.` for a local branch.
    pub(crate) remote: String,
    /// The branch on the remote, such as `refs/heads/feat-x`.
    pub(crate) merge: String,
    /// The remote-tracking branch, such as `refs/remotes/origin/feat-x`.
    pub(crate) tracking: String,
}

/// The upstream of the local `branch` of `repo`, or `None` when it has none.
pub(crate) async fn upstream(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
) -> Result<Option<Upstream>, GitError> {
    let reference = format!("refs/heads/{branch}");
    let listed = git(
        host_env,
        repo,
        [
            "for-each-ref",
            "--format=%(upstream:remotename)%00%(upstream:remoteref)%00%(upstream)",
            reference.as_str(),
        ],
    )
    .await?;
    let mut fields = listed.split('\0');
    Ok(match (fields.next(), fields.next(), fields.next()) {
        (Some(remote), Some(merge), Some(tracking)) if !remote.is_empty() && !merge.is_empty() => {
            Some(Upstream {
                remote: remote.to_owned(),
                merge: merge.to_owned(),
                tracking: tracking.to_owned(),
            })
        }
        _ => None,
    })
}

/// What a branch's commits are counted against.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Against<'a> {
    /// A remote-tracking branch, such as the branch's upstream.
    Tracking(&'a str),
    /// Every remote-tracking branch of this remote.
    Remote(&'a str),
    /// Every remote-tracking branch of every remote.
    AnyRemote,
}

/// How many commits of the local `branch` aren't in `against`, as the last fetch left it.
pub(crate) async fn commits_missing(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
    against: Against<'_>,
) -> Result<u32, GitError> {
    let branch = format!("refs/heads/{branch}");
    let not = match against {
        Against::Tracking(tracking) => tracking.to_owned(),
        Against::Remote(remote) => format!("--remotes={remote}"),
        Against::AnyRemote => "--remotes".to_owned(),
    };
    let counted = git(
        host_env,
        repo,
        [
            "rev-list",
            "--count",
            branch.as_str(),
            "--not",
            not.as_str(),
        ],
    )
    .await?;
    counted.parse().map_err(|_| GitError::Failed {
        args: "rev-list --count".to_owned(),
        stderr: format!("unexpected output: {counted}"),
    })
}

/// Pushes the local `branch` of `repo` to `destination` (such as `refs/heads/feat-x`) on
/// `remote`, setting it as the branch's upstream. Never forces, so the remote refuses
/// anything but a fast-forward; the repository's `pre-push` hook runs.
pub(crate) async fn push(
    host_env: &HostEnv,
    repo: &Path,
    remote: &str,
    branch: &str,
    destination: &str,
) -> Result<(), PushError> {
    // No `+`: a refspec that has one forces, whatever the options say.
    let refspec = format!("refs/heads/{branch}:{destination}");
    let output = run(
        host_env,
        repo,
        &["push", "--set-upstream", remote, refspec.as_str()],
    )
    .await?;
    if output.status.success() {
        return Ok(());
    }
    let mut said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !said.is_empty() && !stderr.trim().is_empty() {
        said.push('\n');
    }
    said.push_str(stderr.trim());
    Err(PushError::Refused(said))
}

/// Why a push failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum PushError {
    /// Git's own words: the remote rejected it, a hook failed, or the remote couldn't be
    /// reached.
    #[error("{0}")]
    Refused(String),
    #[error(transparent)]
    Git(#[from] GitError),
}
