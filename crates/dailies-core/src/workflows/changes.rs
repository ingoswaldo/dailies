//! A session's changes (RV-1, RV-2): reading its uncommitted changes and branch changes,
//! one file's diff, staging, discarding and committing, and watching its checkout so a
//! changes-updated event follows each change.
//!
//! Dailies changes a checkout here only when the user asks, through one of the actions; a
//! single session's main checkout is otherwise only read (ADR-0004).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use dailies_domain::changes::{
    ChangedFile, ChangesKind, DIFF_LINE_LIMIT, LineCounts, PathRefused, StagingState, listed_paths,
    parse_diff,
};
use dailies_domain::events::ChangesEvent;
use dailies_domain::naming::SessionRef;
use dailies_domain::session::{SessionId, SetupState};
use tracing::{debug, info, warn};

use crate::api::{ApiError, Chain, ErrorKind};
use crate::app::Core;
use crate::events::EventBus;
use crate::git::GitError;
use crate::git::changes::{self as git, ActionError};
use crate::host::env::HostEnv;
use crate::store::{SessionEntry, SessionRow, SingleRow};
use crate::view_models::{ChangesView, CommittedView, DiffView};
use crate::watch::{FolderWatch, Recursion};

/// The paths checked against the ignore rules in one `git check-ignore`.
const IGNORE_BATCH: usize = 500;

/// Where a session's changes are.
#[derive(Debug, Clone)]
pub(crate) struct Checkout {
    id: SessionId,
    reference: SessionRef,
    /// A worktree session's worktree, or a single session's main checkout.
    path: PathBuf,
    place: Place,
}

/// Whose checkout it is.
#[derive(Debug, Clone)]
enum Place {
    /// A worktree session's worktree, which has branch changes too.
    Worktree {
        branch: String,
        base: String,
        /// Why the session is broken, when it is.
        broken: Option<String>,
        /// The session is still being set up.
        creating: bool,
    },
    /// A single session's main checkout: uncommitted changes only.
    MainCheckout,
}

impl Checkout {
    pub(crate) fn of(entry: &SessionEntry) -> Self {
        match entry {
            SessionEntry::Worktree(record) => Self::of_worktree(&record.row),
            SessionEntry::Single(row) => Self::of_single(row),
        }
    }

    /// A worktree session's worktree.
    pub(crate) fn of_worktree(row: &SessionRow) -> Self {
        Self {
            id: row.id,
            reference: row.reference(),
            path: row.worktree.clone(),
            place: Place::Worktree {
                branch: row.branch.clone(),
                base: row.base_branch.clone(),
                broken: row.broken.clone(),
                creating: row.setup == SetupState::Creating,
            },
        }
    }

    /// A single session's main checkout.
    pub(crate) fn of_single(row: &SingleRow) -> Self {
        Self {
            id: row.id,
            reference: row.reference(),
            path: row.project.path.clone(),
            place: Place::MainCheckout,
        }
    }

    pub(crate) fn reference(&self) -> &SessionRef {
        &self.reference
    }

    /// A worktree session's worktree, or a single session's main checkout.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The branch its commits go on: a worktree session's session branch, or the main
    /// checkout's current branch; `None` when that branch is gone or `HEAD` is detached.
    pub(crate) async fn branch(&self, host_env: &HostEnv) -> Result<Option<String>, GitError> {
        match &self.place {
            Place::Worktree { branch, .. } => {
                Ok(crate::git::branch_exists(host_env, &self.path, branch)
                    .await?
                    .then(|| branch.clone()))
            }
            Place::MainCheckout => crate::git::current_branch(host_env, &self.path).await,
        }
    }

    /// A worktree session's base branch.
    fn base(&self) -> Option<&str> {
        match &self.place {
            Place::Worktree { base, .. } => Some(base),
            Place::MainCheckout => None,
        }
    }

    /// Why the checkout's changes can't be read: the session is broken, or its checkout is
    /// missing.
    pub(crate) async fn problem(&self) -> Option<String> {
        if let Place::Worktree {
            broken: Some(broken),
            ..
        } = &self.place
        {
            return Some(format!("{} is broken: {broken}", self.reference));
        }
        if tokio::fs::try_exists(&self.path).await.unwrap_or(true) {
            return None;
        }
        let path = self.path.display();
        Some(match &self.place {
            Place::Worktree { creating: true, .. } => format!(
                "{} is still being set up, and its worktree isn't there yet",
                self.reference
            ),
            Place::Worktree { .. } => {
                format!("the worktree of {}, {path}, is missing", self.reference)
            }
            Place::MainCheckout => format!(
                "the main checkout of {}, {path}, is missing",
                self.reference.project
            ),
        })
    }

    /// Refuses branch changes of a single session.
    fn check_kind(&self, kind: ChangesKind) -> Result<(), ApiError> {
        if kind == ChangesKind::Branch && self.base().is_none() {
            return Err(ApiError::invalid(format!(
                "{} is a single session: it works in the main checkout, on its current branch, \
                 so it has only uncommitted changes",
                self.reference
            )));
        }
        Ok(())
    }

    /// The commit the uncommitted changes are counted from.
    async fn head(&self, host_env: &HostEnv) -> Result<String, ApiError> {
        git::head_or_empty(host_env, &self.path)
            .await
            .map_err(|error| self.failed(&error))
    }

    /// The uncommitted changes.
    async fn uncommitted(&self, host_env: &HostEnv) -> Result<Vec<ChangedFile>, ApiError> {
        git::uncommitted(host_env, &self.path)
            .await
            .map_err(|error| self.failed(&error))
    }

    /// A worktree session's branch changes, and the commit they run from; `None` for a
    /// single session.
    async fn branch_changes(&self, host_env: &HostEnv) -> Result<Option<BranchChanges>, ApiError> {
        let Some(base) = self.base() else {
            return Ok(None);
        };
        let since = git::merge_base(host_env, &self.path, base)
            .await
            .map_err(|error| self.failed(&error))?;
        let Some(since) = since else {
            return Ok(Some(BranchChanges::NoBase(format!(
                "the base branch {base} of {} no longer exists, so there are no branch changes \
                 to show; the uncommitted changes still are",
                self.reference
            ))));
        };
        let files = git::changed_since(host_env, &self.path, &since)
            .await
            .map_err(|error| self.failed(&error))?;
        Ok(Some(BranchChanges::Files { since, files }))
    }

    /// How many files each view lists: the branch changes `None` for a single session, or
    /// when its base branch is gone.
    async fn counts(&self, host_env: &HostEnv) -> Result<(u32, Option<u32>), ApiError> {
        let uncommitted = self.uncommitted(host_env).await?;
        let branch = self.branch_changes(host_env).await?;
        Ok((
            count(uncommitted.len()),
            branch.and_then(|branch| branch.count()),
        ))
    }

    /// The uncommitted files an action takes: each of `requested`, which must all be
    /// listed, or every one when `requested` is `None`.
    async fn listed(
        &self,
        host_env: &HostEnv,
        requested: Option<&[String]>,
    ) -> Result<Vec<ChangedFile>, ApiError> {
        if let Some(problem) = self.problem().await {
            return Err(ApiError::conflict(problem));
        }
        let files = self.uncommitted(host_env).await?;
        let Some(requested) = requested else {
            return Ok(files);
        };
        let names: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        let taken = listed_paths(requested, &names).map_err(|refused| self.refused(&refused))?;
        Ok(files
            .into_iter()
            .filter(|file| taken.iter().any(|path| path.as_str() == file.path))
            .collect())
    }

    fn refused(&self, refused: &PathRefused) -> ApiError {
        ApiError::invalid(format!(
            "{}: {refused}; nothing was changed",
            self.reference
        ))
    }

    fn failed(&self, error: &(dyn std::error::Error + 'static)) -> ApiError {
        ApiError::failed(
            format!("could not read the changes of {}", self.reference),
            error,
        )
    }
}

/// A worktree session's branch changes.
#[derive(Debug)]
enum BranchChanges {
    /// What changed `since` the commit where the branch split from its base branch.
    Files {
        since: String,
        files: Vec<ChangedFile>,
    },
    /// The base branch is gone, with what to say about it.
    NoBase(String),
}

impl BranchChanges {
    fn count(&self) -> Option<u32> {
        match self {
            Self::Files { files, .. } => Some(count(files.len())),
            Self::NoBase(_) => None,
        }
    }
}

/// The `kind` view of the changes of the session `reference` names.
pub(crate) async fn view(
    core: &Core,
    reference: &SessionRef,
    kind: ChangesKind,
) -> Result<ChangesView, ApiError> {
    let checkout = Checkout::of(&core.entry(reference).await?);
    let host_env = &core.host_env;
    let mut view = ChangesView {
        session: reference.to_string(),
        view: kind.into(),
        base_branch: checkout.base().map(str::to_owned),
        files: Vec::new(),
        added: 0,
        removed: 0,
        uncommitted_count: 0,
        branch_count: None,
        staged_count: 0,
        commits: Vec::new(),
        live: false,
        problem: None,
        push: None,
    };
    checkout.check_kind(kind)?;
    if let Some(problem) = checkout.problem().await {
        view.problem = Some(problem);
        return Ok(view);
    }
    view.live = core.watches.is_watching(checkout.id);
    view.push = super::push::state(host_env, &checkout).await;
    let uncommitted = checkout.uncommitted(host_env).await?;
    let branch = checkout.branch_changes(host_env).await?;
    view.uncommitted_count = count(uncommitted.len());
    view.staged_count = count(
        uncommitted
            .iter()
            .filter(|file| {
                file.staging
                    .is_some_and(|state| state != StagingState::Unstaged)
            })
            .count(),
    );
    view.branch_count = branch.as_ref().and_then(BranchChanges::count);
    let files = match (kind, branch, &checkout.place) {
        (ChangesKind::Uncommitted, _, _) => uncommitted,
        (ChangesKind::Branch, Some(BranchChanges::NoBase(problem)), _) => {
            view.problem = Some(problem);
            return Ok(view);
        }
        (
            ChangesKind::Branch,
            Some(BranchChanges::Files { files, .. }),
            Place::Worktree { branch, base, .. },
        ) => {
            view.commits = crate::git::unmerged_log(host_env, &checkout.path, branch, base)
                .await
                .map_err(|error| checkout.failed(&error))?
                .into_iter()
                .map(Into::into)
                .collect();
            files
        }
        // `check_kind` refused branch changes of a single session.
        (ChangesKind::Branch, _, _) => Vec::new(),
    };
    for file in &files {
        if let LineCounts::Text { added, removed } = file.lines {
            view.added += u64::from(added);
            view.removed += u64::from(removed);
        }
    }
    view.files = files.into_iter().map(Into::into).collect();
    Ok(view)
}

/// The diff of `path`, one of the files the `kind` view of the session `reference` names
/// lists.
pub(crate) async fn diff(
    core: &Core,
    reference: &SessionRef,
    kind: ChangesKind,
    path: &str,
) -> Result<DiffView, ApiError> {
    let checkout = Checkout::of(&core.entry(reference).await?);
    let host_env = &core.host_env;
    checkout.check_kind(kind)?;
    if let Some(problem) = checkout.problem().await {
        return Err(ApiError::conflict(problem));
    }
    let (since, files) = match kind {
        ChangesKind::Uncommitted => (
            checkout.head(host_env).await?,
            checkout.uncommitted(host_env).await?,
        ),
        ChangesKind::Branch => match checkout.branch_changes(host_env).await? {
            Some(BranchChanges::Files { since, files }) => (since, files),
            Some(BranchChanges::NoBase(problem)) => return Err(ApiError::conflict(problem)),
            None => return Err(ApiError::invalid("no branch changes")),
        },
    };
    let names: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    let taken = listed_paths(&[path], &names).map_err(|refused| {
        let refused = match refused {
            PathRefused::NotListed(path) if kind == ChangesKind::Branch => {
                return ApiError::not_found(format!(
                    "{reference}: `{path}` isn't one of the branch changes"
                ));
            }
            refused => refused,
        };
        checkout.refused(&refused)
    })?;
    let file = files
        .into_iter()
        .find(|file| taken.iter().any(|path| path.as_str() == file.path))
        .ok_or_else(|| ApiError::not_found(format!("{reference} has no changes to {path}")))?;
    let text = git::file_diff(host_env, &checkout.path, &since, &file)
        .await
        .map_err(|error| checkout.failed(&error))?;
    Ok(DiffView::new(
        reference.to_string(),
        kind,
        file,
        parse_diff(&text, DIFF_LINE_LIMIT),
    ))
}

/// Stages `paths` of the uncommitted changes of the session `reference` names, or all of
/// them when `None`.
pub(crate) async fn stage(
    core: &Core,
    reference: &SessionRef,
    paths: Option<&[String]>,
) -> Result<(), ApiError> {
    let checkout = Checkout::of(&core.entry(reference).await?);
    let files = checkout.listed(&core.host_env, paths).await?;
    let paths = paths.map(|_| with_old_paths(&files));
    git::stage(&core.host_env, &checkout.path, paths.as_deref())
        .await
        .map_err(|error| action_failed(&checkout, "stage", &error))?;
    info!(session = %reference, files = files.len(), "staged changes");
    Ok(())
}

/// Takes `paths` of the uncommitted changes of the session `reference` names, or all of
/// them when `None`, out of the index.
pub(crate) async fn unstage(
    core: &Core,
    reference: &SessionRef,
    paths: Option<&[String]>,
) -> Result<(), ApiError> {
    let checkout = Checkout::of(&core.entry(reference).await?);
    let files = checkout.listed(&core.host_env, paths).await?;
    let paths = paths.map(|_| with_old_paths(&files));
    git::unstage(&core.host_env, &checkout.path, paths.as_deref())
        .await
        .map_err(|error| action_failed(&checkout, "unstage", &error))?;
    info!(session = %reference, files = files.len(), "unstaged changes");
    Ok(())
}

/// Returns `paths` of the uncommitted changes of the session `reference` names to `HEAD`.
pub(crate) async fn discard(
    core: &Core,
    reference: &SessionRef,
    paths: &[String],
) -> Result<(), ApiError> {
    let checkout = Checkout::of(&core.entry(reference).await?);
    let files = checkout.listed(&core.host_env, Some(paths)).await?;
    git::discard(&core.host_env, &checkout.path, &files)
        .await
        .map_err(|error| action_failed(&checkout, "discard", &error))?;
    info!(session = %reference, files = files.len(), "discarded changes");
    Ok(())
}

/// Commits what is staged in the checkout of the session `reference` names, with
/// `message`.
pub(crate) async fn commit(
    core: &Core,
    reference: &SessionRef,
    message: &str,
) -> Result<CommittedView, ApiError> {
    let message = message.trim();
    if message.is_empty() {
        return Err(ApiError::invalid("write a commit message first"));
    }
    let checkout = Checkout::of(&core.entry(reference).await?);
    if let Some(problem) = checkout.problem().await {
        return Err(ApiError::conflict(problem));
    }
    let staged = git::has_staged(&core.host_env, &checkout.path)
        .await
        .map_err(|error| checkout.failed(&error))?;
    if !staged {
        return Err(ApiError::invalid(format!(
            "nothing is staged in {reference}: stage the files to commit first"
        )));
    }
    let commit = git::commit(&core.host_env, &checkout.path, message)
        .await
        .map_err(|error| action_failed(&checkout, "commit", &error))?;
    info!(session = %reference, %commit, "committed staged changes");
    Ok(CommittedView {
        session: reference.to_string(),
        commit,
        pushed: None,
        push_failure: None,
    })
}

/// `files`' paths, with where each renamed one was, so a rename is acted on whole.
fn with_old_paths(files: &[ChangedFile]) -> Vec<String> {
    files
        .iter()
        .flat_map(|file| std::iter::once(&file.path).chain(&file.old_path))
        .cloned()
        .collect()
}

fn action_failed(checkout: &Checkout, action: &str, error: &ActionError) -> ApiError {
    match error {
        ActionError::Busy => ApiError::conflict(format!("{}: {error}", checkout.reference)),
        // The hooks' own words, which say what to fix.
        ActionError::Commit(_) => ApiError::new(
            ErrorKind::Failed,
            format!("{}: {error}", checkout.reference),
        ),
        ActionError::Delete { .. } | ActionError::Git(_) => ApiError::new(
            ErrorKind::Failed,
            format!(
                "could not {action} in {}: {}",
                checkout.reference,
                Chain(error)
            ),
        ),
    }
}

/// `count` as the views give it.
fn count(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// Watches the checkout of every session whose checkout is there, as the host starts.
pub(crate) async fn watch_all(core: &Core) {
    let entries = match core.store.run(|store| store.sessions()).await {
        Ok(entries) => entries,
        Err(error) => {
            warn!(error = %ApiError::from(error), "could not read the sessions to watch their checkouts");
            return;
        }
    };
    for entry in &entries {
        if core.is_stopping() {
            return;
        }
        start_watching(core, Checkout::of(entry)).await;
    }
}

/// Watches `checkout`, in place of any watch of it before, so a changes-updated event
/// follows each change to its files, its index, its `HEAD` or its branches. Changes to
/// files git ignores publish nothing. A broken session or a missing checkout isn't
/// watched; a watch the OS refuses is logged, and the views say they aren't live.
pub(crate) async fn start_watching(core: &Core, checkout: Checkout) {
    if core.is_stopping() || checkout.problem().await.is_some() {
        return;
    }
    let reference = checkout.reference.clone();
    let folders = match WatchedFolders::of(&core.host_env, &checkout.path).await {
        Ok(folders) => folders,
        Err(error) => {
            warn!(session = %reference, error = %Chain(&*error), "could not find what to watch in a checkout; its changes won't update live");
            return;
        }
    };
    let mut watched = vec![(folders.checkout.as_path(), Recursion::Recursive)];
    if !folders.git_dir.starts_with(&folders.checkout) {
        watched.push((folders.git_dir.as_path(), Recursion::Flat));
    }
    let refs = folders.common_dir.join("refs");
    if !folders.common_dir.starts_with(&folders.checkout) {
        watched.push((folders.common_dir.as_path(), Recursion::Flat));
        watched.push((refs.as_path(), Recursion::Recursive));
    }
    let watch = match FolderWatch::start(&watched) {
        Ok(watch) => watch,
        Err(error) => {
            warn!(session = %reference, %error, "could not watch a checkout; its changes won't update live");
            return;
        }
    };
    let id = checkout.id;
    let task = tokio::spawn(follow(
        watch,
        core.host_env.clone(),
        core.events.clone(),
        checkout,
        folders,
    ));
    core.watches.insert(id, task.abort_handle());
    // The host started to stop while the watch started: nothing stops it later.
    if core.is_stopping() {
        core.watches.stop(id);
        return;
    }
    debug!(session = %reference, "watching the checkout for changes");
}

/// Stops watching the checkout of the session `id`.
pub(crate) fn stop_watching(core: &Core, id: SessionId) {
    core.watches.stop(id);
}

/// The folders a checkout's changes are in, canonical, as the watcher reports paths.
#[derive(Debug)]
struct WatchedFolders {
    checkout: PathBuf,
    /// Its own git folder, where its index and `HEAD` are.
    git_dir: PathBuf,
    /// The git folder its branches are in, shared with the main checkout.
    common_dir: PathBuf,
}

impl WatchedFolders {
    async fn of(
        host_env: &HostEnv,
        checkout: &Path,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let (git_dir, common_dir) = git::git_dirs(host_env, checkout).await?;
        Ok(Self {
            checkout: tokio::fs::canonicalize(checkout).await?,
            git_dir: tokio::fs::canonicalize(git_dir).await?,
            common_dir: tokio::fs::canonicalize(common_dir).await?,
        })
    }

    /// Whether any of `paths` changes what the views show: a file git doesn't ignore, or
    /// the index, `HEAD` or a branch.
    async fn change_the_views(&self, host_env: &HostEnv, paths: &[PathBuf]) -> bool {
        let mut files = HashSet::new();
        for path in paths {
            let metadata = path
                .strip_prefix(&self.git_dir)
                .ok()
                .or_else(|| path.strip_prefix(&self.common_dir).ok());
            if let Some(inside) = metadata {
                if is_git_state(inside) {
                    return true;
                }
                continue;
            }
            let Ok(inside) = path.strip_prefix(&self.checkout) else {
                continue;
            };
            let Some(inside) = inside.to_str() else {
                // A name git would quote: count it rather than miss it.
                return true;
            };
            if inside.is_empty() {
                // The OS lost track of what changed under the checkout.
                return true;
            }
            files.insert(inside.to_owned());
        }
        let files: Vec<String> = files.into_iter().collect();
        for batch in files.chunks(IGNORE_BATCH) {
            match git::ignored_count(host_env, &self.checkout, batch).await {
                Ok(ignored) if ignored == batch.len() => {}
                Ok(_) => return true,
                Err(error) => {
                    debug!(%error, "could not check which changed files git ignores");
                    return true;
                }
            }
        }
        false
    }
}

/// Whether `path`, inside a git folder, is part of what the views read: the index, `HEAD`,
/// or a branch. Lock files and objects aren't.
fn is_git_state(path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return false;
    };
    if path
        .extension()
        .is_some_and(|extension| extension == "lock")
    {
        return false;
    }
    matches!(text, "index" | "HEAD" | "packed-refs") || text.starts_with("refs/")
}

/// Publishes a changes-updated event after each burst of changes to `checkout` that
/// matters, until its task is aborted.
async fn follow(
    mut watch: FolderWatch,
    host_env: HostEnv,
    events: EventBus,
    checkout: Checkout,
    folders: WatchedFolders,
) {
    while let Some(paths) = watch.next_burst().await {
        if !folders.change_the_views(&host_env, &paths).await {
            continue;
        }
        match checkout.counts(&host_env).await {
            Ok((uncommitted, branch)) => events.publish(ChangesEvent {
                session: checkout.reference.clone(),
                uncommitted,
                branch,
            }),
            Err(error) => {
                debug!(session = %checkout.reference, %error, "could not count the changes after a change");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use dailies_domain::changes::FileKind;

    use super::*;

    #[test]
    fn the_index_head_and_branches_matter_but_locks_and_objects_do_not() {
        for path in ["index", "HEAD", "packed-refs", "refs/heads/main"] {
            assert!(is_git_state(Path::new(path)), "{path}");
        }
        for path in [
            "index.lock",
            "refs/heads/main.lock",
            "objects/ab/cdef",
            "logs/HEAD",
        ] {
            assert!(!is_git_state(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn a_rename_is_acted_on_with_where_it_was() {
        let files = [ChangedFile {
            path: "moved.txt".to_owned(),
            old_path: Some("was.txt".to_owned()),
            kind: FileKind::Renamed,
            lines: LineCounts::Text {
                added: 0,
                removed: 0,
            },
            staging: Some(StagingState::Staged),
        }];

        assert_eq!(with_old_paths(&files), ["moved.txt", "was.txt"]);
    }
}
