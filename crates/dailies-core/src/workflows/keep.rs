//! Keep a worktree session (RV-6): commit its uncommitted files, merge its branch into its
//! base branch, then remove the owned resources the user ticked; the session leaves
//! Dailies. A merge conflict, a refused precondition or a failing commit hook changes
//! nothing. Dailies never switches, stashes, resets or discards anything in the main
//! checkout (ADR-0004, NF-6): it merges there only by fast-forwarding a clean checkout on
//! the base branch, or moves the base branch's ref when nothing has it checked out.
//!
//! In a `pull-request` project (RV-9, ADR-0013) Keep merges nothing: it goes ahead once the
//! code host reports the session's pull request merged, or the user confirms it was when
//! the code host can't be asked, and refuses while the session has work in no pull
//! request, uncommitted or unpushed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use dailies_domain::config::presets::Migrations;
use dailies_domain::config::schema::DependencyPair;
use dailies_domain::naming::SessionRef;
use dailies_domain::policies::keep::{
    self, ActiveSingle, Blocked, CleanupItem, CleanupKind, MAIN_CHECKOUT_REMINDER,
    MainCheckoutFacts, MainHead, MergePlace, Precondition, Strategy,
};
use dailies_domain::pull_request::{self as landing, KeepGate, LandingMode};
use dailies_domain::session::OwnedResource;
use tracing::{info, warn};

use crate::api::{ApiError, BeforeDelete, Chain, ErrorKind, WorktreeCall};
use crate::app::Core;
use crate::config;
use crate::git::merge::{self, MergeError, Plan, Snapshot};
use crate::git::{self, GitError};
use crate::store::{DatabaseDetails, Merged, SessionRecord, SessionRow};
use crate::view_models::{
    ActiveSingleView, ChangesKindView, CleanupItemView, KeepCheckView, KeepConflictView,
    KeepOutcomeView, KeptView, LeftView, MergePlaceView, OwnedView, PreconditionView,
    PullRequestView, RebaseRequestView, ReminderCommandView, ReminderView,
};
use crate::workflows::changes::Checkout;
use crate::workflows::push::Plan as PushPlan;
use crate::workflows::{changes, pull_request, removal};

/// How long after typing the rebase request into the agent's terminal Dailies presses
/// Enter, so an agent that reads fast typing as a paste still takes it as a submission.
const ENTER_DELAY: Duration = Duration::from_millis(150);

/// What the user chose in the Keep dialog.
#[derive(Debug)]
pub(crate) struct Request {
    pub(crate) strategy: Strategy,
    /// The squash message; the default squash message when `None`.
    pub(crate) message: Option<String>,
    /// The message to commit the session's uncommitted files with.
    pub(crate) commit_message: Option<String>,
    /// The clean-up items to leave.
    pub(crate) leave: Vec<CleanupKind>,
    pub(crate) before_delete: BeforeDelete,
    /// In a `pull-request` project whose code host can't be asked, the user confirms the
    /// branch was merged there.
    pub(crate) merged_confirmed: bool,
}

/// What git and the store say about a session about to be kept, as of now.
struct Facts {
    record: SessionRecord,
    items: Vec<CleanupItem>,
    /// Why Keep can't run at all; or where it merges.
    place: Result<MergePlace, Blocked>,
    /// The base branch's commit; `None` when it is gone or the session is merged.
    base: Option<String>,
    /// The branch's commit; `None` when it is gone or the session is merged.
    tip: Option<String>,
    /// The session's uncommitted files.
    uncommitted: Vec<String>,
    singles: Vec<ActiveSingleView>,
    /// The full messages of the branch's commits its base doesn't have, oldest first.
    messages: Vec<String>,
    landing: Landing,
}

/// How the session lands, and in a `pull-request` project what its pull request says.
enum Landing {
    Merge,
    /// `None` once Keep went ahead before, so keeping it again only retries the clean-up.
    PullRequest(Option<Box<Landed>>),
}

/// What Keep in a `pull-request` project goes by.
struct Landed {
    gate: KeepGate,
    pull_request: Option<PullRequestView>,
    /// Work in no pull request, and what the code host says of the pull request, as
    /// reasons Keep is refused.
    refusals: Vec<String>,
}

impl Facts {
    fn is_merged(&self) -> bool {
        self.record.row.merged.is_some()
    }

    fn landed(&self) -> Option<&Landed> {
        match &self.landing {
            Landing::PullRequest(Some(landed)) => Some(landed),
            _ => None,
        }
    }

    /// Every reason Keep is refused: what blocks it, or each failed precondition; in a
    /// `pull-request` project, work in no pull request or a pull request not merged.
    fn refusals(&self) -> Vec<String> {
        let base = &self.record.row.base_branch;
        if let Some(landed) = self.landed() {
            return landed.refusals.clone();
        }
        match &self.place {
            Err(blocked) => vec![blocked.to_string()],
            Ok(MergePlace::WithoutCheckout) => Vec::new(),
            Ok(MergePlace::MainCheckout { preconditions }) => preconditions
                .iter()
                .filter(|precondition| !precondition.is_passed())
                .map(|precondition| refusal(precondition, base))
                .collect(),
        }
    }
}

/// Why `precondition`, which failed, refuses Keep, and what to do about it.
fn refusal(precondition: &Precondition, base: &str) -> String {
    match precondition {
        Precondition::OnBaseBranch { instead } => {
            let on = match instead {
                Some(MainHead::Branch(branch)) => format!("on {branch}"),
                Some(MainHead::Detached(commit)) => format!("detached at {commit}"),
                None => "on it".to_owned(),
            };
            format!(
                "the main checkout is {on}, not the base branch {base}: switch it to {base} \
                 yourself; Dailies never changes the main checkout's branch"
            )
        }
        Precondition::NoUncommittedChanges { files } => format!(
            "the main checkout has {} uncommitted {}: {}; commit or stash them first",
            files.len(),
            if files.len() == 1 {
                "change"
            } else {
                "changes"
            },
            files.join(", ")
        ),
        Precondition::NoActiveSingleSession { sessions } => {
            let named: Vec<String> = sessions
                .iter()
                .map(|session| format!("{} ({})", session.name, session.reference))
                .collect();
            format!(
                "a single session is active in the main checkout: {}; end it first, so its \
                 agent isn't editing while the merge runs",
                named.join(", ")
            )
        }
    }
}

/// Reads what Keep needs to know about the session `reference` names.
async fn gather(core: &Core, reference: &SessionRef) -> Result<Facts, ApiError> {
    let record = core.record_for(reference, WorktreeCall::Keep).await?;
    let items = keep::cleanup_items(&record.owned, &record.row.worktree, core.url_port());
    let landing = match pull_request::landing(&record.row.project.path).await? {
        LandingMode::Merge => Landing::Merge,
        LandingMode::PullRequest => Landing::PullRequest(None),
    };
    let mut facts = Facts {
        record,
        items,
        place: Ok(MergePlace::WithoutCheckout),
        base: None,
        tip: None,
        uncommitted: Vec::new(),
        singles: Vec::new(),
        messages: Vec::new(),
        landing,
    };
    if facts.is_merged() {
        return Ok(facts);
    }
    if let Landing::PullRequest(_) = facts.landing {
        return gather_landed(core, facts).await;
    }
    let failed = |error: &GitError| {
        ApiError::failed(
            format_args!("could not read what keeping {reference} would merge"),
            error,
        )
    };
    let host_env = &core.host_env;
    let session = &facts.record.row;
    let repo = &session.project.path;
    let base_ref = format!("refs/heads/{}", session.base_branch);
    let branch_ref = format!("refs/heads/{}", session.branch);
    facts.base = merge::commit_of(host_env, repo, &base_ref)
        .await
        .map_err(|error| failed(&error))?;
    facts.tip = merge::commit_of(host_env, repo, &branch_ref)
        .await
        .map_err(|error| failed(&error))?;
    let has_worktree = has_worktree(session).await;
    let blocked = if facts.base.is_none() {
        Some(Blocked::BaseGone {
            base_branch: session.base_branch.clone(),
        })
    } else if facts.tip.is_none() {
        Some(Blocked::BranchGone {
            branch: session.branch.clone(),
        })
    } else if has_worktree {
        None
    } else {
        Some(Blocked::WorktreeGone {
            path: session.worktree.clone(),
        })
    };
    if let Some(blocked) = blocked {
        facts.place = Err(blocked);
        return Ok(facts);
    }
    let (Some(base), Some(tip)) = (&facts.base, &facts.tip) else {
        unreachable!("both commits were read above");
    };
    facts.uncommitted = git::uncommitted_files(host_env, &session.worktree)
        .await
        .map_err(|error| failed(&error))?;
    facts.messages = merge::messages(host_env, repo, base, tip)
        .await
        .map_err(|error| failed(&error))?;
    facts.singles = core
        .active_single_sessions(session.project.name.as_str())
        .await?;
    facts.place = merge_place(core, session, &facts.singles)
        .await
        .map_err(|error| failed(&error))?;
    Ok(facts)
}

/// Reads what Keep in a `pull-request` project goes by: the session's work in no pull
/// request, and its pull request, which it asks the code host for now. Merges nothing, so
/// the main checkout doesn't matter.
async fn gather_landed(core: &Core, mut facts: Facts) -> Result<Facts, ApiError> {
    let host_env = &core.host_env;
    let session = &facts.record.row;
    let reference = session.reference();
    let repo = &session.project.path;
    let failed = |error: &GitError| {
        ApiError::failed(
            format_args!("could not read what keeping {reference} would leave behind"),
            error,
        )
    };
    let mut refusals = Vec::new();
    let checkout = Checkout::of_worktree(session);
    if let Some(problem) = checkout.problem().await {
        refusals.push(problem);
    } else {
        facts.uncommitted = git::uncommitted_files(host_env, &session.worktree)
            .await
            .map_err(|error| failed(&error))?;
        if let Some(refusal) = uncommitted_refusal(facts.uncommitted.len()) {
            refusals.push(refusal);
        }
        let plan = PushPlan::of(host_env, &checkout)
            .await
            .map_err(|error| failed(&error))?;
        match plan {
            Some(plan) if plan.commits > 0 => refusals.push(format!(
                "{} {} of the branch {} pushed, so {} in no pull request: push first",
                plan.commits,
                if plan.commits == 1 {
                    "commit"
                } else {
                    "commits"
                },
                if plan.commits == 1 { "isn't" } else { "aren't" },
                if plan.commits == 1 {
                    "it is"
                } else {
                    "they are"
                },
            )),
            Some(plan) if plan.is_needed() => refusals.push(
                "the branch isn't pushed, so it is in no pull request: push it first".to_owned(),
            ),
            _ => {}
        }
        facts.base = merge::commit_of(
            host_env,
            repo,
            &format!("refs/heads/{}", session.base_branch),
        )
        .await
        .map_err(|error| failed(&error))?;
        facts.tip = merge::commit_of(host_env, repo, &format!("refs/heads/{}", session.branch))
            .await
            .map_err(|error| failed(&error))?;
        if let (Some(base), Some(tip)) = (&facts.base, &facts.tip) {
            facts.messages = merge::messages(host_env, repo, base, tip)
                .await
                .map_err(|error| failed(&error))?;
        }
    }
    let read = pull_request::read(core, session).await?;
    let gate = landing::keep_gate(&read.lookup);
    if let KeepGate::Refused(refusal) = &gate {
        refusals.push(refusal.clone());
    }
    facts.landing = Landing::PullRequest(Some(Box::new(Landed {
        pull_request: read.pull_request().map(PullRequestView::from),
        gate,
        refusals,
    })));
    Ok(facts)
}

/// Why Keep in a `pull-request` project refuses a session with `count` uncommitted files.
fn uncommitted_refusal(count: usize) -> Option<String> {
    let (files, them) = match count {
        0 => return None,
        1 => ("file", "it"),
        _ => ("files", "them"),
    };
    Some(format!(
        "the session has {count} uncommitted {files}, in no pull request: commit and push \
         {them}, or Cut the session"
    ))
}

/// Where Keep merges the session `session` holds, from what git says of the main checkout
/// and where the base branch is checked out, and the project's active single sessions,
/// `singles`.
async fn merge_place(
    core: &Core,
    session: &SessionRow,
    singles: &[ActiveSingleView],
) -> Result<Result<MergePlace, Blocked>, GitError> {
    let host_env = &core.host_env;
    let repo = &session.project.path;
    let main_checkout = canonical(repo).await;
    let mut base_checked_out_at = Vec::new();
    for path in git::checked_out_at(host_env, repo, &session.base_branch).await? {
        base_checked_out_at.push(canonical(&path).await);
    }
    let head = match git::current_branch(host_env, repo).await? {
        Some(branch) => MainHead::Branch(branch),
        None => MainHead::Detached(git::short_head(host_env, repo).await?),
    };
    let main_uncommitted = git::uncommitted_files(host_env, repo).await?;
    let active_singles: Vec<ActiveSingle> = singles
        .iter()
        .map(|single| ActiveSingle {
            reference: single.session.clone(),
            name: single.name.clone(),
        })
        .collect();
    Ok(keep::merge_place(&MainCheckoutFacts {
        base_branch: &session.base_branch,
        main_checkout: &main_checkout,
        head: &head,
        uncommitted: &main_uncommitted,
        active_singles: &active_singles,
        base_checked_out_at: &base_checked_out_at,
    }))
}

/// Whether the session's worktree is there, with git's link to it.
async fn has_worktree(session: &SessionRow) -> bool {
    tokio::fs::try_exists(session.worktree.join(".git"))
        .await
        .unwrap_or(false)
}

/// `path` with its symlinks resolved, as git lists work trees; as it is when that fails.
async fn canonical(path: &Path) -> PathBuf {
    tokio::fs::canonicalize(path)
        .await
        .unwrap_or_else(|_| path.to_owned())
}

/// The Keep check of the session `reference` names: everything the Keep dialog shows,
/// read without changing anything.
pub(crate) async fn check(core: &Core, reference: &SessionRef) -> Result<KeepCheckView, ApiError> {
    let facts = gather(core, reference).await?;
    let session = &facts.record.row;
    let branch_changes = if facts.is_merged() || facts.place.is_err() {
        None
    } else {
        Some(changes::view(core, reference, ChangesKindView::Branch.into()).await?)
    };
    let (files, added, removed) = branch_changes
        .as_ref()
        .filter(|view| view.problem.is_none())
        .map_or((0, 0, 0), |view| {
            (
                u32::try_from(view.files.len()).unwrap_or(u32::MAX),
                view.added,
                view.removed,
            )
        });
    let preconditions = match &facts.place {
        Ok(MergePlace::MainCheckout { preconditions }) => preconditions
            .iter()
            .map(|precondition| PreconditionView::new(precondition, &facts.singles))
            .collect(),
        _ => Vec::new(),
    };
    let main_database = main_database(core, &facts.record).await;
    Ok(KeepCheckView {
        session: reference.to_string(),
        branch: session.branch.clone(),
        base_branch: session.base_branch.clone(),
        commits: u32::try_from(facts.messages.len()).unwrap_or(u32::MAX),
        files,
        added,
        removed,
        uncommitted: facts.uncommitted.clone(),
        main_checkout: session.project.path.clone(),
        place: match (&facts.place, facts.is_merged(), &facts.landing) {
            (Ok(place), false, Landing::Merge) => Some(MergePlaceView::from(place)),
            _ => None,
        },
        preconditions,
        blocked: match facts.landed() {
            Some(landed) => (!landed.refusals.is_empty()).then(|| landed.refusals.join("\n")),
            None => facts.place.as_ref().err().map(ToString::to_string),
        },
        is_nothing_to_merge: !facts.is_merged()
            && matches!(facts.landing, Landing::Merge)
            && facts.place.is_ok()
            && facts.messages.is_empty()
            && facts.uncommitted.is_empty(),
        is_merged: facts.is_merged(),
        cleanup: facts.items.iter().map(CleanupItemView::from).collect(),
        squash_message: keep::default_squash_message(&session.branch, &facts.messages),
        main_database,
        can_keep: facts.is_merged() || facts.refusals().is_empty(),
        landing: match facts.landing {
            Landing::Merge => LandingMode::Merge.into(),
            Landing::PullRequest(_) => LandingMode::PullRequest.into(),
        },
        pull_request: pull_request_view(&facts),
        confirm_merged: facts.landed().and_then(|landed| match &landed.gate {
            KeepGate::Confirm(reason) => Some(reason.clone()),
            KeepGate::Merged | KeepGate::Refused(_) => None,
        }),
    })
}

/// The session's pull request in a `pull-request` project: as the code host said just
/// now, else as it last said.
fn pull_request_view(facts: &Facts) -> Option<PullRequestView> {
    match &facts.landing {
        Landing::Merge => None,
        Landing::PullRequest(Some(landed)) => landed.pull_request.clone(),
        Landing::PullRequest(None) => facts
            .record
            .row
            .pull_request
            .as_deref()
            .map(PullRequestView::from),
    }
}

/// The main checkout's database, as the session's setup recorded it: the one a `clone`
/// copied, or the one a `shared` session uses.
async fn main_database(core: &Core, record: &SessionRecord) -> Option<String> {
    use dailies_domain::database::DatabaseMode;

    let id = record.row.id;
    let environment = core
        .store
        .run(move |store| store.environment(id))
        .await
        .ok()?;
    let DatabaseDetails { mode, source, .. } = environment.database?;
    match mode {
        DatabaseMode::Clone => source,
        DatabaseMode::Shared => record.row.database.clone(),
        DatabaseMode::Empty => None,
    }
}

/// Keeps the session `reference` names, as `request` says.
pub(crate) async fn run(
    core: &Core,
    reference: &SessionRef,
    request: Request,
) -> Result<KeepOutcomeView, ApiError> {
    let _workflow = core.begin_workflow().await?;
    let facts = gather(core, reference).await?;
    let ticked = keep::ticked(&facts.items, &request.leave)
        .map_err(|error| ApiError::invalid(error.to_string()))?;
    let session = &facts.record.row;
    if let Some(merged) = &session.merged {
        let summary = MergeSummary::of(core, &facts, merged).await;
        return clean_up(
            core,
            reference,
            &facts,
            &ticked,
            request.before_delete,
            summary,
        )
        .await;
    }
    let refusals = facts.refusals();
    if !refusals.is_empty() {
        let mut message = format!("Dailies can't keep {reference} yet; nothing has changed:");
        for refusal in &refusals {
            message.push_str("\n  ");
            message.push_str(refusal);
        }
        return Err(ApiError::conflict(message));
    }
    if let Some(landed) = facts.landed() {
        return keep_landed(core, reference, &facts, landed, &request, &ticked).await;
    }
    let Some(base) = facts.base.clone() else {
        unreachable!("a session that isn't blocked has a base branch");
    };
    let messages = Messages::of(&facts, &request)?;
    let new_base = match merge_branch(core, reference, &facts, &request, &ticked, &messages).await?
    {
        Merging::Conflict(conflict) => return Ok(KeepOutcomeView::Conflict(conflict)),
        Merging::NothingToMerge => base.clone(),
        Merging::Merged(new_base) => new_base,
    };
    let merged = Merged {
        commit: new_base,
        from: base,
        strategy: request.strategy,
    };
    let id = session.id;
    let recorded = merged.clone();
    core.store
        .run(move |store| store.set_merged(id, &recorded))
        .await?;
    info!(session = %reference, strategy = %request.strategy, "merged a worktree session");
    let summary = MergeSummary::of(core, &facts, &merged).await;
    clean_up(
        core,
        reference,
        &facts,
        &ticked,
        request.before_delete,
        summary,
    )
    .await
}

/// Keeps a session of a `pull-request` project whose pull request the code host reports
/// merged, or the user confirmed was: merges nothing, records that Keep went ahead so
/// keeping it again only retries the clean-up, and cleans up.
async fn keep_landed(
    core: &Core,
    reference: &SessionRef,
    facts: &Facts,
    landed: &Landed,
    request: &Request,
    ticked: &[CleanupKind],
) -> Result<KeepOutcomeView, ApiError> {
    if let KeepGate::Confirm(reason) = &landed.gate
        && !request.merged_confirmed
    {
        return Err(ApiError::conflict(format!(
            "Dailies can't keep {reference} yet; nothing has changed:\n  {reason}: confirm \
             the branch was merged on the code host"
        )));
    }
    // Nothing merged: the base branch's commit before and after are the same.
    let commit = facts
        .base
        .clone()
        .or_else(|| facts.tip.clone())
        .unwrap_or_default();
    let merged = Merged {
        commit: commit.clone(),
        from: commit,
        strategy: request.strategy,
    };
    let id = facts.record.row.id;
    core.store
        .run(move |store| store.set_merged(id, &merged))
        .await?;
    info!(session = %reference, "keeping a pull-request session, merging nothing");
    let summary = MergeSummary {
        strategy: request.strategy,
        commit: None,
        commands: Vec::new(),
    };
    clean_up(
        core,
        reference,
        facts,
        ticked,
        request.before_delete,
        summary,
    )
    .await
}

/// What a merge did, as keeping a session reports it, the first time or when keeping it
/// again only retries the clean-up.
struct MergeSummary {
    strategy: Strategy,
    /// The base branch's new commit, abbreviated; `None` when there was nothing to merge.
    commit: Option<String>,
    commands: Vec<ReminderCommandView>,
}

impl MergeSummary {
    async fn of(core: &Core, facts: &Facts, merged: &Merged) -> Self {
        if merged.commit == merged.from {
            return Self {
                strategy: merged.strategy,
                commit: None,
                commands: Vec::new(),
            };
        }
        let repo = &facts.record.row.project.path;
        Self {
            strategy: merged.strategy,
            commit: merge::short(&core.host_env, repo, &merged.commit)
                .await
                .ok(),
            commands: reminder(core, facts, &merged.from, &merged.commit).await,
        }
    }
}

/// The messages Keep commits with.
struct Messages {
    /// For the session's uncommitted files, which need one.
    commit: Option<String>,
    squash: String,
}

impl Messages {
    /// The messages `request` gives, or why they won't do: uncommitted files without a
    /// commit message, or an empty squash message. Without one, the squash message is the
    /// default for the branch's commits and the commit to make.
    fn of(facts: &Facts, request: &Request) -> Result<Self, ApiError> {
        let commit = request
            .commit_message
            .as_deref()
            .map(str::trim)
            .filter(|message| !message.is_empty())
            .map(str::to_owned);
        let count = facts.uncommitted.len();
        if count > 0 && commit.is_none() {
            let (are, them) = if count == 1 {
                ("file is", "it")
            } else {
                ("files are", "them")
            };
            return Err(ApiError::invalid(format!(
                "{count} session {are} uncommitted, so Keep commits {them} first: give a commit \
                 message"
            )));
        }
        let squash = match request.message.as_deref().map(str::trim) {
            Some("") => return Err(ApiError::invalid("the squash message must not be empty")),
            Some(message) => message.to_owned(),
            None => {
                let mut messages = facts.messages.clone();
                messages.extend(commit.clone());
                keep::default_squash_message(&facts.record.row.branch, &messages)
            }
        };
        Ok(Self { commit, squash })
    }
}

/// What merging the session's branch did.
enum Merging {
    /// It conflicts, and nothing changed.
    Conflict(KeepConflictView),
    /// The branch has nothing its base branch doesn't.
    NothingToMerge,
    /// The base branch is at this new commit.
    Merged(String),
}

/// Checks that merging the session's branch, with its uncommitted files, into its base
/// branch doesn't conflict; then commits those files and merges as `request` says.
async fn merge_branch(
    core: &Core,
    reference: &SessionRef,
    facts: &Facts,
    request: &Request,
    ticked: &[CleanupKind],
    messages: &Messages,
) -> Result<Merging, ApiError> {
    let host_env = &core.host_env;
    let session = &facts.record.row;
    let repo = &session.project.path;
    let (Some(base), Some(tip)) = (&facts.base, &facts.tip) else {
        unreachable!("a session that isn't blocked has both commits");
    };
    if facts.messages.is_empty() && facts.uncommitted.is_empty() {
        return Ok(Merging::NothingToMerge);
    }
    let failed = |error: &MergeError| {
        ApiError::failed(
            format_args!("keeping {reference} failed before it changed anything"),
            error,
        )
    };
    let git_failed = |error: GitError| failed(&MergeError::Git(error));
    merge::check_version(host_env, repo, request.strategy)
        .await
        .map_err(|error| failed(&error))?;
    let names = (session.branch.as_str(), session.base_branch.as_str());
    let plan = |tip: String| async move {
        merge::plan(
            host_env,
            repo,
            request.strategy,
            base,
            &tip,
            names,
            &messages.squash,
        )
        .await
        .map_err(git_failed)
    };
    let snapshot = if facts.uncommitted.is_empty() {
        None
    } else {
        Some(
            Snapshot::take(host_env, &session.worktree, tip)
                .await
                .map_err(|error| failed(&error))?,
        )
    };
    let checked_tip = snapshot.as_ref().map_or(tip, |snapshot| &snapshot.commit);
    if let Plan::Conflict(files) = plan(checked_tip.clone()).await? {
        return Ok(Merging::Conflict(conflict(core, reference, facts, files)));
    }

    let tip = match (snapshot, &messages.commit) {
        (Some(snapshot), Some(message)) => {
            snapshot
                .commit(host_env, &session.worktree, message)
                .await
                .map_err(|error| {
                    ApiError::failed(
                        format_args!(
                            "committing the uncommitted files of {reference} failed, so \
                             nothing was merged"
                        ),
                        &error,
                    )
                })?;
            let branch_ref = format!("refs/heads/{}", session.branch);
            merge::commit_of(host_env, repo, &branch_ref)
                .await
                .map_err(git_failed)?
                .unwrap_or_else(|| tip.clone())
        }
        _ => tip.clone(),
    };
    match plan(tip.clone()).await? {
        Plan::Merged(commit) => {
            apply(core, reference, facts, base, &commit).await?;
            if request.strategy == Strategy::Rebase && !ticked.contains(&CleanupKind::Branch) {
                replace_branch(core, facts, &tip, &commit).await;
            }
            Ok(Merging::Merged(commit))
        }
        Plan::Unchanged => Ok(Merging::NothingToMerge),
        Plan::Conflict(files) => Err(ApiError::new(
            ErrorKind::Failed,
            format!(
                "the commit hooks changed the session's files, and merging now conflicts in \
                 {}; the files are committed on {}, and nothing was merged",
                files.join(", "),
                session.branch
            ),
        )),
    }
}

/// Moves the base branch to `commit`, a descendant of `base`: in the main checkout by
/// fast-forwarding it, once it is still on the base branch at `base`; otherwise by moving
/// the ref, only if it still points at `base`.
async fn apply(
    core: &Core,
    reference: &SessionRef,
    facts: &Facts,
    base: &str,
    commit: &str,
) -> Result<(), ApiError> {
    let host_env = &core.host_env;
    let session = &facts.record.row;
    let repo = &session.project.path;
    let moved = || {
        ApiError::conflict(format!(
            "the base branch {} changed while keeping {reference}; nothing was merged",
            session.base_branch
        ))
    };
    let failed = |error: &GitError| {
        ApiError::failed(
            format_args!("merging {reference} into {} failed", session.base_branch),
            error,
        )
    };
    if let Ok(MergePlace::MainCheckout { .. }) = facts.place {
        let branch = git::current_branch(host_env, repo)
            .await
            .map_err(|error| failed(&error))?;
        let head = merge::commit_of(host_env, repo, "HEAD")
            .await
            .map_err(|error| failed(&error))?;
        if branch.as_deref() != Some(session.base_branch.as_str()) || head.as_deref() != Some(base)
        {
            return Err(moved());
        }
        return merge::fast_forward(host_env, repo, commit)
            .await
            .map_err(|error| failed(&error));
    }
    let is_moved = merge::move_branch(host_env, repo, &session.base_branch, commit, base)
        .await
        .map_err(|error| failed(&error))?;
    if is_moved { Ok(()) } else { Err(moved()) }
}

/// After a rebase, points the session's branch, which it leaves, at the replayed commits:
/// in its worktree, keeping any changes made since, or by moving the ref.
async fn replace_branch(core: &Core, facts: &Facts, old: &str, new: &str) {
    let host_env = &core.host_env;
    let session = &facts.record.row;
    let replaced = if has_worktree(session).await {
        merge::reset_keeping_changes(host_env, &session.worktree, new).await
    } else {
        merge::move_branch(host_env, &session.project.path, &session.branch, new, old)
            .await
            .map(drop)
    };
    if let Err(error) = replaced {
        warn!(
            branch = %session.branch,
            error = %Chain(&error),
            "could not point the rebased branch at its replayed commits; it keeps its own"
        );
    }
}

/// The commands the main checkout may need now that its base branch went from `old` to
/// `new`, from the config the session's worktree has, which is the one merged; from the
/// main checkout's when the worktree is gone.
async fn reminder(core: &Core, facts: &Facts, old: &str, new: &str) -> Vec<ReminderCommandView> {
    let session = &facts.record.row;
    let repo = &session.project.path;
    let checkout = if tokio::fs::try_exists(&session.worktree)
        .await
        .unwrap_or(false)
    {
        &session.worktree
    } else {
        repo
    };
    let changed = match merge::changed_paths(&core.host_env, repo, old, new).await {
        Ok(changed) => changed,
        Err(error) => {
            warn!(error = %Chain(&error), "could not list what the merge changed");
            return Vec::new();
        }
    };
    let (install, migrations): (Vec<DependencyPair>, Option<Migrations>) =
        match config::load(checkout, repo).await {
            Ok(config) => (
                config
                    .install
                    .map(|install| install.value)
                    .unwrap_or_default(),
                config.stack.and_then(|stack| stack.value.migrations()),
            ),
            Err(error) => {
                warn!(error = %Chain(&error), "could not read the config for the reminder");
                (Vec::new(), None)
            }
        };
    keep::reminder(&changed, &install, migrations)
        .into_iter()
        .map(ReminderCommandView::from)
        .collect()
}

/// Removes what the user ticked, forgets what they left, and the session leaves Dailies
/// once nothing it owns is left.
async fn clean_up(
    core: &Core,
    reference: &SessionRef,
    facts: &Facts,
    ticked: &[CleanupKind],
    before_delete: BeforeDelete,
    summary: MergeSummary,
) -> Result<KeepOutcomeView, ApiError> {
    let record = &facts.record;
    let session = &record.row;
    if before_delete == BeforeDelete::Run && ticked.contains(&CleanupKind::Worktree) {
        removal::before_delete(
            core,
            reference,
            record,
            &format!(
                "keeping {reference} merged it, but the clean-up stopped before it removed \
                 anything"
            ),
        )
        .await?;
    }
    removal::stop(core, session.id).await;
    // In the order the session came to own them, so the removal goes newest first.
    let is_ticked = |resource: &OwnedResource| {
        facts
            .items
            .iter()
            .any(|item| ticked.contains(&item.kind) && item.resources.contains(resource))
    };
    let (remove, leave): (Vec<OwnedResource>, Vec<OwnedResource>) =
        record.owned.iter().cloned().partition(is_ticked);
    let outcome = removal::remove_owned(core, reference, session, &remove).await?;
    for resource in &leave {
        removal::forget(core, session.id, resource.clone()).await?;
    }
    let problem = format!(
        "keeping it left {} of what Dailies created; keep it again to retry the clean-up",
        outcome.left.len()
    );
    if removal::finish(core, reference, session.id, &outcome, problem).await? {
        core.publish_kept(session.id, reference);
        info!(session = %reference, "kept a worktree session");
    }
    Ok(KeepOutcomeView::Kept(KeptView {
        session: reference.to_string(),
        branch: session.branch.clone(),
        base_branch: session.base_branch.clone(),
        strategy: summary.strategy.as_str().to_owned(),
        commit: summary.commit,
        removed: outcome.removed.iter().map(OwnedView::from).collect(),
        left_behind: leave.iter().rev().map(OwnedView::from).collect(),
        failed: outcome
            .left
            .into_iter()
            .map(|left| LeftView {
                resource: OwnedView::from(&left.resource),
                problem: left.problem,
            })
            .collect(),
        reminder: ReminderView {
            general: MAIN_CHECKOUT_REMINDER.to_owned(),
            commands: summary.commands,
        },
        pull_request: pull_request_view(facts),
    }))
}

/// The conflict view of the session `facts` hold, merging conflicts in `files`.
fn conflict(
    core: &Core,
    reference: &SessionRef,
    facts: &Facts,
    files: Vec<String>,
) -> KeepConflictView {
    let session = &facts.record.row;
    KeepConflictView {
        session: reference.to_string(),
        base_branch: session.base_branch.clone(),
        rebase_request: keep::rebase_request(&session.base_branch, &files),
        files,
        can_ask_agent: is_agent_running(core, facts),
    }
}

fn is_agent_running(core: &Core, facts: &Facts) -> bool {
    core.agent_runners()
        .get(&facts.record.row.id)
        .is_some_and(|runner| runner.exit().is_none())
}

/// Asks the agent of the session `reference` names to rebase its branch onto its base
/// branch and resolve the files merging it conflicts in. Refused when it has no agent, its
/// agent isn't running, or merging it doesn't conflict.
pub(crate) async fn ask_agent_to_rebase(
    core: &Core,
    reference: &SessionRef,
) -> Result<RebaseRequestView, ApiError> {
    let facts = gather(core, reference).await?;
    let session = &facts.record.row;
    if session.agent.is_none() {
        return Err(ApiError::conflict(format!("{reference} has no agent")));
    }
    let runner = core.agent_runners().get(&session.id).cloned();
    let Some(runner) = runner.filter(|runner| runner.exit().is_none()) else {
        return Err(ApiError::conflict(format!(
            "the agent of {reference} isn't running, so Dailies can't ask it to rebase; copy \
             the request and send it yourself"
        )));
    };
    let files = conflicting_files(core, reference, &facts).await?;
    if files.is_empty() {
        return Err(ApiError::conflict(format!(
            "merging {reference} into {} doesn't conflict, so there is nothing to rebase",
            session.base_branch
        )));
    }
    let request = keep::rebase_request(&session.base_branch, &files);
    let exited = |error: dailies_agents::runner::Exited| ApiError::conflict(error.to_string());
    runner
        .write(request.clone().into_bytes())
        .await
        .map_err(exited)?;
    tokio::time::sleep(ENTER_DELAY).await;
    runner.write(b"\r".to_vec()).await.map_err(exited)?;
    info!(session = %reference, "asked the agent to rebase");
    Ok(RebaseRequestView {
        session: reference.to_string(),
        request,
    })
}

/// The files merging the session's branch, with its uncommitted files, into its base
/// branch conflicts in.
async fn conflicting_files(
    core: &Core,
    reference: &SessionRef,
    facts: &Facts,
) -> Result<Vec<String>, ApiError> {
    let session = &facts.record.row;
    let (Some(base), Some(tip)) = (&facts.base, &facts.tip) else {
        return Err(ApiError::conflict(
            facts
                .refusals()
                .first()
                .cloned()
                .unwrap_or_else(|| format!("{reference} is already merged")),
        ));
    };
    let host_env = &core.host_env;
    let failed = |error: &MergeError| {
        ApiError::failed(
            format_args!("could not check whether merging {reference} conflicts"),
            error,
        )
    };
    merge::check_version(host_env, &session.project.path, Strategy::Squash)
        .await
        .map_err(|error| failed(&error))?;
    let snapshot = if facts.uncommitted.is_empty() {
        None
    } else {
        Some(
            Snapshot::take(host_env, &session.worktree, tip)
                .await
                .map_err(|error| failed(&error))?,
        )
    };
    let tip = snapshot.as_ref().map_or(tip, |snapshot| &snapshot.commit);
    let plan = merge::plan(
        host_env,
        &session.project.path,
        Strategy::Squash,
        base,
        tip,
        (&session.branch, &session.base_branch),
        "conflict check",
    )
    .await
    .map_err(|error| failed(&MergeError::Git(error)))?;
    Ok(match plan {
        Plan::Conflict(files) => files,
        Plan::Merged(_) | Plan::Unchanged => Vec::new(),
    })
}
