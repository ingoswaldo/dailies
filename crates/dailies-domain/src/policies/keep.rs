//! Keep (RV-6): merge a worktree session's branch into its base branch, then remove the
//! owned resources the user ticked. These rules decide where the merge may run, what the
//! Keep dialog offers to clean up, the squash message it starts from, and what the main
//! checkout may need afterwards. Dailies never changes the main checkout's branch, and never
//! runs anything there (ADR-0004).

use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::config::presets::Migrations;
use crate::config::schema::DependencyPair;
use crate::database::DbRef;
use crate::session::{OwnedResource, ResourceKind};
use crate::session_url::https_url;

/// How Keep merges the session's branch into its base branch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Strategy {
    /// One new commit on the base branch with the branch's changes; the branch's commits
    /// don't become part of the base branch's history.
    #[default]
    Squash,
    /// A merge commit with two parents, the base branch's then the branch's.
    MergeCommit,
    /// The branch's commits replayed on the base branch, which fast-forwards to them.
    Rebase,
}

impl Strategy {
    /// `squash`, `merge` or `rebase`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Squash => "squash",
            Self::MergeCommit => "merge",
            Self::Rebase => "rebase",
        }
    }
}

impl fmt::Display for Strategy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Strategy {
    type Err = UnknownStrategy;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "squash" => Ok(Self::Squash),
            "merge" => Ok(Self::MergeCommit),
            "rebase" => Ok(Self::Rebase),
            _ => Err(UnknownStrategy(text.to_owned())),
        }
    }
}

/// Text that names no Keep strategy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownStrategy(String);

impl fmt::Display for UnknownStrategy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "there is no Keep strategy `{}`; the strategies are: squash, merge, rebase",
            self.0
        )
    }
}

impl Error for UnknownStrategy {}

/// What the main checkout has checked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MainHead {
    Branch(String),
    /// A detached `HEAD`, at this short commit.
    Detached(String),
}

/// An active single session (SE-5), which works in the main checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSingle {
    /// `<project>/<slug>`.
    pub reference: String,
    /// `<agent> on <branch>`.
    pub name: String,
}

/// What git and the store say about the main checkout and the base branch, as of now.
#[derive(Debug, Clone, Copy)]
pub struct MainCheckoutFacts<'a> {
    pub base_branch: &'a str,
    pub main_checkout: &'a Path,
    pub head: &'a MainHead,
    /// Its files with changes that aren't committed, untracked ones included and ignored
    /// ones left out.
    pub uncommitted: &'a [String],
    pub active_singles: &'a [ActiveSingle],
    /// The folder of every work tree that has the base branch checked out.
    pub base_checked_out_at: &'a [PathBuf],
}

/// One thing the main checkout must be before Keep merges in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Precondition {
    /// It is on the base branch; `instead` is what it is on otherwise.
    OnBaseBranch { instead: Option<MainHead> },
    /// It has no uncommitted changes; `files` are the ones it has.
    NoUncommittedChanges { files: Vec<String> },
    /// No single session works in it; `sessions` are the ones that do.
    NoActiveSingleSession { sessions: Vec<ActiveSingle> },
}

impl Precondition {
    pub fn is_passed(&self) -> bool {
        match self {
            Self::OnBaseBranch { instead } => instead.is_none(),
            Self::NoUncommittedChanges { files } => files.is_empty(),
            Self::NoActiveSingleSession { sessions } => sessions.is_empty(),
        }
    }
}

/// Where Keep merges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergePlace {
    /// In the main checkout, which has the base branch checked out, once every
    /// precondition passes.
    MainCheckout { preconditions: Vec<Precondition> },
    /// Nothing has the base branch checked out, so only its ref moves.
    WithoutCheckout,
}

impl MergePlace {
    /// Whether every precondition passes, so the merge may run.
    pub fn is_ready(&self) -> bool {
        match self {
            Self::MainCheckout { preconditions } => {
                preconditions.iter().all(Precondition::is_passed)
            }
            Self::WithoutCheckout => true,
        }
    }
}

/// Why Keep can't run at all, whatever the main checkout does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocked {
    /// The base branch no longer exists.
    BaseGone { base_branch: String },
    /// The base branch is checked out in a work tree other than the main checkout, where
    /// Dailies doesn't merge.
    BaseInOtherWorktree { base_branch: String, path: PathBuf },
    /// The session's branch no longer exists.
    BranchGone { branch: String },
    /// The session's worktree, or git's link to it, no longer exists.
    WorktreeGone { path: PathBuf },
}

impl fmt::Display for Blocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BaseGone { base_branch } => write!(
                f,
                "the base branch {base_branch} no longer exists, so there is nothing to merge \
                 into; cut the session instead"
            ),
            Self::BaseInOtherWorktree { base_branch, path } => write!(
                f,
                "the base branch {base_branch} is checked out in the worktree {}, and Dailies \
                 merges only in the main checkout or without a checkout; switch that worktree to \
                 another branch first",
                path.display()
            ),
            Self::BranchGone { branch } => write!(
                f,
                "the session's branch {branch} no longer exists, so there is nothing to merge; \
                 cut the session instead"
            ),
            Self::WorktreeGone { path } => write!(
                f,
                "the session's worktree {} is missing, so its uncommitted files can't be \
                 committed; cut the session instead",
                path.display()
            ),
        }
    }
}

impl Error for Blocked {}

/// Where Keep merges, from `facts` (RV-6): in the main checkout when it has the base branch
/// checked out, with its preconditions; without a checkout when nothing has. Refused when
/// another work tree has the base branch checked out.
pub fn merge_place(facts: &MainCheckoutFacts<'_>) -> Result<MergePlace, Blocked> {
    if let Some(other) = facts
        .base_checked_out_at
        .iter()
        .find(|path| path.as_path() != facts.main_checkout)
    {
        return Err(Blocked::BaseInOtherWorktree {
            base_branch: facts.base_branch.to_owned(),
            path: other.clone(),
        });
    }
    if facts.base_checked_out_at.is_empty() {
        return Ok(MergePlace::WithoutCheckout);
    }
    let instead = match facts.head {
        MainHead::Branch(branch) if branch == facts.base_branch => None,
        head => Some(head.clone()),
    };
    Ok(MergePlace::MainCheckout {
        preconditions: vec![
            Precondition::OnBaseBranch { instead },
            Precondition::NoUncommittedChanges {
                files: facts.uncommitted.to_vec(),
            },
            Precondition::NoActiveSingleSession {
                sessions: facts.active_singles.to_vec(),
            },
        ],
    })
}

/// One checkbox under "Then clean up": a kind of owned resource Keep removes when it is
/// ticked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CleanupKind {
    /// Stop the processes and remove the session URL. Always ticked: a kept session leaves
    /// Dailies, so nothing would supervise its processes or serve its route.
    Processes,
    /// Drop the session database.
    Database,
    /// Remove the worktree.
    Worktree,
    /// Delete the branch.
    Branch,
}

impl CleanupKind {
    /// `processes`, `database`, `worktree` or `branch`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Processes => "processes",
            Self::Database => "database",
            Self::Worktree => "worktree",
            Self::Branch => "branch",
        }
    }
}

impl fmt::Display for CleanupKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CleanupKind {
    type Err = SelectionError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "processes" => Ok(Self::Processes),
            "database" => Ok(Self::Database),
            "worktree" => Ok(Self::Worktree),
            "branch" => Ok(Self::Branch),
            _ => Err(SelectionError::Unknown(text.to_owned())),
        }
    }
}

/// One clean-up item of a session, ticked by default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupItem {
    pub kind: CleanupKind,
    /// What it names, as the Keep dialog shows it: the session URL's host and port, the
    /// database's name or SQLite file, the worktree's path, the branch. `None` for
    /// processes without a session URL.
    pub name: Option<String>,
    /// It can't be unticked.
    pub is_required: bool,
    /// The items that must be ticked when this one is: git can't delete a branch a
    /// worktree has checked out, and a SQLite session database in the worktree goes with
    /// it.
    pub requires: Vec<CleanupKind>,
    /// The owned resources it removes.
    pub resources: Vec<OwnedResource>,
}

/// The clean-up items of a session that owns `owned`, whose worktree is `worktree` and
/// whose session URL is served on `proxy_port`: processes always, then one item for each
/// kind of resource it owns, in the order the Keep dialog lists them.
pub fn cleanup_items(
    owned: &[OwnedResource],
    worktree: &Path,
    proxy_port: u16,
) -> Vec<CleanupItem> {
    let of = |kind| -> Vec<OwnedResource> {
        owned
            .iter()
            .filter(|resource| resource.kind == kind)
            .cloned()
            .collect()
    };
    let routes = of(ResourceKind::Route);
    let databases = of(ResourceKind::Database);
    let worktrees = of(ResourceKind::Worktree);
    let branches = of(ResourceKind::Branch);
    let database_in_worktree = databases.iter().any(|resource| {
        matches!(resource.name.parse(), Ok(DbRef::SqliteFile(file)) if file.starts_with(worktree))
    });

    let mut items = vec![CleanupItem {
        kind: CleanupKind::Processes,
        name: routes.first().map(|route| {
            let url = https_url(&route.name, proxy_port);
            url.trim_start_matches("https://").to_owned()
        }),
        is_required: true,
        requires: Vec::new(),
        resources: routes,
    }];
    if let Some(database) = databases.first() {
        items.push(CleanupItem {
            kind: CleanupKind::Database,
            name: Some(match database.name.parse() {
                Ok(DbRef::Mysql { name, .. }) => name,
                _ => database.name.clone(),
            }),
            is_required: false,
            requires: Vec::new(),
            resources: databases,
        });
    }
    if let Some(path) = worktrees.first() {
        items.push(CleanupItem {
            kind: CleanupKind::Worktree,
            name: Some(path.name.clone()),
            is_required: false,
            requires: if database_in_worktree {
                vec![CleanupKind::Database]
            } else {
                Vec::new()
            },
            resources: worktrees,
        });
    }
    if let Some(branch) = branches.first() {
        let requires = items
            .iter()
            .any(|item| item.kind == CleanupKind::Worktree)
            .then_some(CleanupKind::Worktree)
            .into_iter()
            .collect();
        items.push(CleanupItem {
            kind: CleanupKind::Branch,
            name: Some(branch.name.clone()),
            is_required: false,
            requires,
            resources: branches,
        });
    }
    items
}

/// What Keep removes when the user leaves `leave`: every other item, less any that
/// requires one left, so leaving the worktree leaves the branch too. Refused when `leave`
/// names a required item, or one the session doesn't have.
pub fn ticked(
    items: &[CleanupItem],
    leave: &[CleanupKind],
) -> Result<Vec<CleanupKind>, SelectionError> {
    let mut left: Vec<CleanupKind> = Vec::new();
    for &kind in leave {
        let item = items
            .iter()
            .find(|item| item.kind == kind)
            .ok_or(SelectionError::NotAnItem(kind))?;
        if item.is_required {
            return Err(SelectionError::Required(kind));
        }
        left.push(kind);
    }
    // An item that requires a left one is left too, and so on down the chain.
    loop {
        let more: Vec<CleanupKind> = items
            .iter()
            .filter(|item| !left.contains(&item.kind))
            .filter(|item| item.requires.iter().any(|kind| left.contains(kind)))
            .map(|item| item.kind)
            .collect();
        if more.is_empty() {
            break;
        }
        left.extend(more);
    }
    Ok(items
        .iter()
        .map(|item| item.kind)
        .filter(|kind| !left.contains(kind))
        .collect())
}

/// Why a clean-up selection is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionError {
    /// Not the name of a clean-up item.
    Unknown(String),
    /// The session has no such item: it doesn't own that kind of resource.
    NotAnItem(CleanupKind),
    /// The item can't be left.
    Required(CleanupKind),
}

impl fmt::Display for SelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(text) => write!(
                f,
                "there is no clean-up item `{text}`; the items are: processes, database, \
                 worktree, branch"
            ),
            Self::NotAnItem(kind) => write!(
                f,
                "the session has no {kind} that Dailies created, so there is none to leave"
            ),
            Self::Required(_) => f.write_str(
                "the processes and the session URL can't be left: a kept session leaves \
                 Dailies, so its processes stop",
            ),
        }
    }
}

impl Error for SelectionError {}

/// The squash message the Keep dialog starts from (RV-6), for the branch `branch` whose
/// commits the base branch doesn't have are `messages`, each in full, oldest first: one
/// commit's message as it is; for several, the branch name, then each commit's subject on
/// a line `- <subject>`; the branch name when there are none.
pub fn default_squash_message(branch: &str, messages: &[String]) -> String {
    match messages {
        [] => branch.to_owned(),
        [message] => message.trim().to_owned(),
        messages => {
            let subjects: Vec<String> = messages
                .iter()
                .map(|message| format!("- {}", message.lines().next().unwrap_or_default().trim()))
                .collect();
            format!("{branch}\n\n{}", subjects.join("\n"))
        }
    }
}

/// What Dailies asks a session's agent to do when merging its branch conflicts in `files`.
pub fn rebase_request(base_branch: &str, files: &[String]) -> String {
    let files: Vec<String> = files.iter().map(|file| format!("`{file}`")).collect();
    format!(
        "Rebase this branch onto `{base_branch}` and resolve the conflicts in {}. Commit when \
         done.",
        files.join(", ")
    )
}

/// What Keep tells the user once it merged: the main checkout may need these, and Dailies
/// doesn't run anything there (ADR-0004).
pub const MAIN_CHECKOUT_REMINDER: &str = "Your main checkout may need a migration or an install. \
     Dailies doesn't run anything there; run these yourself where you run the app.";

/// How a merge changed a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathChange {
    Added,
    Modified,
    Deleted,
}

/// A path a merge changed, relative to the top of the checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedPath {
    pub path: String,
    pub change: PathChange,
}

/// A command the main checkout may need after Keep, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderCommand {
    pub command: String,
    pub reason: String,
}

/// The commands the main checkout may need once the merge changed `changed` (RV-6): the
/// stack's `migrations` command when the merge added migrations, listing them, then each
/// `[[install]]` pair's command whose lockfile changed. Shown with
/// [`MAIN_CHECKOUT_REMINDER`], which applies even when this is empty.
pub fn reminder(
    changed: &[ChangedPath],
    install: &[DependencyPair],
    migrations: Option<Migrations>,
) -> Vec<ReminderCommand> {
    let mut commands = Vec::new();
    if let Some(migrations) = migrations {
        let folder = format!("{}/", migrations.dir);
        let added: Vec<&str> = changed
            .iter()
            .filter(|path| path.change == PathChange::Added)
            .filter_map(|path| path.path.strip_prefix(&folder))
            .map(|name| name.strip_suffix(".php").unwrap_or(name))
            .collect();
        if !added.is_empty() {
            commands.push(ReminderCommand {
                command: migrations.command.to_owned(),
                reason: format!("Adds {}", added.join(", ")),
            });
        }
    }
    for pair in install {
        let lockfile = pair.lockfile.as_str();
        if changed.iter().any(|path| path.path == lockfile) {
            commands.push(ReminderCommand {
                command: pair.command.as_str().to_owned(),
                reason: format!("{lockfile} changed"),
            });
        }
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "/Users/me/Code/shop";

    fn facts<'a>(
        head: &'a MainHead,
        uncommitted: &'a [String],
        active_singles: &'a [ActiveSingle],
        base_checked_out_at: &'a [PathBuf],
    ) -> MainCheckoutFacts<'a> {
        MainCheckoutFacts {
            base_branch: "main",
            main_checkout: Path::new(MAIN),
            head,
            uncommitted,
            active_singles,
            base_checked_out_at,
        }
    }

    fn on(branch: &str) -> MainHead {
        MainHead::Branch(branch.to_owned())
    }

    #[test]
    fn strategies_round_trip_through_their_names_and_squash_is_the_default() {
        for strategy in [Strategy::Squash, Strategy::MergeCommit, Strategy::Rebase] {
            assert_eq!(strategy.as_str().parse::<Strategy>(), Ok(strategy));
        }
        assert_eq!(Strategy::default(), Strategy::Squash);
        assert_eq!(
            "ff".parse::<Strategy>().unwrap_err().to_string(),
            "there is no Keep strategy `ff`; the strategies are: squash, merge, rebase"
        );
    }

    #[test]
    fn a_clean_main_checkout_on_the_base_branch_passes_every_precondition() {
        let head = on("main");
        let at = [PathBuf::from(MAIN)];

        let place = merge_place(&facts(&head, &[], &[], &at)).unwrap();

        assert_eq!(
            place,
            MergePlace::MainCheckout {
                preconditions: vec![
                    Precondition::OnBaseBranch { instead: None },
                    Precondition::NoUncommittedChanges { files: Vec::new() },
                    Precondition::NoActiveSingleSession {
                        sessions: Vec::new()
                    },
                ]
            }
        );
        assert!(place.is_ready());
    }

    #[test]
    fn uncommitted_changes_in_the_main_checkout_fail_with_the_files() {
        let head = on("main");
        let files = ["routes/web.php".to_owned(), ".env.example".to_owned()];
        let at = [PathBuf::from(MAIN)];

        let place = merge_place(&facts(&head, &files, &[], &at)).unwrap();

        let MergePlace::MainCheckout { preconditions } = &place else {
            panic!("{place:?}");
        };
        assert_eq!(
            preconditions[1],
            Precondition::NoUncommittedChanges {
                files: files.to_vec()
            }
        );
        assert!(!preconditions[1].is_passed());
        assert!(preconditions[0].is_passed() && preconditions[2].is_passed());
        assert!(!place.is_ready());
    }

    #[test]
    fn an_active_single_session_fails_with_its_name_and_reference() {
        let head = on("main");
        let singles = [ActiveSingle {
            reference: "shop/claude-code-on-main".to_owned(),
            name: "Claude Code on main".to_owned(),
        }];
        let at = [PathBuf::from(MAIN)];

        let place = merge_place(&facts(&head, &[], &singles, &at)).unwrap();

        let MergePlace::MainCheckout { preconditions } = &place else {
            panic!("{place:?}");
        };
        assert_eq!(
            preconditions[2],
            Precondition::NoActiveSingleSession {
                sessions: singles.to_vec()
            }
        );
        assert!(!place.is_ready());
    }

    /// RV-6: with the base branch checked out nowhere, the main checkout's branch doesn't
    /// matter, so neither do its changes or single sessions.
    #[test]
    fn a_main_checkout_on_another_branch_merges_without_a_checkout_when_nothing_has_the_base() {
        let head = on("fix-typo");
        let files = ["routes/web.php".to_owned()];
        let singles = [ActiveSingle {
            reference: "shop/claude-code-on-fix-typo".to_owned(),
            name: "Claude Code on fix-typo".to_owned(),
        }];

        let place = merge_place(&facts(&head, &files, &singles, &[])).unwrap();

        assert_eq!(place, MergePlace::WithoutCheckout);
        assert!(place.is_ready());
    }

    #[test]
    fn a_detached_main_checkout_merges_without_a_checkout() {
        let head = MainHead::Detached("1a2b3c4".to_owned());

        let place = merge_place(&facts(&head, &[], &[], &[])).unwrap();

        assert_eq!(place, MergePlace::WithoutCheckout);
    }

    #[test]
    fn the_base_branch_checked_out_in_another_worktree_blocks_keep_and_names_it() {
        let head = on("fix-typo");
        let at = [PathBuf::from("/Users/me/Code/shop-hotfix")];

        let blocked = merge_place(&facts(&head, &[], &[], &at)).unwrap_err();

        assert_eq!(
            blocked,
            Blocked::BaseInOtherWorktree {
                base_branch: "main".to_owned(),
                path: PathBuf::from("/Users/me/Code/shop-hotfix"),
            }
        );
        assert!(blocked.to_string().contains("/Users/me/Code/shop-hotfix"));
    }

    const WORKTREE: &str = "/Users/me/.dailies/worktrees/shop/feat-x";

    fn owned(kind: ResourceKind, name: &str) -> OwnedResource {
        OwnedResource {
            kind,
            name: name.to_owned(),
        }
    }

    /// What a session owns once setup finished, in the order it was created.
    fn full_session(database: &str) -> Vec<OwnedResource> {
        vec![
            owned(ResourceKind::Branch, "feat-x"),
            owned(ResourceKind::Worktree, WORKTREE),
            owned(ResourceKind::Database, database),
            owned(ResourceKind::Route, "feat-x.shop.localhost"),
        ]
    }

    fn summary(items: &[CleanupItem]) -> Vec<(CleanupKind, Option<&str>, bool, Vec<CleanupKind>)> {
        items
            .iter()
            .map(|item| {
                (
                    item.kind,
                    item.name.as_deref(),
                    item.is_required,
                    item.requires.clone(),
                )
            })
            .collect()
    }

    #[test]
    fn each_owned_resource_is_an_item_and_processes_are_required_and_the_branch_needs_the_worktree()
    {
        let owned = full_session("mysql://127.0.0.1:3306/shop_feat_x");

        let items = cleanup_items(&owned, Path::new(WORKTREE), 7443);

        assert_eq!(
            summary(&items),
            [
                (
                    CleanupKind::Processes,
                    Some("feat-x.shop.localhost:7443"),
                    true,
                    vec![]
                ),
                (CleanupKind::Database, Some("shop_feat_x"), false, vec![]),
                (CleanupKind::Worktree, Some(WORKTREE), false, vec![]),
                (
                    CleanupKind::Branch,
                    Some("feat-x"),
                    false,
                    vec![CleanupKind::Worktree]
                ),
            ]
        );
        assert_eq!(items[0].resources, [owned[3].clone()]);
        assert_eq!(items[3].resources, [owned[0].clone()]);
    }

    #[test]
    fn a_sqlite_session_database_inside_the_worktree_goes_with_it() {
        let file = format!("{WORKTREE}/database/database.sqlite");
        let owned = full_session(&file);

        let items = cleanup_items(&owned, Path::new(WORKTREE), 443);

        assert_eq!(
            summary(&items)[1..3],
            [
                (CleanupKind::Database, Some(file.as_str()), false, vec![]),
                (
                    CleanupKind::Worktree,
                    Some(WORKTREE),
                    false,
                    vec![CleanupKind::Database]
                ),
            ]
        );
        assert_eq!(items[0].name.as_deref(), Some("feat-x.shop.localhost"));
    }

    #[test]
    fn a_session_without_a_url_or_database_still_stops_its_processes() {
        let owned = [
            owned(ResourceKind::Branch, "feat-x"),
            owned(ResourceKind::Worktree, WORKTREE),
        ];

        let items = cleanup_items(&owned, Path::new(WORKTREE), 7443);

        let kinds: Vec<_> = items.iter().map(|item| item.kind).collect();
        assert_eq!(
            kinds,
            [
                CleanupKind::Processes,
                CleanupKind::Worktree,
                CleanupKind::Branch
            ]
        );
        assert_eq!(items[0].name, None);
        assert_eq!(items[0].resources, []);
    }

    #[test]
    fn leaving_nothing_ticks_every_item_and_leaving_the_worktree_leaves_the_branch() {
        let items = cleanup_items(&full_session("mysql://db:3306/x"), Path::new(WORKTREE), 1);

        assert_eq!(
            ticked(&items, &[]),
            Ok(vec![
                CleanupKind::Processes,
                CleanupKind::Database,
                CleanupKind::Worktree,
                CleanupKind::Branch
            ])
        );
        assert_eq!(
            ticked(&items, &[CleanupKind::Worktree]),
            Ok(vec![CleanupKind::Processes, CleanupKind::Database])
        );
        assert_eq!(
            ticked(&items, &[CleanupKind::Database]),
            Ok(vec![
                CleanupKind::Processes,
                CleanupKind::Worktree,
                CleanupKind::Branch
            ])
        );
    }

    #[test]
    fn leaving_a_sqlite_database_in_the_worktree_leaves_the_worktree_and_the_branch() {
        let file = format!("{WORKTREE}/database/database.sqlite");
        let items = cleanup_items(&full_session(&file), Path::new(WORKTREE), 1);

        assert_eq!(
            ticked(&items, &[CleanupKind::Database]),
            Ok(vec![CleanupKind::Processes])
        );
    }

    #[test]
    fn an_invalid_selection_is_refused() {
        let items = cleanup_items(
            &[owned(ResourceKind::Worktree, WORKTREE)],
            Path::new(WORKTREE),
            1,
        );

        assert_eq!(
            ticked(&items, &[CleanupKind::Processes]),
            Err(SelectionError::Required(CleanupKind::Processes))
        );
        assert_eq!(
            ticked(&items, &[CleanupKind::Branch]),
            Err(SelectionError::NotAnItem(CleanupKind::Branch))
        );
        assert_eq!(
            "volume".parse::<CleanupKind>(),
            Err(SelectionError::Unknown("volume".to_owned()))
        );
    }

    #[test]
    fn one_commit_squashes_with_its_whole_message() {
        let message = "Wire Payment Element to checkout\n\nIt replaces the card form.\n";

        assert_eq!(
            default_squash_message("feat-checkout-v2", &[message.to_owned()]),
            "Wire Payment Element to checkout\n\nIt replaces the card form."
        );
    }

    #[test]
    fn several_commits_squash_under_the_branch_name_with_their_subjects_oldest_first() {
        let messages = [
            "Add the cart\n\nWith a body that isn't listed.".to_owned(),
            "Add the checkout".to_owned(),
            "Fix the total\n".to_owned(),
        ];

        assert_eq!(
            default_squash_message("feat-checkout-v2", &messages),
            "feat-checkout-v2\n\n- Add the cart\n- Add the checkout\n- Fix the total"
        );
        assert_eq!(default_squash_message("feat-x", &[]), "feat-x");
    }

    #[test]
    fn the_rebase_request_names_the_base_branch_and_the_conflicting_files() {
        assert_eq!(
            rebase_request(
                "main",
                &["app/Cart.php".to_owned(), "routes/web.php".to_owned()]
            ),
            "Rebase this branch onto `main` and resolve the conflicts in `app/Cart.php`, \
             `routes/web.php`. Commit when done."
        );
    }

    fn change(path: &str, change: PathChange) -> ChangedPath {
        ChangedPath {
            path: path.to_owned(),
            change,
        }
    }

    /// The Laravel preset's dependency pairs for a project with an npm lockfile.
    fn laravel_install() -> Vec<DependencyPair> {
        crate::config::presets::Stack::Laravel
            .preset(|file| file == "package-lock.json")
            .install
            .unwrap()
    }

    fn laravel_migrations() -> Option<Migrations> {
        crate::config::presets::Stack::Laravel.migrations()
    }

    fn shown(commands: &[ReminderCommand]) -> Vec<(&str, &str)> {
        commands
            .iter()
            .map(|command| (command.command.as_str(), command.reason.as_str()))
            .collect()
    }

    #[test]
    fn a_changed_composer_lock_reminds_to_install_with_composer() {
        let changed = [
            change("composer.lock", PathChange::Modified),
            change("app/Cart.php", PathChange::Added),
        ];

        let commands = reminder(&changed, &laravel_install(), laravel_migrations());

        assert_eq!(
            shown(&commands),
            [("composer install", "composer.lock changed")]
        );
    }

    #[test]
    fn a_changed_javascript_lockfile_reminds_to_install_with_its_package_manager() {
        let changed = [change("package-lock.json", PathChange::Modified)];

        let commands = reminder(&changed, &laravel_install(), laravel_migrations());

        assert_eq!(shown(&commands), [("npm ci", "package-lock.json changed")]);
    }

    #[test]
    fn added_migrations_remind_to_migrate_first_listing_them() {
        let changed = [
            change("composer.lock", PathChange::Modified),
            change(
                "database/migrations/2026_11_02_140211_add_payment_intent_to_orders.php",
                PathChange::Added,
            ),
            change(
                "database/migrations/2026_11_03_090000_add_refunds.php",
                PathChange::Added,
            ),
            change(
                "database/migrations/2024_01_01_000000_create_users_table.php",
                PathChange::Modified,
            ),
        ];

        let commands = reminder(&changed, &laravel_install(), laravel_migrations());

        assert_eq!(
            shown(&commands),
            [
                (
                    "php artisan migrate",
                    "Adds 2026_11_02_140211_add_payment_intent_to_orders, \
                     2026_11_03_090000_add_refunds"
                ),
                ("composer install", "composer.lock changed"),
            ]
        );
    }

    #[test]
    fn nothing_that_needs_a_command_leaves_only_the_general_line() {
        let changed = [change("app/Cart.php", PathChange::Modified)];

        assert_eq!(
            reminder(&changed, &laravel_install(), laravel_migrations()),
            []
        );
        assert_eq!(reminder(&[], &[], None), []);
        assert!(MAIN_CHECKOUT_REMINDER.starts_with("Your main checkout may need"));
    }
}
