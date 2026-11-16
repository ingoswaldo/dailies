//! A checkout's changes (RV-1, RV-2): the files that differ from `HEAD` or from where a
//! branch split from its base, one file's diff, and staging, discarding and committing.
//! Reads pass `--no-optional-locks`, so reading never writes the index: an agent using git
//! isn't locked out, and the file watcher doesn't see Dailies' own reads.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use dailies_domain::changes::{ChangedFile, FileKind, LineCounts, StagingState};
use tokio::io::AsyncReadExt;

use super::{GitError, HostEnv, git, git_if, git_untrimmed, run, shown};

/// The tree git compares with before a repository's first commit.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// The first bytes of a file git looks at to tell whether it is binary.
const BINARY_PROBE: usize = 8000;

/// What `git diff` writes is read the same whatever the user's config says.
const DIFF_OPTIONS: &[&str] = &[
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--find-renames",
];

/// The commit the uncommitted changes are counted from: `HEAD`, or the empty tree before
/// the first commit.
pub(crate) async fn head_or_empty(host_env: &HostEnv, checkout: &Path) -> Result<String, GitError> {
    Ok(git_if(
        host_env,
        checkout,
        ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
    )
    .await?
    .unwrap_or_else(|| EMPTY_TREE.to_owned()))
}

/// The commit where the checkout's `HEAD` split from the local branch `base`, or `None` when
/// `base` no longer exists.
pub(crate) async fn merge_base(
    host_env: &HostEnv,
    checkout: &Path,
    base: &str,
) -> Result<Option<String>, GitError> {
    if !super::branch_exists(host_env, checkout, base).await? {
        return Ok(None);
    }
    let base = format!("refs/heads/{base}");
    git_if(host_env, checkout, ["merge-base", base.as_str(), "HEAD"]).await
}

/// The uncommitted changes of the checkout: staged, unstaged and untracked files, ignored
/// ones left out, each with its staging state, sorted by path.
pub(crate) async fn uncommitted(
    host_env: &HostEnv,
    checkout: &Path,
) -> Result<Vec<ChangedFile>, GitError> {
    let status = read(
        host_env,
        checkout,
        [
            "status",
            "--porcelain=v2",
            "-z",
            "--untracked-files=all",
            "--find-renames",
        ],
    )
    .await?;
    let head = head_or_empty(host_env, checkout).await?;
    let counts = numstat(host_env, checkout, &head).await?;
    let mut files = Vec::new();
    for entry in parse_status(&status) {
        let lines = if entry.kind == FileKind::Untracked {
            untracked_counts(&checkout.join(&entry.path)).await
        } else {
            counts
                .get(entry.path.as_str())
                .copied()
                .unwrap_or(LineCounts::Text {
                    added: 0,
                    removed: 0,
                })
        };
        files.push(ChangedFile {
            path: entry.path,
            old_path: entry.old_path,
            kind: entry.kind,
            lines,
            staging: Some(entry.staging),
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// Everything in the checkout that differs from `since`, untracked files included and
/// ignored ones left out, sorted by path.
pub(crate) async fn changed_since(
    host_env: &HostEnv,
    checkout: &Path,
    since: &str,
) -> Result<Vec<ChangedFile>, GitError> {
    let names = read(
        host_env,
        checkout,
        ["diff", "--name-status", "-z", "--find-renames", since, "--"],
    )
    .await?;
    let counts = numstat(host_env, checkout, since).await?;
    let mut files: BTreeMap<String, ChangedFile> = BTreeMap::new();
    for (status, old_path, path) in parse_name_status(&names) {
        let kind = match status.as_bytes().first() {
            Some(b'A') => FileKind::Added,
            Some(b'D') => FileKind::Deleted,
            Some(b'R') => FileKind::Renamed,
            _ => FileKind::Modified,
        };
        let lines = counts
            .get(path.as_str())
            .copied()
            .unwrap_or(LineCounts::Text {
                added: 0,
                removed: 0,
            });
        files.insert(
            path.clone(),
            ChangedFile {
                path,
                old_path,
                kind,
                lines,
                staging: None,
            },
        );
    }
    for path in untracked(host_env, checkout).await? {
        if files.contains_key(&path) {
            continue;
        }
        let lines = untracked_counts(&checkout.join(&path)).await;
        files.insert(
            path.clone(),
            ChangedFile {
                path,
                old_path: None,
                kind: FileKind::Untracked,
                lines,
                staging: None,
            },
        );
    }
    Ok(files.into_values().collect())
}

/// What `git diff` writes for `file` between `since` and the checkout as it is now; an
/// untracked file is all added.
pub(crate) async fn file_diff(
    host_env: &HostEnv,
    checkout: &Path,
    since: &str,
    file: &ChangedFile,
) -> Result<String, GitError> {
    let mut args: Vec<&str> = vec!["diff"];
    args.extend(DIFF_OPTIONS);
    if file.kind == FileKind::Untracked {
        args.extend(["--no-index", "--", "/dev/null", file.path.as_str()]);
    } else {
        args.extend([since, "--"]);
        args.extend(file.old_path.as_deref());
        args.push(&file.path);
    }
    // `--no-index` exits 1 when the files differ, which they always do here.
    let output = run(host_env, checkout, &with_read_options(&args)).await?;
    match output.status.code() {
        Some(0 | 1) => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
        _ => Err(GitError::failed(&args, &output)),
    }
}

/// A commit, with who made it and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LoggedCommit {
    /// The abbreviated hash.
    pub(crate) id: String,
    pub(crate) subject: String,
    pub(crate) author: String,
    /// Seconds since the Unix epoch.
    pub(crate) time: i64,
}

/// The commits `git log <range>` lists, newest first.
pub(crate) async fn log(
    host_env: &HostEnv,
    repo: &Path,
    range: &[&str],
) -> Result<Vec<LoggedCommit>, GitError> {
    let mut args = vec!["log", "--format=%h%x00%s%x00%an%x00%at%x00"];
    args.extend(range);
    args.push("--");
    let listed = read(host_env, repo, args).await?;
    let mut fields = listed
        .split('\0')
        .map(|field| field.trim_start_matches('\n'));
    let mut commits = Vec::new();
    while let (Some(id), Some(subject), Some(author), Some(time)) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    {
        if id.is_empty() {
            break;
        }
        commits.push(LoggedCommit {
            id: id.to_owned(),
            subject: subject.to_owned(),
            author: author.to_owned(),
            time: time.parse().unwrap_or_default(),
        });
    }
    Ok(commits)
}

/// How many of `paths`, relative to the checkout and each different, git ignores. A
/// tracked file never is.
pub(crate) async fn ignored_count(
    host_env: &HostEnv,
    checkout: &Path,
    paths: &[String],
) -> Result<usize, GitError> {
    if paths.is_empty() {
        return Ok(0);
    }
    let mut args = vec!["check-ignore", "--"];
    args.extend(paths.iter().map(String::as_str));
    // One line for each path it ignores, quoted when the path is unusual; exits 1 when it
    // ignores none.
    let listed = git_untrimmed_if(host_env, checkout, &args).await?;
    Ok(listed.unwrap_or_default().lines().count())
}

/// The checkout's own git folder, where its index and `HEAD` are, and the folder its
/// branches are in, which a worktree shares with the main checkout. Both absolute.
pub(crate) async fn git_dirs(
    host_env: &HostEnv,
    checkout: &Path,
) -> Result<(PathBuf, PathBuf), GitError> {
    let dirs = git(
        host_env,
        checkout,
        [
            "rev-parse",
            "--path-format=absolute",
            "--absolute-git-dir",
            "--git-common-dir",
        ],
    )
    .await?;
    let mut lines = dirs.lines().map(PathBuf::from);
    match (lines.next(), lines.next()) {
        (Some(own), Some(common)) => Ok((own, common)),
        _ => Err(GitError::Failed {
            args: "rev-parse --absolute-git-dir --git-common-dir".to_owned(),
            stderr: format!("unexpected output: {dirs}"),
        }),
    }
}

/// Stages `paths`, relative to the checkout, or every change when `None`: their changes,
/// deletions and new files go into the index.
pub(crate) async fn stage(
    host_env: &HostEnv,
    checkout: &Path,
    paths: Option<&[String]>,
) -> Result<(), ActionError> {
    let pathspecs = pathspecs(paths);
    let mut args = vec!["add", "--all", "--"];
    args.extend(pathspecs.iter().map(String::as_str));
    act(host_env, checkout, &args).await
}

/// `paths` for git to take each exactly as it is written, never as a pattern, so a file
/// named `pages/[id].vue` doesn't also match `pages/i.vue`; or the whole checkout when
/// `None`.
fn pathspecs<S: AsRef<str>>(paths: Option<&[S]>) -> Vec<String> {
    match paths {
        Some(paths) => paths
            .iter()
            .map(|path| format!(":(literal){}", path.as_ref()))
            .collect(),
        None => vec![":/".to_owned()],
    }
}

/// Takes `paths`, or every change when `None`, out of the index, leaving the working tree
/// as it is.
pub(crate) async fn unstage(
    host_env: &HostEnv,
    checkout: &Path,
    paths: Option<&[String]>,
) -> Result<(), ActionError> {
    let has_head = head_or_empty(host_env, checkout).await? != EMPTY_TREE;
    let pathspecs = pathspecs(paths);
    let mut args: Vec<&str> = if has_head {
        vec!["reset", "--quiet", "--"]
    } else {
        // Before the first commit, the index has only new files to take out.
        vec!["rm", "--cached", "-r", "--quiet", "--ignore-unmatch", "--"]
    };
    args.extend(pathspecs.iter().map(String::as_str));
    act(host_env, checkout, &args).await
}

/// Returns each of `files`, uncommitted changes, to `HEAD`: a tracked file's index and
/// working tree go back to `HEAD`, a new file leaves the index and the disk, a rename's old
/// path comes back and its new path goes, and an untracked file is deleted.
pub(crate) async fn discard(
    host_env: &HostEnv,
    checkout: &Path,
    files: &[ChangedFile],
) -> Result<(), ActionError> {
    let mut restore = Vec::new();
    let mut remove = Vec::new();
    let mut delete = Vec::new();
    for file in files {
        match file.kind {
            FileKind::Modified | FileKind::Deleted => restore.push(file.path.as_str()),
            FileKind::Added => remove.push(file.path.as_str()),
            FileKind::Renamed => {
                remove.push(file.path.as_str());
                restore.extend(file.old_path.as_deref());
            }
            FileKind::Untracked => delete.push(file.path.as_str()),
        }
    }
    if !remove.is_empty() {
        let pathspecs = pathspecs(Some(&remove));
        let mut args = vec!["rm", "--force", "--quiet", "--ignore-unmatch", "--"];
        args.extend(pathspecs.iter().map(String::as_str));
        act(host_env, checkout, &args).await?;
    }
    if !restore.is_empty() {
        let pathspecs = pathspecs(Some(&restore));
        let mut args = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
        args.extend(pathspecs.iter().map(String::as_str));
        act(host_env, checkout, &args).await?;
    }
    for path in remove.iter().chain(&delete) {
        delete_file(checkout, path)
            .await
            .map_err(|source| ActionError::Delete {
                path: (*path).to_owned(),
                source,
            })?;
    }
    Ok(())
}

/// Whether the index holds changes to commit.
pub(crate) async fn has_staged(host_env: &HostEnv, checkout: &Path) -> Result<bool, GitError> {
    let head = head_or_empty(host_env, checkout).await?;
    let same = git_if(
        host_env,
        checkout,
        [
            "--no-optional-locks",
            "diff",
            "--cached",
            "--quiet",
            head.as_str(),
            "--",
        ],
    )
    .await?;
    Ok(same.is_none())
}

/// Commits what is staged with `message`, running the repository's hooks, as the user's
/// git identity, on the branch the checkout has. Returns the new commit's short hash.
pub(crate) async fn commit(
    host_env: &HostEnv,
    checkout: &Path,
    message: &str,
) -> Result<String, ActionError> {
    let args = ["commit", "--quiet", "--message", message];
    check_not_busy(host_env, checkout).await?;
    let output = run(host_env, checkout, &args).await?;
    if !output.status.success() {
        let mut said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let stderr = String::from_utf8_lossy(&output.stderr);
        if is_busy(&stderr) {
            return Err(ActionError::Busy);
        }
        if !said.is_empty() && !stderr.trim().is_empty() {
            said.push('\n');
        }
        said.push_str(stderr.trim());
        return Err(ActionError::Commit(said));
    }
    Ok(super::short_head(host_env, checkout).await?)
}

/// Why staging, discarding or committing failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ActionError {
    #[error("git is busy in this checkout, probably the agent running git: try again")]
    Busy,
    #[error("the commit failed: {0}")]
    Commit(String),
    #[error("could not delete {path}")]
    Delete {
        path: String,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Git(#[from] GitError),
}

/// Runs the git action `args`, refusing it while another git holds the index.
async fn act(host_env: &HostEnv, checkout: &Path, args: &[&str]) -> Result<(), ActionError> {
    check_not_busy(host_env, checkout).await?;
    let output = run(host_env, checkout, args).await?;
    if output.status.success() {
        Ok(())
    } else if is_busy(&String::from_utf8_lossy(&output.stderr)) {
        Err(ActionError::Busy)
    } else {
        Err(GitError::failed(args, &output).into())
    }
}

/// Refuses while the index is locked: another git is changing it.
async fn check_not_busy(host_env: &HostEnv, checkout: &Path) -> Result<(), ActionError> {
    let (own, _) = git_dirs(host_env, checkout).await?;
    if tokio::fs::try_exists(own.join("index.lock"))
        .await
        .unwrap_or(false)
    {
        Err(ActionError::Busy)
    } else {
        Ok(())
    }
}

/// Whether git said it couldn't take the index's lock.
fn is_busy(stderr: &str) -> bool {
    stderr.contains("index.lock")
}

/// Deletes `path` in `checkout`, if it is still there, and nothing else: not even a folder
/// it leaves empty.
async fn delete_file(checkout: &Path, path: &str) -> io::Result<()> {
    match tokio::fs::remove_file(checkout.join(path)).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// The untracked files of the checkout, ignored ones left out.
async fn untracked(host_env: &HostEnv, checkout: &Path) -> Result<Vec<String>, GitError> {
    let listed = read(
        host_env,
        checkout,
        [
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--full-name",
        ],
    )
    .await?;
    Ok(listed
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect())
}

/// The lines each tracked file adds and removes between `since` and the working tree, by
/// its path now.
async fn numstat(
    host_env: &HostEnv,
    checkout: &Path,
    since: &str,
) -> Result<HashMap<String, LineCounts>, GitError> {
    let stat = read(
        host_env,
        checkout,
        ["diff", "--numstat", "-z", "--find-renames", since, "--"],
    )
    .await?;
    Ok(parse_numstat(&stat))
}

/// The lines of an untracked file, all added, or binary as git would judge it: a zero byte
/// in its first bytes. Read a piece at a time, so a large file isn't held whole. A file
/// that can't be read counts no lines.
async fn untracked_counts(file: &Path) -> LineCounts {
    count_lines(file).await.unwrap_or(LineCounts::Text {
        added: 0,
        removed: 0,
    })
}

async fn count_lines(file: &Path) -> io::Result<LineCounts> {
    let mut file = tokio::fs::File::open(file).await?;
    let mut buffer = vec![0; 64 * 1024];
    let (mut lines, mut read_so_far, mut last) = (0_usize, 0_usize, None);
    loop {
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        let piece = &buffer[..read];
        if read_so_far < BINARY_PROBE && piece[..read.min(BINARY_PROBE - read_so_far)].contains(&0)
        {
            return Ok(LineCounts::Binary);
        }
        #[expect(
            clippy::naive_bytecount,
            reason = "counted once per untracked file; not worth a crate"
        )]
        let newlines = piece.iter().filter(|&&byte| byte == b'\n').count();
        lines += newlines;
        read_so_far += read;
        last = piece.last().copied();
    }
    if last.is_some_and(|byte| byte != b'\n') {
        lines += 1;
    }
    Ok(LineCounts::Text {
        added: u32::try_from(lines).unwrap_or(u32::MAX),
        removed: 0,
    })
}

/// `git --no-optional-locks <args>`, its output as git wrote it.
async fn read<I, S>(host_env: &HostEnv, checkout: &Path, args: I) -> Result<String, GitError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args: Vec<S> = args.into_iter().collect();
    let mut all: Vec<&OsStr> = vec![OsStr::new("--no-optional-locks")];
    all.extend(args.iter().map(AsRef::as_ref));
    git_untrimmed(host_env, checkout, all).await
}

/// `args` after `--no-optional-locks`.
fn with_read_options<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let mut all = vec!["--no-optional-locks"];
    all.extend(args);
    all
}

/// Like `git_if`, but the output untrimmed.
async fn git_untrimmed_if(
    host_env: &HostEnv,
    checkout: &Path,
    args: &[&str],
) -> Result<Option<String>, GitError> {
    let output = run(host_env, checkout, args).await?;
    match output.status.code() {
        Some(0) => Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned())),
        Some(1) => Ok(None),
        _ => Err(GitError::Failed {
            args: shown(args),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        }),
    }
}

/// One file `git status --porcelain=v2` lists.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StatusEntry {
    path: String,
    old_path: Option<String>,
    kind: FileKind,
    staging: StagingState,
}

/// The files of `git status --porcelain=v2 -z`, ignored ones left out.
fn parse_status(status: &str) -> Vec<StatusEntry> {
    let mut records = status.split('\0');
    let mut entries = Vec::new();
    while let Some(record) = records.next() {
        let (path, xy, old_path) = match record.as_bytes().first() {
            // `1 XY sub mH mI mW hH hI path`
            Some(b'1') => match record.splitn(9, ' ').collect::<Vec<_>>().as_slice() {
                [_, xy, .., path] => (*path, *xy, None),
                _ => continue,
            },
            // `2 XY sub mH mI mW hH hI Xscore path`, then the old path.
            Some(b'2') => match record.splitn(10, ' ').collect::<Vec<_>>().as_slice() {
                [_, xy, .., path] => (*path, *xy, records.next()),
                _ => continue,
            },
            // `u XY sub m1 m2 m3 mW h1 h2 h3 path`: a conflict, which counts as modified.
            Some(b'u') => match record.splitn(11, ' ').collect::<Vec<_>>().as_slice() {
                [_, _, .., path] => (*path, "..", None),
                _ => continue,
            },
            Some(b'?') => match record.get(2..) {
                Some(path) => {
                    entries.push(StatusEntry {
                        path: path.to_owned(),
                        old_path: None,
                        kind: FileKind::Untracked,
                        staging: StagingState::Unstaged,
                    });
                    continue;
                }
                None => continue,
            },
            _ => continue,
        };
        let mut letters = xy.chars();
        let (index, worktree) = (letters.next().unwrap_or('.'), letters.next().unwrap_or('.'));
        let kind = if index == 'R' || worktree == 'R' {
            FileKind::Renamed
        } else if index == 'A' || worktree == 'A' {
            FileKind::Added
        } else if index == 'D' || worktree == 'D' {
            FileKind::Deleted
        } else {
            FileKind::Modified
        };
        let staging = match (index != '.', worktree != '.') {
            (true, true) => StagingState::Partly,
            (true, false) => StagingState::Staged,
            (false, _) => StagingState::Unstaged,
        };
        entries.push(StatusEntry {
            path: path.to_owned(),
            old_path: old_path.map(str::to_owned),
            kind,
            staging,
        });
    }
    entries
}

/// The entries of `git diff --name-status -z`: the status letters, the old path of a rename
/// or copy, and the path.
fn parse_name_status(names: &str) -> Vec<(String, Option<String>, String)> {
    let mut fields = names.split('\0').filter(|field| !field.is_empty());
    let mut entries = Vec::new();
    while let Some(status) = fields.next() {
        let first = fields.next();
        let entry = match status.as_bytes().first() {
            Some(b'R') => first
                .zip(fields.next())
                .map(|(old, new)| (status.to_owned(), Some(old.to_owned()), new.to_owned())),
            // A copy leaves its source as it was: the new path is added.
            Some(b'C') => fields
                .next()
                .map(|new| ("A".to_owned(), None, new.to_owned())),
            _ => first.map(|path| (status.to_owned(), None, path.to_owned())),
        };
        entries.extend(entry);
    }
    entries
}

/// The counts of `git diff --numstat -z`, by path now; a rename is `added removed`, then an
/// empty path, then its old and new paths.
fn parse_numstat(stat: &str) -> HashMap<String, LineCounts> {
    let mut fields = stat.split('\0');
    let mut counts = HashMap::new();
    while let Some(field) = fields.next() {
        let mut parts = field.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let path = if path.is_empty() {
            let _old = fields.next();
            match fields.next() {
                Some(new) => new,
                None => continue,
            }
        } else {
            path
        };
        let lines = match (added.parse(), removed.parse()) {
            (Ok(added), Ok(removed)) => LineCounts::Text { added, removed },
            _ => LineCounts::Binary,
        };
        counts.insert(path.to_owned(), lines);
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reads_kinds_staging_and_renames() {
        let status = "1 .M N... 100644 100644 100644 a a README.md\0\
                      1 MM N... 100644 100644 100644 a b both.txt\0\
                      1 A. N... 000000 100644 100644 0 b new file.txt\0\
                      1 D. N... 100644 000000 000000 a 0 gone.txt\0\
                      2 R. N... 100644 100644 100644 a a R100 moved.txt\0was.txt\0\
                      ? notes/todo.txt\0";

        let entries = parse_status(status);

        let read: Vec<_> = entries
            .iter()
            .map(|entry| {
                (
                    entry.path.as_str(),
                    entry.old_path.as_deref(),
                    entry.kind,
                    entry.staging,
                )
            })
            .collect();
        assert_eq!(
            read,
            [
                (
                    "README.md",
                    None,
                    FileKind::Modified,
                    StagingState::Unstaged
                ),
                ("both.txt", None, FileKind::Modified, StagingState::Partly),
                ("new file.txt", None, FileKind::Added, StagingState::Staged),
                ("gone.txt", None, FileKind::Deleted, StagingState::Staged),
                (
                    "moved.txt",
                    Some("was.txt"),
                    FileKind::Renamed,
                    StagingState::Staged
                ),
                (
                    "notes/todo.txt",
                    None,
                    FileKind::Untracked,
                    StagingState::Unstaged
                ),
            ]
        );
    }

    #[test]
    fn numstat_reads_counts_binaries_and_renames_by_their_new_path() {
        let stat = "3\t1\tREADME.md\0-\t-\tlogo.png\x000\t0\t\0was.txt\0moved.txt\0";

        let counts = parse_numstat(stat);

        assert_eq!(
            counts["README.md"],
            LineCounts::Text {
                added: 3,
                removed: 1
            }
        );
        assert_eq!(counts["logo.png"], LineCounts::Binary);
        assert_eq!(
            counts["moved.txt"],
            LineCounts::Text {
                added: 0,
                removed: 0
            }
        );
        assert_eq!(counts.len(), 3);
    }
}
