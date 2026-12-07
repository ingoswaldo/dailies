//! Keep's merges (RV-6). Every strategy is worked out first as commit objects that no
//! branch points to, with `git merge-tree`, which touches no checkout, index or ref: so a
//! conflict changes nothing. Only then does the base branch move: by fast-forwarding the
//! main checkout, or by a ref update that checks the base branch is still where it was.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use dailies_domain::policies::keep::{ChangedPath, PathChange, Strategy};
use tempfile::TempDir;

use super::changes::ActionError;
use super::{GitError, HostEnv, git, git_if, git_untrimmed, run, run_with};

/// The oldest git Keep merges with: `git merge-tree --write-tree` came in 2.38.
const MIN_GIT: (u32, u32) = (2, 38);

/// The oldest git Keep rebases with: `git merge-tree --merge-base`, which replays a
/// rebase's commits one at a time, came in 2.40.
const MIN_GIT_REBASE: (u32, u32) = (2, 40);

/// Why Keep's git couldn't do what it needed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum MergeError {
    #[error(
        "Keep needs git {}.{} or later to {action}; this git is {found}",
        needed.0,
        needed.1
    )]
    GitTooOld {
        action: &'static str,
        needed: (u32, u32),
        found: String,
    },
    #[error("could not make a temporary index file for git")]
    TempIndex(#[source] std::io::Error),
    #[error(transparent)]
    Git(#[from] GitError),
}

/// Refuses a git too old for `strategy`: [`MIN_GIT`], or [`MIN_GIT_REBASE`] to rebase.
pub(crate) async fn check_version(
    host_env: &HostEnv,
    repo: &Path,
    strategy: Strategy,
) -> Result<(), MergeError> {
    let said = git(host_env, repo, ["--version"]).await?;
    is_new_enough(&said, strategy)
}

/// Whether `said`, what `git --version` printed, such as `git version 2.39.3 (Apple
/// Git-146)`, is new enough for `strategy`.
fn is_new_enough(said: &str, strategy: Strategy) -> Result<(), MergeError> {
    let (needed, action) = match strategy {
        Strategy::Rebase => (MIN_GIT_REBASE, "rebase"),
        Strategy::Squash | Strategy::MergeCommit => (MIN_GIT, "merge"),
    };
    let version = said
        .split_whitespace()
        .nth(2)
        .unwrap_or_default()
        .to_owned();
    let mut numbers = version.split('.').map(|part| part.parse::<u32>().ok());
    match (numbers.next().flatten(), numbers.next().flatten()) {
        (Some(major), Some(minor)) if (major, minor) >= needed => Ok(()),
        _ => Err(MergeError::GitTooOld {
            action,
            needed,
            found: version,
        }),
    }
}

/// The full hash of the commit `revision` names, or `None` when it names none.
pub(crate) async fn commit_of(
    host_env: &HostEnv,
    repo: &Path,
    revision: &str,
) -> Result<Option<String>, GitError> {
    let object = format!("{revision}^{{commit}}");
    git_if(
        host_env,
        repo,
        ["rev-parse", "--verify", "--quiet", object.as_str()],
    )
    .await
}

/// The full messages of the commits on `tip` that `base` doesn't have, oldest first,
/// merges left out.
pub(crate) async fn messages(
    host_env: &HostEnv,
    repo: &Path,
    base: &str,
    tip: &str,
) -> Result<Vec<String>, GitError> {
    let range = format!("{base}..{tip}");
    let listed = git_untrimmed(
        host_env,
        repo,
        [
            "log",
            "--reverse",
            "--no-merges",
            "--format=%B%x00",
            range.as_str(),
            "--",
        ],
    )
    .await?;
    Ok(listed
        .split('\0')
        .map(|message| message.trim_matches('\n'))
        .filter(|message| !message.is_empty())
        .map(str::to_owned)
        .collect())
}

/// The uncommitted files of a worktree, untracked ones included and ignored ones left out,
/// as a commit on its `HEAD` that no branch points to. Its index is a file of its own, so the
/// worktree's index and files stay as they are; [`commit`](Self::commit) commits that index.
#[derive(Debug)]
pub(crate) struct Snapshot {
    /// Holds the index file.
    folder: TempDir,
    pub(crate) commit: String,
}

impl Snapshot {
    /// Snapshots the uncommitted files of the worktree at `worktree`, whose `HEAD` is the
    /// commit `head`.
    pub(crate) async fn take(
        host_env: &HostEnv,
        worktree: &Path,
        head: &str,
    ) -> Result<Self, MergeError> {
        let folder = tempfile::tempdir().map_err(MergeError::TempIndex)?;
        let snapshot = Self {
            folder,
            commit: String::new(),
        };
        let index = snapshot.index();
        let envs = [("GIT_INDEX_FILE", index.as_os_str())];
        checked(host_env, worktree, &envs, &["read-tree", head]).await?;
        checked(host_env, worktree, &envs, &["add", "--all", "--", ":/"]).await?;
        let tree = checked(host_env, worktree, &envs, &["write-tree"]).await?;
        let commit = commit_tree(
            host_env,
            worktree,
            &tree,
            &[head],
            "Uncommitted session files",
            None,
        )
        .await?;
        Ok(Self { commit, ..snapshot })
    }

    fn index(&self) -> PathBuf {
        self.folder.path().join("index")
    }

    /// Commits the snapshot's files on the worktree's branch with `message`, running the
    /// repository's hooks as `git commit` does, then sets the worktree's index to the new
    /// commit. A failing hook leaves the branch, index and files as they were.
    pub(crate) async fn commit(
        &self,
        host_env: &HostEnv,
        worktree: &Path,
        message: &str,
    ) -> Result<(), ActionError> {
        let index = self.index();
        let envs = [("GIT_INDEX_FILE", index.as_os_str())];
        let args = ["commit", "--quiet", "--message", message];
        let output = run_with(host_env, worktree, &envs, &args).await?;
        if !output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let said: Vec<&str> = [stdout.trim(), stderr.trim()]
                .into_iter()
                .filter(|text| !text.is_empty())
                .collect();
            return Err(ActionError::Commit(said.join("\n")));
        }
        git(host_env, worktree, ["reset", "--quiet"]).await?;
        Ok(())
    }
}

/// Runs git with `envs` and returns its trimmed output, or fails with what it said.
async fn checked(
    host_env: &HostEnv,
    repo: &Path,
    envs: &[(&str, &OsStr)],
    args: &[&str],
) -> Result<String, GitError> {
    let output = run_with(host_env, repo, envs, args).await?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(GitError::failed(args, &output))
    }
}

/// Who made a commit and when, kept when a rebase replays it.
#[derive(Debug)]
struct Author {
    name: String,
    email: String,
    /// Git's raw form: seconds since the epoch and the time zone.
    date: String,
}

/// Makes a commit of `tree` with `parents` and `message`, as `author` or else the user,
/// that no branch points to. Returns its full hash.
async fn commit_tree(
    host_env: &HostEnv,
    repo: &Path,
    tree: &str,
    parents: &[&str],
    message: &str,
    author: Option<&Author>,
) -> Result<String, GitError> {
    let mut args = vec!["commit-tree", tree];
    for parent in parents {
        args.extend(["-p", parent]);
    }
    args.extend(["-m", message]);
    let envs: Vec<(&str, &OsStr)> = author
        .map(|author| {
            vec![
                ("GIT_AUTHOR_NAME", OsStr::new(&author.name)),
                ("GIT_AUTHOR_EMAIL", OsStr::new(&author.email)),
                ("GIT_AUTHOR_DATE", OsStr::new(&author.date)),
            ]
        })
        .unwrap_or_default();
    checked(host_env, repo, &envs, &args).await
}

/// What merging two commits gives.
enum MergeTree {
    Clean(String),
    /// The files that conflict.
    Conflicted(Vec<String>),
}

/// Merges `theirs` into `ours` as a tree, from where they split or from `merge_base`.
async fn merge_tree(
    host_env: &HostEnv,
    repo: &Path,
    ours: &str,
    theirs: &str,
    merge_base: Option<&str>,
) -> Result<MergeTree, GitError> {
    let base_option = merge_base.map(|base| format!("--merge-base={base}"));
    let mut args = vec![
        "merge-tree",
        "--write-tree",
        "--name-only",
        "--no-messages",
        "-z",
    ];
    args.extend(base_option.as_deref());
    args.extend([ours, theirs]);
    let output = run(host_env, repo, &args).await?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    // The tree, then each conflicting file, each followed by a NUL.
    let mut fields = stdout.split('\0');
    let tree = fields.next().unwrap_or_default().trim().to_owned();
    match output.status.code() {
        Some(0) => Ok(MergeTree::Clean(tree)),
        Some(1) => Ok(MergeTree::Conflicted(
            fields
                .take_while(|file| !file.is_empty())
                .map(str::to_owned)
                .collect(),
        )),
        _ => Err(GitError::failed(&args, &output)),
    }
}

/// What merging a branch into its base branch would make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Plan {
    /// The base branch's new commit, which no branch points to yet.
    Merged(String),
    /// The branch adds nothing the base branch doesn't have.
    Unchanged,
    /// These files conflict, so nothing can be merged.
    Conflict(Vec<String>),
}

/// What merging the commit `tip` into the base branch `base_name`, at the commit `base`,
/// with `strategy` makes, as commits no branch points to. `message` is a squash's; a merge
/// commit gets git's default message for merging `branch`, and a rebase keeps each
/// commit's message and author.
pub(crate) async fn plan(
    host_env: &HostEnv,
    repo: &Path,
    strategy: Strategy,
    base: &str,
    tip: &str,
    names: (&str, &str),
    message: &str,
) -> Result<Plan, GitError> {
    let (branch, base_name) = names;
    if is_ancestor(host_env, repo, tip, base).await? {
        return Ok(Plan::Unchanged);
    }
    match strategy {
        Strategy::Squash => {
            let tree = match merge_tree(host_env, repo, base, tip, None).await? {
                MergeTree::Clean(tree) => tree,
                MergeTree::Conflicted(files) => return Ok(Plan::Conflict(files)),
            };
            if tree == tree_of(host_env, repo, base).await? {
                return Ok(Plan::Unchanged);
            }
            let commit = commit_tree(host_env, repo, &tree, &[base], message, None).await?;
            Ok(Plan::Merged(commit))
        }
        Strategy::MergeCommit => {
            let tree = match merge_tree(host_env, repo, base, tip, None).await? {
                MergeTree::Clean(tree) => tree,
                MergeTree::Conflicted(files) => return Ok(Plan::Conflict(files)),
            };
            let message = format!("Merge branch '{branch}' into {base_name}");
            let commit = commit_tree(host_env, repo, &tree, &[base, tip], &message, None).await?;
            Ok(Plan::Merged(commit))
        }
        Strategy::Rebase => replay(host_env, repo, base, tip).await,
    }
}

/// Replays the commits on `tip` that `base` doesn't have, oldest first and merges left
/// out, each onto the one before, starting from `base`, as `git rebase` would. A commit
/// whose changes `base` already has is dropped.
async fn replay(host_env: &HostEnv, repo: &Path, base: &str, tip: &str) -> Result<Plan, GitError> {
    let range = format!("{base}..{tip}");
    let listed = git(
        host_env,
        repo,
        ["rev-list", "--reverse", "--no-merges", range.as_str()],
    )
    .await?;
    let mut current = base.to_owned();
    for commit in listed.lines().filter(|line| !line.is_empty()) {
        let parent = format!("{commit}^");
        let tree = match merge_tree(host_env, repo, &current, commit, Some(&parent)).await? {
            MergeTree::Clean(tree) => tree,
            MergeTree::Conflicted(files) => return Ok(Plan::Conflict(files)),
        };
        if tree == tree_of(host_env, repo, &current).await? {
            continue;
        }
        let message = git_untrimmed(host_env, repo, ["log", "-1", "--format=%B", commit]).await?;
        let author = author_of(host_env, repo, commit).await?;
        current = commit_tree(
            host_env,
            repo,
            &tree,
            &[&current],
            message.trim_end(),
            Some(&author),
        )
        .await?;
    }
    Ok(if current == base {
        Plan::Unchanged
    } else {
        Plan::Merged(current)
    })
}

async fn author_of(host_env: &HostEnv, repo: &Path, commit: &str) -> Result<Author, GitError> {
    let said = git(
        host_env,
        repo,
        [
            "log",
            "-1",
            "--date=raw",
            "--format=%an%x00%ae%x00%ad",
            commit,
        ],
    )
    .await?;
    let mut fields = said.split('\0').map(str::to_owned);
    Ok(Author {
        name: fields.next().unwrap_or_default(),
        email: fields.next().unwrap_or_default(),
        date: fields.next().unwrap_or_default(),
    })
}

async fn tree_of(host_env: &HostEnv, repo: &Path, commit: &str) -> Result<String, GitError> {
    let object = format!("{commit}^{{tree}}");
    git(host_env, repo, ["rev-parse", object.as_str()]).await
}

/// Whether `ancestor` is `descendant` or one of its ancestors.
async fn is_ancestor(
    host_env: &HostEnv,
    repo: &Path,
    ancestor: &str,
    descendant: &str,
) -> Result<bool, GitError> {
    Ok(git_if(
        host_env,
        repo,
        ["merge-base", "--is-ancestor", ancestor, descendant],
    )
    .await?
    .is_some())
}

/// Fast-forwards the branch the main checkout at `checkout` has checked out to `commit`,
/// its files and index with it, running git's hooks there as a merge does. Refused, with
/// nothing changed, unless `commit` descends from its `HEAD`.
pub(crate) async fn fast_forward(
    host_env: &HostEnv,
    checkout: &Path,
    commit: &str,
) -> Result<(), GitError> {
    git(
        host_env,
        checkout,
        ["merge", "--ff-only", "--quiet", "--no-stat", commit],
    )
    .await
    .map(drop)
}

/// Moves `branch` to `new` only if it still points at `old`. Returns false, with nothing
/// changed, when it doesn't.
pub(crate) async fn move_branch(
    host_env: &HostEnv,
    repo: &Path,
    branch: &str,
    new: &str,
    old: &str,
) -> Result<bool, GitError> {
    let reference = format!("refs/heads/{branch}");
    if commit_of(host_env, repo, &reference).await?.as_deref() != Some(old) {
        return Ok(false);
    }
    let output = run(
        host_env,
        repo,
        &["update-ref", "-m", "dailies: keep", &reference, new, old],
    )
    .await?;
    Ok(output.status.success())
}

/// Moves the branch the worktree at `worktree` has checked out to `commit`, keeping its
/// uncommitted changes, or refuses with nothing changed when they would be lost.
pub(crate) async fn reset_keeping_changes(
    host_env: &HostEnv,
    worktree: &Path,
    commit: &str,
) -> Result<(), GitError> {
    git(host_env, worktree, ["reset", "--quiet", "--keep", commit])
        .await
        .map(drop)
}

/// The paths that differ between the commits `old` and `new`, renames as a deletion and
/// an addition.
pub(crate) async fn changed_paths(
    host_env: &HostEnv,
    repo: &Path,
    old: &str,
    new: &str,
) -> Result<Vec<ChangedPath>, GitError> {
    let listed = git_untrimmed(
        host_env,
        repo,
        [
            "diff",
            "--name-status",
            "-z",
            "--no-renames",
            old,
            new,
            "--",
        ],
    )
    .await?;
    // `<status>\0<path>\0` for each path.
    let fields: Vec<&str> = listed.split('\0').collect();
    Ok(fields
        .chunks(2)
        .filter_map(|pair| match pair {
            [status, path] if !path.is_empty() => Some(ChangedPath {
                path: (*path).to_owned(),
                change: match status.as_bytes().first() {
                    Some(b'A') => PathChange::Added,
                    Some(b'D') => PathChange::Deleted,
                    _ => PathChange::Modified,
                },
            }),
            _ => None,
        })
        .collect())
}

/// The short form of `commit`.
pub(crate) async fn short(
    host_env: &HostEnv,
    repo: &Path,
    commit: &str,
) -> Result<String, GitError> {
    git(host_env, repo, ["rev-parse", "--short", commit]).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_2_38_merges_and_git_2_40_also_rebases() {
        let apple = "git version 2.39.3 (Apple Git-146)";
        for strategy in [Strategy::Squash, Strategy::MergeCommit] {
            assert!(is_new_enough(apple, strategy).is_ok(), "{strategy}");
            assert!(is_new_enough("git version 2.38.0", strategy).is_ok());
        }
        for said in [
            "git version 2.40.0",
            "git version 2.56.1",
            "git version 3.0.0",
        ] {
            assert!(is_new_enough(said, Strategy::Rebase).is_ok(), "{said}");
        }
    }

    #[test]
    fn an_older_git_is_refused_naming_the_version_needed() {
        let merging = is_new_enough("git version 2.37.1", Strategy::Squash).unwrap_err();
        let rebasing =
            is_new_enough("git version 2.39.3 (Apple Git-146)", Strategy::Rebase).unwrap_err();

        assert_eq!(
            merging.to_string(),
            "Keep needs git 2.38 or later to merge; this git is 2.37.1"
        );
        assert_eq!(
            rebasing.to_string(),
            "Keep needs git 2.40 or later to rebase; this git is 2.39.3"
        );
    }
}
