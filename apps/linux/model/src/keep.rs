//! [`Keep`]: the Keep dialog, as the macOS one. It reads the core's Keep check and shows
//! what keeping merges and where, or in a `pull-request` project that it merges nothing,
//! what blocks it, and the clean-up items to tick; then keeps the session with the strategy,
//! messages and clean-up the user picked, and shows what keeping did, a conflict, or the
//! core's refusal. The core decides everything; the dialog shows what it returns.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use dailies_core::api::{BeforeDelete, ErrorKind, KeepChoices};
use dailies_core::view_models::{
    ActiveSingleView, CleanupItemView, KeepCheckView, KeepConflictView, KeepOutcomeView, KeptView,
    LandingModeView, MergePlaceView, OwnedView, PreconditionKind, PreconditionView,
};
use glib::subclass::prelude::*;
use tracing::info;

use crate::changes_tab::counted;
use crate::core::{CoreApi, CoreError};
use crate::home::{capitalised, tilde};

/// How Keep merges the branch into its base branch.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, glib::Enum)]
#[enum_type(name = "DailiesKeepStrategy")]
pub enum KeepStrategy {
    /// One commit with the squash message.
    #[default]
    Squash,
    /// A merge commit, which keeps the branch's commits.
    Merge,
    Rebase,
}

impl KeepStrategy {
    /// As the core names it.
    fn as_str(self) -> &'static str {
        match self {
            Self::Squash => "squash",
            Self::Merge => "merge",
            Self::Rebase => "rebase",
        }
    }
}

/// What the Keep dialog shows of the core's Keep check.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesKeepCheck", nullable)]
pub struct KeepCheck {
    /// `Keep feat-cart`.
    pub title: String,
    /// What keeping does: `Merge into main, then clean up · 2 commits · 3 files · +40 −6`.
    pub subtitle: String,
    pub body: KeepBody,
    /// What clean-up never touches, and what a conflict does. Shown with the clean-up.
    pub footnote: String,
    /// The confirming button: `Keep`, or `Clean up` once the session is merged.
    pub keep_label: String,
    /// Keep is refused for now: reading the check again may find it ready.
    pub can_check_again: bool,
}

/// What the dialog shows between its title and the clean-up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeepBody {
    /// Keep merges the branch: the strategy, the messages and where it runs.
    Merge(Merging),
    /// In a `pull-request` project Keep merges nothing: the pull request is merged, or the
    /// user confirms it was.
    Landed(Landed),
    /// Keep merged the session already; keeping it again only cleans up.
    CleanUp,
    /// Keep can't run yet, and why. Nothing has changed, and there is nothing to clean up.
    Refused(KeepRefusal),
}

/// What merging the branch takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merging {
    /// The branch has nothing to merge, so keeping it only cleans up: no strategy, no
    /// squash message.
    pub is_nothing_to_merge: bool,
    /// What the merge commit strategy says beside it: `keeps the 2 commits`.
    pub merge_detail: String,
    /// While the session has uncommitted files, what the commit message field asks:
    /// `1 session file is uncommitted. Commit it first as`.
    pub uncommitted: Option<String>,
    /// Where the merge runs.
    pub place: Option<MergePlace>,
}

/// Where the merge runs: in the main checkout, with what it must be, or without one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergePlace {
    /// `The merge runs in the main checkout ~/code/shop`, or that Dailies merges without a
    /// checkout.
    pub label: String,
    /// What the main checkout must be; empty without a checkout.
    pub preconditions: Vec<Precondition>,
}

/// One thing the main checkout must be before Keep merges in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Precondition {
    /// What it found: `On main, the base branch`.
    pub title: String,
    pub is_passed: bool,
    /// For a failed one, what to do.
    pub fix: Option<String>,
    /// The active single sessions that fail it, which End can end.
    pub endable: Vec<EndableSession>,
}

/// An active single session in the main checkout, which the dialog offers to end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndableSession {
    /// `<project>/<slug>`.
    pub session: String,
    pub name: String,
}

/// In a `pull-request` project, how the dialog knows the branch landed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Landed {
    /// The code host says the pull request is merged.
    Merged(String),
    /// The code host can't be asked: the user confirms the branch was merged there.
    Confirm {
        /// Why Dailies asks.
        reason: String,
        /// The check box's label.
        label: String,
    },
}

/// Why Keep can't run yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeepRefusal {
    /// That nothing has changed, and why in a word.
    pub banner: String,
    /// What blocks Keep whatever the main checkout does, as the core says it.
    pub blocked: Option<String>,
    /// Otherwise, the main checkout and the preconditions it fails.
    pub place: Option<MergePlace>,
    /// What applies without a checkout.
    pub note: Option<String>,
}

/// The clean-up items, each ticked or not.
#[derive(Debug, Clone, Default, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesKeepCleanup", nullable)]
pub struct Cleanup {
    pub rows: Vec<CleanupRow>,
}

/// One check box under "Then clean up".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupRow {
    /// `processes`, `database`, `worktree` or `branch`.
    pub kind: String,
    /// `Remove the worktree`.
    pub title: String,
    /// What it removes: the session URL, the database, the worktree's path or the branch.
    pub name: Option<String>,
    /// Why it can't be unticked; `None` when it can.
    pub required: Option<String>,
    pub is_ticked: bool,
}

/// Merging conflicts: nothing changed.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesKeepConflict", nullable)]
pub struct KeepConflict {
    /// The conflicting files.
    pub files: Vec<String>,
    /// The session's agent runs, so the dialog can ask it to rebase.
    pub can_ask_agent: bool,
    /// The agent was asked: `Asked the agent to rebase onto main.`
    pub asked: Option<String>,
    /// What asking the agent sends it, for the user to copy when it isn't running.
    pub rebase_request: String,
}

/// What keeping did.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesKeptSummary", nullable)]
pub struct KeptSummary {
    /// `Kept feat-cart`.
    pub title: String,
    /// `Squashed into main as c0ffee1`.
    pub subtitle: String,
    /// `Removed the processes, the session database and the worktree.`
    pub removed: String,
    /// What the user chose to leave, no longer Dailies'.
    pub left_behind: Option<String>,
    /// What couldn't be removed, with why: keeping the session again retries it.
    pub failed: Vec<String>,
    /// What the main checkout may need; Dailies runs none of it.
    pub reminder: String,
    pub commands: Vec<ReminderCommand>,
}

/// A command the main checkout may need, for the user to copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderCommand {
    pub command: String,
    pub reason: String,
}

impl KeepCheck {
    fn of(check: &KeepCheckView) -> Self {
        let is_landing = check.landing == LandingModeView::PullRequest;
        let body = if check.is_merged {
            KeepBody::CleanUp
        } else if !check.can_keep {
            KeepBody::Refused(KeepRefusal::of(check))
        } else if is_landing {
            KeepBody::Landed(Landed::of(check))
        } else {
            KeepBody::Merge(Merging::of(check))
        };
        Self {
            title: format!("Keep {}", check.branch),
            subtitle: subtitle(check),
            body,
            footnote: footnote(check),
            keep_label: if check.is_merged { "Clean up" } else { "Keep" }.to_owned(),
            can_check_again: !check.can_keep,
        }
    }
}

/// What keeping does, under the title.
fn subtitle(check: &KeepCheckView) -> String {
    let base = &check.base_branch;
    if check.landing == LandingModeView::PullRequest {
        return match &check.pull_request {
            Some(pull_request) => format!(
                "Lands in {base} through #{}, so Keep merges nothing, then cleans up",
                pull_request.number
            ),
            None => format!("Lands in {base} through its pull request, so Keep merges nothing"),
        };
    }
    if check.is_merged {
        return format!("Merged into {base}; only the clean-up is left");
    }
    format!(
        "Merge into {base}, then clean up \u{b7} {} \u{b7} {} \u{b7} +{} \u{2212}{}",
        counted(check.commits, "commit"),
        counted(check.files, "file"),
        check.added,
        check.removed
    )
}

/// What clean-up never touches, and what happens on a conflict or to the pull request.
fn footnote(check: &KeepCheckView) -> String {
    let database = check.main_database.as_ref().map_or_else(
        || "The main checkout's database is never touched.".to_owned(),
        |database| format!("The main checkout's database {database} is never touched."),
    );
    let then = if check.landing == LandingModeView::PullRequest {
        "The branch on the remote and its pull request stay as they are.".to_owned()
    } else {
        format!(
            "On a merge conflict nothing changes, and Dailies offers to ask the agent to \
             rebase onto {}.",
            check.base_branch
        )
    };
    format!("Only resources Dailies created are removed. {database} {then}")
}

impl Merging {
    fn of(check: &KeepCheckView) -> Self {
        let uncommitted = match check.uncommitted.len() {
            0 => None,
            1 => Some("1 session file is uncommitted. Commit it first as".to_owned()),
            count => Some(format!(
                "{count} session files are uncommitted. Commit them first as"
            )),
        };
        Self {
            is_nothing_to_merge: check.is_nothing_to_merge,
            merge_detail: format!("keeps the {}", counted(check.commits, "commit")),
            uncommitted,
            place: MergePlace::of(check),
        }
    }
}

impl MergePlace {
    fn of(check: &KeepCheckView) -> Option<Self> {
        match check.place? {
            MergePlaceView::MainCheckout => Some(Self::main_checkout(check)),
            MergePlaceView::WithoutCheckout => Some(Self {
                label: format!(
                    "{} isn't checked out anywhere, so Dailies merges without a checkout.",
                    check.base_branch
                ),
                preconditions: Vec::new(),
            }),
        }
    }

    fn main_checkout(check: &KeepCheckView) -> Self {
        Self {
            label: format!(
                "The merge runs in the main checkout {}",
                tilde(&check.main_checkout, &glib::home_dir())
            ),
            preconditions: check
                .preconditions
                .iter()
                .map(|precondition| Precondition::of(precondition, &check.base_branch))
                .collect(),
        }
    }
}

impl Precondition {
    fn of(precondition: &PreconditionView, base: &str) -> Self {
        let is_passed = precondition.is_passed;
        let (title, fix) = match precondition.kind {
            PreconditionKind::OnBaseBranch => {
                let title = match (&precondition.instead, precondition.is_detached) {
                    (None, _) => format!("On {base}, the base branch"),
                    (Some(commit), true) => {
                        format!("Detached at {commit}, not the base branch {base}")
                    }
                    (Some(branch), false) => format!("On {branch}, not the base branch {base}"),
                };
                let fix = format!(
                    "Switch it to {base} yourself; Dailies never changes the main checkout's \
                     branch."
                );
                (title, fix)
            }
            PreconditionKind::NoUncommittedChanges => {
                let title = if is_passed {
                    "No uncommitted changes".to_owned()
                } else {
                    format!(
                        "{}: {}",
                        counted(
                            u64::try_from(precondition.files.len()).unwrap_or(u64::MAX),
                            "uncommitted change",
                        ),
                        precondition.files.join(", ")
                    )
                };
                (title, "Commit or stash them first.".to_owned())
            }
            PreconditionKind::NoActiveSingleSession => {
                let names = names(&precondition.sessions);
                let title = match precondition.sessions.len() {
                    _ if is_passed => "No active single session".to_owned(),
                    1 => format!("A single session is active: {names}"),
                    _ => format!("Single sessions are active: {names}"),
                };
                let fix = "End it first, so its agent isn't editing while the merge runs.";
                (title, fix.to_owned())
            }
        };
        let endable = if precondition.kind == PreconditionKind::NoActiveSingleSession {
            precondition
                .sessions
                .iter()
                .map(|single| EndableSession {
                    session: single.session.clone(),
                    name: single.name.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };
        Self {
            title,
            is_passed,
            fix: (!is_passed).then_some(fix),
            endable,
        }
    }
}

/// `Claude Code on main, Codex on main`.
fn names(sessions: &[ActiveSingleView]) -> String {
    sessions
        .iter()
        .map(|single| single.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

impl Landed {
    fn of(check: &KeepCheckView) -> Self {
        if let Some(reason) = &check.confirm_merged {
            return Self::Confirm {
                reason: format!("{}.", capitalised(reason)),
                label: format!(
                    "{} was merged into {} on the code host",
                    check.branch, check.base_branch
                ),
            };
        }
        let merged = check.pull_request.as_ref().map_or_else(
            || "The pull request is merged on the code host".to_owned(),
            |pull_request| format!("#{} is merged on the code host", pull_request.number),
        );
        Self::Merged(format!(
            "{merged}, so Keep merges nothing: it only cleans up."
        ))
    }
}

impl KeepRefusal {
    fn of(check: &KeepCheckView) -> Self {
        if let Some(blocked) = &check.blocked {
            return Self {
                banner: "Dailies can't keep this session. Nothing has changed.".to_owned(),
                blocked: Some(blocked.clone()),
                place: None,
                note: None,
            };
        }
        let is_main_checkout = check.place == Some(MergePlaceView::MainCheckout);
        Self {
            banner: "Dailies can't keep this session yet. It merges inside your main checkout, \
                     and the main checkout isn't ready. Nothing has changed."
                .to_owned(),
            blocked: None,
            place: is_main_checkout.then(|| MergePlace::main_checkout(check)),
            note: is_main_checkout.then(|| {
                format!(
                    "If {} isn't checked out anywhere, Dailies merges without a checkout and \
                     none of these apply.",
                    check.base_branch
                )
            }),
        }
    }
}

/// The clean-up items ticked. Which item needs which comes from the core (each item's
/// `requires`); this only follows it: ticking an item ticks what it requires, unticking one
/// unticks what requires it, and a required item never changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Selection {
    items: Vec<CleanupItemView>,
    ticked: HashSet<String>,
}

impl Selection {
    fn new(items: &[CleanupItemView]) -> Self {
        Self {
            items: items.to_vec(),
            ticked: items
                .iter()
                .filter(|item| item.is_ticked)
                .map(|item| item.kind.clone())
                .collect(),
        }
    }

    fn item(&self, kind: &str) -> Option<&CleanupItemView> {
        self.items.iter().find(|item| item.kind == kind)
    }

    fn toggle(&mut self, kind: &str) {
        let Some(item) = self.item(kind) else { return };
        if item.is_required {
            return;
        }
        if self.ticked.contains(kind) {
            self.untick(kind);
        } else {
            self.tick(kind);
        }
    }

    fn tick(&mut self, kind: &str) {
        if !self.ticked.insert(kind.to_owned()) {
            return;
        }
        let requires = self
            .item(kind)
            .map(|item| item.requires.clone())
            .unwrap_or_default();
        for required in requires {
            self.tick(&required);
        }
    }

    fn untick(&mut self, kind: &str) {
        if !self.ticked.remove(kind) {
            return;
        }
        let needing: Vec<String> = self
            .items
            .iter()
            .filter(|item| !item.is_required && item.requires.iter().any(|it| it == kind))
            .map(|item| item.kind.clone())
            .collect();
        for item in needing {
            self.untick(&item);
        }
    }

    /// The items to leave, for the core.
    fn leave(&self) -> Vec<String> {
        self.items
            .iter()
            .filter(|item| !self.ticked.contains(&item.kind))
            .map(|item| item.kind.clone())
            .collect()
    }

    fn cleanup(&self) -> Cleanup {
        Cleanup {
            rows: self
                .items
                .iter()
                .map(|item| CleanupRow {
                    kind: item.kind.clone(),
                    title: cleanup_title(item).to_owned(),
                    name: item.name.as_ref().map(|name| {
                        if item.kind == "worktree" {
                            tilde(std::path::Path::new(name), &glib::home_dir())
                        } else {
                            name.clone()
                        }
                    }),
                    required: item.is_required.then(|| {
                        "A kept session leaves Dailies, so its processes stop.".to_owned()
                    }),
                    is_ticked: self.ticked.contains(&item.kind),
                })
                .collect(),
        }
    }
}

/// What ticking `item` does.
fn cleanup_title(item: &CleanupItemView) -> &str {
    match item.kind.as_str() {
        "processes" if item.name.is_none() => "Stop the processes",
        "processes" => "Stop the processes and remove the session URL",
        "database" => "Drop the session database",
        "worktree" => "Remove the worktree",
        "branch" => "Delete the branch",
        other => other,
    }
}

impl KeptSummary {
    fn of(kept: &KeptView) -> Self {
        let base = &kept.base_branch;
        let subtitle = match (&kept.pull_request, &kept.commit) {
            (Some(pull_request), _) => format!(
                "Merged into {base} through #{}; Dailies merged nothing",
                pull_request.number
            ),
            (None, None) => format!("Nothing to merge into {base}"),
            (None, Some(commit)) => match kept.strategy.as_str() {
                "merge" => format!("Merged into {base} as {commit}"),
                "rebase" => format!("Rebased onto {base} at {commit}"),
                _ => format!("Squashed into {base} as {commit}"),
            },
        };
        // The processes always stop.
        let mut removed = vec!["the processes".to_owned()];
        removed.extend(kept.removed.iter().map(|owned| match owned.kind.as_str() {
            "route" => "the session URL".to_owned(),
            "database" => "the session database".to_owned(),
            "worktree" => "the worktree".to_owned(),
            "branch" => "the branch".to_owned(),
            _ => owned.name.clone(),
        }));
        let left: Vec<String> = kept.left_behind.iter().map(described).collect();
        Self {
            title: format!("Kept {}", kept.branch),
            subtitle,
            removed: format!("Removed {}.", sentence(&removed)),
            left_behind: (!left.is_empty())
                .then(|| format!("Left in place, and no longer Dailies': {}", sentence(&left))),
            failed: kept
                .failed
                .iter()
                .map(|failed| format!("{}: {}", described(&failed.resource), failed.problem))
                .collect(),
            reminder: kept.reminder.general.clone(),
            commands: kept
                .reminder
                .commands
                .iter()
                .map(|command| ReminderCommand {
                    command: command.command.clone(),
                    reason: command.reason.clone(),
                })
                .collect(),
        }
    }
}

/// As a sentence names `owned`: `the worktree ~/.dailies/…`.
pub(crate) fn described(owned: &OwnedView) -> String {
    let name = &owned.name;
    match owned.kind.as_str() {
        "route" => format!("the session URL {name}"),
        "database" => format!("the session database {name}"),
        "worktree" => format!(
            "the worktree {}",
            tilde(std::path::Path::new(name), &glib::home_dir())
        ),
        "branch" => format!("the branch {name}"),
        kind => format!("{kind} {name}"),
    }
}

/// `a`, `a and b`, `a, b and c`.
fn sentence(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

mod imp {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use dailies_core::view_models::KeepCheckView;
    use glib::prelude::*;
    use glib::subclass::prelude::*;

    use super::{Cleanup, KeepCheck, KeepConflict, KeepStrategy, KeptSummary, Selection};
    use crate::core::CoreApi;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::Keep)]
    pub struct Keep {
        /// `<project>/<slug>`.
        #[property(get)]
        pub(super) session: RefCell<String>,
        /// What the dialog shows of the Keep check; `None` until it was read.
        #[property(get, nullable)]
        pub(super) check: RefCell<Option<KeepCheck>>,
        /// The Keep check as the core said it last.
        pub(super) view: RefCell<Option<KeepCheckView>>,
        /// Why the Keep check couldn't be read the first time.
        #[property(get, nullable)]
        pub(super) check_problem: RefCell<Option<String>>,
        #[property(get, set = Self::pick_strategy, builder(KeepStrategy::default()))]
        pub(super) strategy: Cell<KeepStrategy>,
        /// The squash message: the core's until the user edits it.
        #[property(get, set = Self::edit_squash_message)]
        pub(super) squash_message: RefCell<String>,
        /// What to commit the session's uncommitted files with first.
        #[property(get, set = Self::edit_commit_message)]
        pub(super) commit_message: RefCell<String>,
        /// The user confirms the branch was merged on the code host, when the core asks.
        #[property(get, set = Self::confirm_merged)]
        pub(super) is_merge_confirmed: Cell<bool>,
        pub(super) selection: RefCell<Selection>,
        /// The clean-up items, each ticked or not; `None` until the check was read.
        #[property(get, nullable)]
        pub(super) cleanup: RefCell<Option<Cleanup>>,
        /// Merging conflicted, and nothing changed.
        #[property(get, nullable)]
        pub(super) conflict: RefCell<Option<KeepConflict>>,
        /// A `before_delete` hook failed after the merge, so nothing was removed: its
        /// output.
        #[property(get, nullable)]
        pub(super) hook_failure: RefCell<Option<String>>,
        /// Why keeping, ending a single session or asking the agent failed.
        #[property(get, nullable)]
        pub(super) problem: RefCell<Option<String>>,
        /// The core is reading the Keep check.
        #[property(get)]
        pub(super) is_checking: Cell<bool>,
        /// The core is keeping the session.
        #[property(get)]
        pub(super) is_keeping: Cell<bool>,
        /// Everything Keep needs is there, and nothing runs.
        #[property(name = "can-keep", get)]
        pub(super) is_keepable: Cell<bool>,
        /// What keeping did; the dialog shows it in place of the form.
        #[property(get, nullable)]
        pub(super) kept: RefCell<Option<KeptSummary>>,
        pub(super) core: RefCell<Option<Rc<dyn CoreApi>>>,
    }

    impl std::fmt::Debug for Keep {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Keep")
                .field("session", &self.session.borrow())
                .field("check", &self.check.borrow())
                .field("strategy", &self.strategy.get())
                .field("problem", &self.problem.borrow())
                .finish_non_exhaustive()
        }
    }

    impl Keep {
        fn pick_strategy(&self, strategy: KeepStrategy) {
            if self.strategy.replace(strategy) != strategy {
                self.obj().notify_strategy();
                self.obj().update();
            }
        }

        fn edit_squash_message(&self, message: String) {
            if *self.squash_message.borrow() != message {
                self.squash_message.replace(message);
                self.obj().notify_squash_message();
                self.obj().update();
            }
        }

        fn edit_commit_message(&self, message: String) {
            if *self.commit_message.borrow() != message {
                self.commit_message.replace(message);
                self.obj().notify_commit_message();
                self.obj().update();
            }
        }

        fn confirm_merged(&self, is_confirmed: bool) {
            if self.is_merge_confirmed.replace(is_confirmed) != is_confirmed {
                self.obj().notify_is_merge_confirmed();
                self.obj().update();
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Keep {
        const NAME: &'static str = "DailiesKeep";
        type Type = super::Keep;
    }

    #[glib::derived_properties]
    impl ObjectImpl for Keep {}
}

glib::wrapper! {
    /// The Keep dialog, while it is open.
    pub struct Keep(ObjectSubclass<imp::Keep>);
}

impl Keep {
    /// The dialog keeping the worktree session `session` names through `core`.
    pub(crate) fn new(core: Rc<dyn CoreApi>, session: &str) -> Self {
        let keep: Self = glib::Object::new();
        let imp = keep.imp();
        imp.core.replace(Some(core));
        imp.session.replace(session.to_owned());
        keep
    }

    /// Reads the Keep check again, as Check again does, keeping what the user typed and,
    /// while the clean-up items are the same, ticked.
    pub async fn read_check(&self) {
        let imp = self.imp();
        let core = imp.core.borrow().clone();
        let Some(core) = core else { return };
        self.set_checking(true);
        let read = core.keep_check(&self.session()).await;
        self.set_checking(false);
        match read {
            Ok(view) => self.show_check(view),
            Err(error) if imp.view.borrow().is_none() => {
                imp.check_problem.replace(Some(error.to_string()));
                self.notify_check_problem();
            }
            Err(error) => self.set_problem(Some(error.to_string())),
        }
        self.update();
    }

    fn show_check(&self, view: KeepCheckView) {
        let imp = self.imp();
        if imp.view.borrow().is_none() || imp.squash_message.borrow().is_empty() {
            self.set_squash_message(view.squash_message.as_str());
        }
        if imp.selection.borrow().items != view.cleanup {
            imp.selection.replace(Selection::new(&view.cleanup));
            self.show_cleanup();
        }
        let check = KeepCheck::of(&view);
        imp.view.replace(Some(view));
        if imp.check_problem.take().is_some() {
            self.notify_check_problem();
        }
        if *imp.check.borrow() != Some(check.clone()) {
            imp.check.replace(Some(check));
            self.notify_check();
        }
    }

    /// Ticks or unticks the clean-up item `kind`, and the items its ticking rules tie to it.
    pub fn toggle_cleanup(&self, kind: &str) {
        self.imp().selection.borrow_mut().toggle(kind);
        self.show_cleanup();
    }

    fn show_cleanup(&self) {
        let cleanup = Some(self.imp().selection.borrow().cleanup());
        if *self.imp().cleanup.borrow() != cleanup {
            self.imp().cleanup.replace(cleanup);
            self.notify_cleanup();
        }
    }

    /// Keeps the session with what the user picked, as Keep does, skipping the
    /// `before_delete` hooks when `skipping_hooks`, once it can. Whether the core kept it;
    /// otherwise the dialog shows the conflict, the failing hook or the refusal, and the
    /// Keep check read again.
    pub(crate) async fn keep(&self, skipping_hooks: bool) -> bool {
        let imp = self.imp();
        let core = imp.core.borrow().clone();
        let Some(core) = core else { return false };
        let can_keep =
            imp.is_keepable.get() || (skipping_hooks && imp.hook_failure.borrow().is_some());
        let Some(choices) = self.choices(skipping_hooks).filter(|_| can_keep) else {
            return false;
        };
        let reference = self.session();
        self.set_keeping(true);
        self.set_conflict(None);
        self.set_hook_failure(None);
        self.set_problem(None);
        info!(session = %reference, strategy = ?choices.strategy, leave = ?choices.leave, "keeping a session");
        let outcome = core.keep_session(&reference, choices).await;
        self.set_keeping(false);
        match outcome {
            Ok(KeepOutcomeView::Kept(kept)) => {
                info!(session = %reference, "kept a session");
                imp.kept.replace(Some(KeptSummary::of(&kept)));
                self.notify_kept();
                self.update();
                return true;
            }
            Ok(KeepOutcomeView::Conflict(conflict)) => {
                info!(session = %reference, files = conflict.files.len(), "keeping conflicts");
                self.set_conflict(Some(conflict_of(&conflict)));
            }
            Err(CoreError::Api(error)) if error.kind == ErrorKind::HookFailed => {
                info!(session = %reference, "a before_delete hook failed after the merge");
                self.set_hook_failure(Some(error.message));
                self.read_check().await;
            }
            Err(error) => {
                info!(%error, session = %reference, "the core refused to keep the session");
                self.set_problem(Some(error.to_string()));
                self.read_check().await;
            }
        }
        false
    }

    /// What keeping sends the core, once the check was read.
    fn choices(&self, skipping_hooks: bool) -> Option<KeepChoices> {
        let imp = self.imp();
        let view = imp.view.borrow();
        let view = view.as_ref()?;
        let strategy = imp.strategy.get();
        let squash_message = imp.squash_message.borrow().clone();
        // An untouched squash message lets the core name the commit it is about to make.
        let message = (strategy == KeepStrategy::Squash && squash_message != view.squash_message)
            .then_some(squash_message);
        let is_landing = view.landing == LandingModeView::PullRequest;
        Some(KeepChoices {
            strategy: Some(strategy.as_str().to_owned()),
            message,
            commit_message: (!view.uncommitted.is_empty())
                .then(|| imp.commit_message.borrow().clone()),
            leave: imp.selection.borrow().leave(),
            before_delete: if skipping_hooks {
                BeforeDelete::Skip
            } else {
                BeforeDelete::Run
            },
            merged_confirmed: is_landing && imp.is_merge_confirmed.get(),
        })
    }

    /// Asks the session's agent to rebase and resolve the conflict, as the conflict's
    /// button does.
    pub async fn ask_agent_to_rebase(&self) {
        let imp = self.imp();
        let core = imp.core.borrow().clone();
        let (Some(core), Some(conflict)) = (core, self.conflict()) else {
            return;
        };
        if !conflict.can_ask_agent || conflict.asked.is_some() {
            return;
        }
        let reference = self.session();
        info!(session = %reference, "asking the agent to rebase");
        match core.ask_agent_to_rebase(&reference).await {
            Ok(_) => {
                let base = imp
                    .view
                    .borrow()
                    .as_ref()
                    .map(|view| view.base_branch.clone())
                    .unwrap_or_default();
                self.set_conflict(Some(KeepConflict {
                    asked: Some(format!("Asked the agent to rebase onto {base}.")),
                    ..conflict
                }));
            }
            Err(error) => {
                info!(%error, session = %reference, "the core refused to ask the agent");
                self.set_problem(Some(error.to_string()));
            }
        }
    }

    /// Ends the active single session `reference` names, as its precondition's End does,
    /// then reads the Keep check again.
    pub(crate) async fn end_single_session(&self, reference: &str) {
        let core = self.imp().core.borrow().clone();
        let Some(core) = core else { return };
        info!(
            session = reference,
            "ending a single session to keep another"
        );
        if let Err(error) = core.end_session(reference).await {
            info!(%error, session = reference, "the core refused to end the session");
            self.set_problem(Some(error.to_string()));
        }
        self.read_check().await;
    }

    fn set_checking(&self, is_checking: bool) {
        if self.imp().is_checking.replace(is_checking) != is_checking {
            self.notify_is_checking();
        }
        self.update();
    }

    fn set_keeping(&self, is_keeping: bool) {
        if self.imp().is_keeping.replace(is_keeping) != is_keeping {
            self.notify_is_keeping();
        }
        self.update();
    }

    fn set_conflict(&self, conflict: Option<KeepConflict>) {
        if *self.imp().conflict.borrow() != conflict {
            self.imp().conflict.replace(conflict);
            self.notify_conflict();
        }
    }

    fn set_hook_failure(&self, failure: Option<String>) {
        if *self.imp().hook_failure.borrow() != failure {
            self.imp().hook_failure.replace(failure);
            self.notify_hook_failure();
        }
    }

    fn set_problem(&self, problem: Option<String>) {
        if *self.imp().problem.borrow() != problem {
            self.imp().problem.replace(problem);
            self.notify_problem();
        }
    }

    /// Sets whether Keep can go ahead with what the form shows now.
    fn update(&self) {
        let imp = self.imp();
        let can_keep = {
            let view = imp.view.borrow();
            view.as_ref().is_some_and(|view| {
                let is_filled = |text: &RefCell<String>| !text.borrow().trim().is_empty();
                let is_ready = if view.is_merged {
                    true
                } else if view.landing == LandingModeView::PullRequest {
                    view.confirm_merged.is_none() || imp.is_merge_confirmed.get()
                } else {
                    let needs_squash_message =
                        imp.strategy.get() == KeepStrategy::Squash && !view.is_nothing_to_merge;
                    (view.uncommitted.is_empty() || is_filled(&imp.commit_message))
                        && (!needs_squash_message || is_filled(&imp.squash_message))
                };
                view.can_keep && is_ready
            }) && !imp.is_checking.get()
                && !imp.is_keeping.get()
                && imp.kept.borrow().is_none()
        };
        if imp.is_keepable.replace(can_keep) != can_keep {
            self.notify_can_keep();
        }
    }
}

/// What the dialog shows of `conflict`.
fn conflict_of(conflict: &KeepConflictView) -> KeepConflict {
    KeepConflict {
        files: conflict.files.clone(),
        can_ask_agent: conflict.can_ask_agent,
        asked: None,
        rebase_request: conflict.rebase_request.clone(),
    }
}
