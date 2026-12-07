//! A session's changes (RV-1, RV-2): its uncommitted changes and branch changes, each file's
//! diff, staging, discarding and committing, and the changes-updated events that follow
//! each change to its checkout.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fmt::Write as _;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use StagingView::{Staged, Unstaged};
use dailies_core::api::{
    BeforeDelete, ErrorKind, Events, NewAgent, ProjectChoices, SessionChoices,
};
use dailies_core::view_models::{
    ChangesKindView, ChangesView, DiffLineKind, DiffView, EventView, FileKindView,
    PromptArgumentView, ResumeArgumentView, StagingView,
};
use support::{TestHost, commit_all, git, write};

const UNCOMMITTED: ChangesKindView = ChangesKindView::Uncommitted;
const BRANCH: ChangesKindView = ChangesKindView::Branch;

/// A host with the project `shop`, whose main checkout ignores `vendor/` and has
/// `gone.txt`, `was.txt` and a 30-line `app.txt` committed, and its worktree session
/// `shop/feat-x`. Returns the main checkout and the worktree.
async fn session() -> (TestHost, PathBuf, PathBuf) {
    session_with(&SessionChoices::default()).await
}

async fn session_with(choices: &SessionChoices) -> (TestHost, PathBuf, PathBuf) {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    fs::write(repo.join(".gitignore"), "vendor/\n").unwrap();
    fs::write(repo.join("gone.txt"), "going\ngoing\ngone\n").unwrap();
    fs::write(repo.join("was.txt"), "moving\n").unwrap();
    fs::write(repo.join("app.txt"), numbered(1..=30)).unwrap();
    commit_all(&repo, "the app");
    configure(&repo);
    if let Some(base) = &choices.base_branch {
        git(&repo, &["branch", base]);
    }
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("shop", "feat-x", choices)
        .await
        .unwrap();
    let worktree = session.worktree.unwrap();
    (host, repo, worktree)
}

/// Gives `repo` a git identity and its own hooks folder, so the core's commits don't depend
/// on the developer's git config.
fn configure(repo: &Path) {
    git(repo, &["config", "user.name", "Dailies Tests"]);
    git(repo, &["config", "user.email", "tests@dailies.invalid"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
    let hooks = repo.join(".git/hooks").display().to_string();
    git(repo, &["config", "core.hooksPath", &hooks]);
}

/// `line <n>` for each `n`, one per line.
fn numbered(lines: impl Iterator<Item = u32>) -> String {
    lines.fold(String::new(), |mut text, n| {
        let _ = writeln!(text, "line {n}");
        text
    })
}

async fn changes(host: &TestHost, session: &str, view: ChangesKindView) -> ChangesView {
    host.core().changes(session, view).await.unwrap()
}

/// A file as `(path, letter, added, removed, staging)`.
type Listed<'a> = (
    &'a str,
    &'a str,
    Option<u32>,
    Option<u32>,
    Option<StagingView>,
);

fn listed(view: &ChangesView) -> Vec<Listed<'_>> {
    view.files
        .iter()
        .map(|file| {
            (
                file.path.as_str(),
                file.kind.letter(),
                file.added,
                file.removed,
                file.staging,
            )
        })
        .collect()
}

/// `git status --porcelain` of `checkout`, without its branch.
fn porcelain(checkout: &Path) -> String {
    git(checkout, &["status", "--porcelain"])
}

fn paths(view: &ChangesView) -> Vec<&str> {
    view.files.iter().map(|file| file.path.as_str()).collect()
}

fn owned(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

#[tokio::test]
async fn the_uncommitted_changes_list_each_kind_of_change_and_leave_out_ignored_files() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("README.md"), "# changed\nmore\n").unwrap();
    fs::remove_file(worktree.join("gone.txt")).unwrap();
    fs::write(worktree.join("new.txt"), "a\nb\n").unwrap();
    git(&worktree, &["add", "new.txt"]);
    write(&worktree.join("notes/todo.txt"), "x\n");
    git(&worktree, &["mv", "was.txt", "moved.txt"]);
    write(&worktree.join("vendor/lib.txt"), "ignored\n");

    let view = changes(&host, "shop/feat-x", UNCOMMITTED).await;

    assert_eq!(
        listed(&view),
        [
            ("README.md", "M", Some(2), Some(1), Some(Unstaged)),
            ("gone.txt", "D", Some(0), Some(3), Some(Unstaged)),
            ("moved.txt", "R", Some(0), Some(0), Some(Staged)),
            ("new.txt", "A", Some(2), Some(0), Some(Staged)),
            ("notes/todo.txt", "U", Some(1), Some(0), Some(Unstaged)),
        ]
    );
    assert_eq!(view.files[2].old_path.as_deref(), Some("was.txt"));
    assert_eq!((view.added, view.removed), (5, 4));
    assert_eq!((view.uncommitted_count, view.staged_count), (5, 2));
    assert_eq!(view.problem, None);
    assert!(view.live);
}

#[tokio::test]
async fn a_file_with_changes_staged_and_more_after_is_partly_staged() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("README.md"), "# staged\n").unwrap();
    git(&worktree, &["add", "README.md"]);
    fs::write(worktree.join("README.md"), "# staged\nand more\n").unwrap();

    let view = changes(&host, "shop/feat-x", UNCOMMITTED).await;

    assert_eq!(
        listed(&view),
        [(
            "README.md",
            "M",
            Some(2),
            Some(1),
            Some(StagingView::Partly)
        )]
    );
    assert_eq!(view.staged_count, 1);
}

#[tokio::test]
async fn the_branch_changes_hold_commits_and_uncommitted_work_since_the_branch_split() {
    let (host, repo, worktree) = session().await;
    fs::write(worktree.join("cart.txt"), "1\n2\n").unwrap();
    commit_all(&worktree, "add the cart");
    fs::write(worktree.join("checkout.txt"), "3\n").unwrap();
    commit_all(&worktree, "add the checkout");
    fs::write(repo.join("CHANGELOG.md"), "main moves on\n").unwrap();
    commit_all(&repo, "a commit only main has");
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    fs::write(worktree.join("todo.txt"), "untracked\n").unwrap();

    let view = changes(&host, "shop/feat-x", BRANCH).await;

    assert_eq!(
        listed(&view),
        [
            ("README.md", "M", Some(1), Some(1), None),
            ("cart.txt", "A", Some(2), Some(0), None),
            ("checkout.txt", "A", Some(1), Some(0), None),
            ("todo.txt", "U", Some(1), Some(0), None),
        ]
    );
    let commits: Vec<(&str, &str)> = view
        .commits
        .iter()
        .map(|commit| (commit.subject.as_str(), commit.author.as_str()))
        .collect();
    assert_eq!(
        commits,
        [
            ("add the checkout", "Dailies Tests"),
            ("add the cart", "Dailies Tests")
        ]
    );
    let head = git(&worktree, &["rev-parse", "--short", "HEAD"]);
    assert_eq!(view.commits[0].id, head.trim());
    assert!(view.commits[0].time > 1_700_000_000);
    assert_eq!(view.base_branch.as_deref(), Some("main"));
    assert_eq!((view.uncommitted_count, view.branch_count), (2, Some(4)));
    assert_eq!((view.added, view.removed), (5, 1));
}

#[tokio::test]
async fn a_binary_file_is_flagged_with_no_line_counts() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("logo.png"), [0x89, b'P', 0, 1, 2]).unwrap();
    fs::write(worktree.join("icon.png"), [0x89, 0, 0, 7]).unwrap();
    git(&worktree, &["add", "icon.png"]);

    let view = changes(&host, "shop/feat-x", UNCOMMITTED).await;

    let binaries: Vec<(&str, bool, Option<u32>)> = view
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.binary, file.added))
        .collect();
    assert_eq!(
        binaries,
        [("icon.png", true, None), ("logo.png", true, None)]
    );
    assert_eq!((view.added, view.removed), (0, 0));
    let diff = diff(&host, UNCOMMITTED, "logo.png").await;
    assert!(diff.binary);
    assert_eq!(diff.hunks, []);
}

async fn diff(host: &TestHost, view: ChangesKindView, path: &str) -> DiffView {
    host.core()
        .file_diff("shop/feat-x", view, path)
        .await
        .unwrap()
}

/// Each line of hunk `hunk` of `diff` as `(mark, text, old, new)`.
fn sketched(diff: &DiffView, hunk: usize) -> Vec<(char, &str, Option<u32>, Option<u32>)> {
    diff.hunks[hunk]
        .lines
        .iter()
        .map(|line| {
            let mark = match line.kind {
                DiffLineKind::Context => ' ',
                DiffLineKind::Added => '+',
                DiffLineKind::Removed => '-',
            };
            (mark, line.text.as_str(), line.old, line.new)
        })
        .collect()
}

#[tokio::test]
async fn a_file_diff_has_the_hunks_git_diff_shows() {
    let (host, _repo, worktree) = session().await;
    let text = numbered(1..=30)
        .replace("line 3\n", "LINE 3\n")
        .replace("line 25\n", "line 25\nline 25½\n");
    fs::write(worktree.join("app.txt"), text).unwrap();

    let diff = diff(&host, UNCOMMITTED, "app.txt").await;

    let shown = git(&worktree, &["diff", "app.txt"]);
    let headers: Vec<&str> = shown
        .lines()
        .filter(|line| line.starts_with("@@"))
        .collect();
    let read: Vec<&str> = diff.hunks.iter().map(|hunk| hunk.header.as_str()).collect();
    assert_eq!(read, headers);
    assert_eq!(
        sketched(&diff, 0),
        [
            (' ', "line 1", Some(1), Some(1)),
            (' ', "line 2", Some(2), Some(2)),
            ('-', "line 3", Some(3), None),
            ('+', "LINE 3", None, Some(3)),
            (' ', "line 4", Some(4), Some(4)),
            (' ', "line 5", Some(5), Some(5)),
            (' ', "line 6", Some(6), Some(6)),
        ]
    );
    assert_eq!(
        sketched(&diff, 1)[2..4],
        [
            (' ', "line 25", Some(25), Some(25)),
            ('+', "line 25½", None, Some(26)),
        ]
    );
    let split: Vec<(Option<u32>, Option<u32>)> = diff.hunks[0]
        .split
        .iter()
        .map(|row| (row.left, row.right))
        .collect();
    assert_eq!(split[2], (Some(2), Some(3)));
    assert_eq!(split.len(), 6);
    assert!(!diff.binary && !diff.truncated);
    assert_eq!(diff.file.kind, FileKindView::Modified);
}

#[tokio::test]
async fn an_untracked_file_diffs_as_all_added() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("notes.txt"), "a\nb\n").unwrap();

    let diff = diff(&host, UNCOMMITTED, "notes.txt").await;

    assert_eq!(diff.hunks.len(), 1);
    assert_eq!(
        sketched(&diff, 0),
        [('+', "a", None, Some(1)), ('+', "b", None, Some(2))]
    );
}

#[tokio::test]
async fn a_diff_over_ten_thousand_lines_keeps_the_first_ones_and_says_so() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("big.txt"), numbered(1..=10_050)).unwrap();

    let diff = diff(&host, UNCOMMITTED, "big.txt").await;

    assert!(diff.truncated);
    let kept: usize = diff.hunks.iter().map(|hunk| hunk.lines.len()).sum();
    assert_eq!(kept, 10_000);
}

#[tokio::test]
async fn a_file_in_the_branch_changes_diffs_from_where_the_branch_split() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("cart.txt"), "1\n").unwrap();
    commit_all(&worktree, "add the cart");
    fs::write(worktree.join("cart.txt"), "1\n2\n").unwrap();

    let diff = diff(&host, BRANCH, "cart.txt").await;

    assert_eq!(
        sketched(&diff, 0),
        [('+', "1", None, Some(1)), ('+', "2", None, Some(2))]
    );
    assert_eq!(diff.view, BRANCH);
}

#[tokio::test]
async fn with_its_base_branch_gone_the_branch_view_has_a_problem_and_the_uncommitted_view_works() {
    let choices = SessionChoices {
        base_branch: Some("develop".to_owned()),
        ..SessionChoices::default()
    };
    let (host, repo, worktree) = session_with(&choices).await;
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    git(&repo, &["branch", "-D", "develop"]);

    let branch = changes(&host, "shop/feat-x", BRANCH).await;
    let uncommitted = changes(&host, "shop/feat-x", UNCOMMITTED).await;

    let problem = branch.problem.unwrap();
    assert!(problem.contains("develop"), "{problem}");
    assert_eq!(branch.files, []);
    assert_eq!(uncommitted.problem, None);
    assert_eq!(paths(&uncommitted), ["README.md"]);
    assert_eq!(uncommitted.branch_count, None);
}

#[tokio::test]
async fn the_changes_of_a_session_whose_worktree_is_gone_are_a_problem_not_an_error() {
    let (host, _repo, worktree) = session().await;
    fs::remove_dir_all(&worktree).unwrap();

    let view = changes(&host, "shop/feat-x", UNCOMMITTED).await;

    let problem = view.problem.unwrap();
    assert!(problem.contains("missing"), "{problem}");
    assert!(!view.live);
}

/// The staging state of each listed file.
async fn staging(host: &TestHost) -> Vec<(String, Option<StagingView>)> {
    changes(host, "shop/feat-x", UNCOMMITTED)
        .await
        .files
        .into_iter()
        .map(|file| (file.path, file.staging))
        .collect()
}

#[tokio::test]
async fn files_stage_and_unstage_one_at_a_time_or_all_at_once() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    fs::write(worktree.join("todo.txt"), "untracked\n").unwrap();
    let core = host.core();
    let state = |readme, todo| {
        vec![
            ("README.md".to_owned(), Some(readme)),
            ("todo.txt".to_owned(), Some(todo)),
        ]
    };

    core.stage("shop/feat-x", Some(&owned(&["README.md"])))
        .await
        .unwrap();
    assert_eq!(staging(&host).await, state(Staged, Unstaged));
    assert_eq!(
        git(&worktree, &["diff", "--cached", "--name-only"]),
        "README.md\n"
    );

    core.unstage("shop/feat-x", Some(&owned(&["README.md"])))
        .await
        .unwrap();
    assert_eq!(staging(&host).await, state(Unstaged, Unstaged));

    core.stage("shop/feat-x", None).await.unwrap();
    assert_eq!(staging(&host).await, state(Staged, Staged));

    core.unstage("shop/feat-x", None).await.unwrap();
    assert_eq!(staging(&host).await, state(Unstaged, Unstaged));
}

#[tokio::test]
async fn discarding_returns_each_kind_of_change_to_head() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    fs::remove_file(worktree.join("gone.txt")).unwrap();
    fs::write(worktree.join("new.txt"), "new\n").unwrap();
    git(&worktree, &["add", "new.txt"]);
    write(&worktree.join("notes/todo.txt"), "untracked\n");
    git(&worktree, &["mv", "was.txt", "moved.txt"]);
    let all = [
        "README.md",
        "gone.txt",
        "new.txt",
        "notes/todo.txt",
        "moved.txt",
    ];

    host.core()
        .discard("shop/feat-x", &owned(&all))
        .await
        .unwrap();

    assert_eq!(
        paths(&changes(&host, "shop/feat-x", UNCOMMITTED).await),
        [""; 0]
    );
    assert_eq!(porcelain(&worktree), "");
    assert_eq!(
        fs::read_to_string(worktree.join("README.md")).unwrap(),
        "# fixture\n"
    );
    assert!(worktree.join("gone.txt").exists() && worktree.join("was.txt").exists());
    for gone in ["new.txt", "notes/todo.txt", "moved.txt"] {
        assert!(!worktree.join(gone).exists(), "{gone} is still there");
    }
}

#[tokio::test]
async fn a_path_is_taken_as_written_never_as_a_pattern_matching_other_files() {
    let (host, _repo, worktree) = session().await;
    write(&worktree.join("pages/[id].vue"), "new page\n");
    write(&worktree.join("pages/i.vue"), "another\n");
    write(&worktree.join("pages/d.vue"), "and another\n");

    host.core()
        .stage("shop/feat-x", Some(&owned(&["pages/[id].vue"])))
        .await
        .unwrap();
    assert_eq!(
        git(&worktree, &["diff", "--cached", "--name-only"]),
        "pages/[id].vue\n"
    );
    host.core()
        .discard("shop/feat-x", &owned(&["pages/[id].vue"]))
        .await
        .unwrap();

    assert!(!worktree.join("pages/[id].vue").exists());
    assert!(worktree.join("pages/i.vue").exists() && worktree.join("pages/d.vue").exists());
}

#[tokio::test]
async fn each_uncommitted_file_says_what_discarding_it_does() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    fs::remove_file(worktree.join("gone.txt")).unwrap();
    fs::write(worktree.join("todo.txt"), "untracked\n").unwrap();
    git(&worktree, &["mv", "was.txt", "moved.txt"]);

    let uncommitted = changes(&host, "shop/feat-x", UNCOMMITTED).await;
    let branch = changes(&host, "shop/feat-x", BRANCH).await;

    let said: Vec<&str> = uncommitted
        .files
        .iter()
        .filter_map(|file| file.discard.as_deref())
        .collect();
    assert_eq!(
        said,
        [
            "README.md goes back to how it was last committed",
            "gone.txt comes back as it was last committed",
            "moved.txt is removed and was.txt comes back as it was last committed",
            "todo.txt is deleted",
        ]
    );
    assert!(branch.files.iter().all(|file| file.discard.is_none()));
}

#[tokio::test]
async fn an_action_on_a_path_the_view_does_not_list_is_refused_and_changes_nothing() {
    let (host, repo, worktree) = session().await;
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    write(&worktree.join("vendor/lib.txt"), "ignored\n");
    let outside = repo.parent().unwrap().join("outside.txt");
    fs::write(&outside, "keep me\n").unwrap();
    let absolute = worktree.join("README.md").display().to_string();

    for refused in [
        vec!["../outside.txt"],
        vec!["README.md", "../../outside.txt"],
        vec!["vendor/lib.txt"],
        vec!["README.md", "app.txt"],
        vec![absolute.as_str()],
    ] {
        let error = host
            .core()
            .discard("shop/feat-x", &owned(&refused))
            .await
            .unwrap_err();

        assert_eq!(error.kind, ErrorKind::Invalid, "{refused:?}: {error}");
    }
    let error = host
        .core()
        .stage("shop/feat-x", Some(&owned(&["../outside.txt"])))
        .await
        .unwrap_err();
    assert!(error.message.contains(".."), "{error}");
    assert_eq!(
        fs::read_to_string(worktree.join("README.md")).unwrap(),
        "# changed\n"
    );
    assert!(outside.exists() && worktree.join("vendor/lib.txt").exists());
    assert_eq!(porcelain(&worktree), " M README.md\n");
}

#[tokio::test]
async fn committing_the_staged_changes_makes_a_commit_on_the_branch() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    host.core().stage("shop/feat-x", None).await.unwrap();

    let committed = host
        .core()
        .commit("shop/feat-x", "  Update the readme\n")
        .await
        .unwrap();

    assert_eq!(
        committed.commit,
        git(&worktree, &["rev-parse", "--short", "HEAD"]).trim()
    );
    assert_eq!(
        git(&worktree, &["log", "-1", "--format=%s %an %D"]).trim(),
        "Update the readme Dailies Tests HEAD -> feat-x"
    );
    assert_eq!(
        paths(&changes(&host, "shop/feat-x", UNCOMMITTED).await),
        [""; 0]
    );
}

#[tokio::test]
async fn a_commit_with_nothing_staged_or_no_message_is_refused() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    let head = git(&worktree, &["rev-parse", "HEAD"]);

    let nothing = host
        .core()
        .commit("shop/feat-x", "A commit")
        .await
        .unwrap_err();
    host.core().stage("shop/feat-x", None).await.unwrap();
    let no_message = host.core().commit("shop/feat-x", " \n").await.unwrap_err();

    assert_eq!(nothing.kind, ErrorKind::Invalid);
    assert!(nothing.message.contains("nothing is staged"), "{nothing}");
    assert_eq!(no_message.kind, ErrorKind::Invalid);
    assert_eq!(git(&worktree, &["rev-parse", "HEAD"]), head);
}

#[tokio::test]
async fn a_failing_pre_commit_hook_stops_the_commit_with_its_output() {
    let (host, repo, worktree) = session().await;
    let hook = repo.join(".git/hooks/pre-commit");
    write(
        &hook,
        "#!/bin/sh\necho 'lint failed: README.md has a typo' >&2\nexit 1\n",
    );
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    host.core().stage("shop/feat-x", None).await.unwrap();
    let head = git(&worktree, &["rev-parse", "HEAD"]);

    let error = host
        .core()
        .commit("shop/feat-x", "Update the readme")
        .await
        .unwrap_err();

    assert!(
        error.message.contains("lint failed: README.md has a typo"),
        "{error}"
    );
    assert_eq!(git(&worktree, &["rev-parse", "HEAD"]), head);
}

#[tokio::test]
async fn an_action_while_git_holds_the_index_says_git_is_busy_and_changes_nothing() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    let git_dir = git(&worktree, &["rev-parse", "--absolute-git-dir"]);
    let lock = Path::new(git_dir.trim()).join("index.lock");
    fs::write(&lock, "").unwrap();

    let error = host
        .core()
        .stage("shop/feat-x", Some(&owned(&["README.md"])))
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Conflict);
    assert!(error.message.contains("git is busy"), "{error}");
    fs::remove_file(&lock).unwrap();
    assert_eq!(porcelain(&worktree), " M README.md\n");
}

/// The changes-updated events about `session` that come within `within`, as
/// `(uncommitted, branch)`.
async fn updates(events: &mut Events, session: &str, within: Duration) -> Vec<(u32, Option<u32>)> {
    let mut seen = Vec::new();
    let _ = tokio::time::timeout(within, async {
        while let Some(event) = events.next().await {
            if let EventView::ChangesUpdated {
                session: about,
                uncommitted,
                branch,
            } = event
                && about == session
            {
                seen.push((uncommitted, branch));
            }
        }
    })
    .await;
    seen
}

/// The next changes-updated event about `session`, within ten seconds.
async fn next_update(events: &mut Events, session: &str) -> (u32, Option<u32>) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(EventView::ChangesUpdated {
                session: about,
                uncommitted,
                branch,
            }) = events.next().await
                && about == session
            {
                return (uncommitted, branch);
            }
        }
    })
    .await
    .expect("no changes-updated event came")
}

/// Events about `session` from now on, once the changes its creation made have settled.
async fn settled(host: &TestHost, session: &str) -> Events {
    let mut events = host.core().subscribe();
    updates(&mut events, session, Duration::from_millis(800)).await;
    events
}

#[tokio::test]
async fn writing_a_file_publishes_one_update_with_the_new_counts() {
    let (host, _repo, worktree) = session().await;
    let mut events = settled(&host, "shop/feat-x").await;

    let wrote = Instant::now();
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    let update = next_update(&mut events, "shop/feat-x").await;
    let took = wrote.elapsed();

    assert_eq!(update, (1, Some(1)));
    assert!(took < Duration::from_secs(2), "the update took {took:?}");
    assert_eq!(
        updates(&mut events, "shop/feat-x", Duration::from_secs(1)).await,
        []
    );
}

#[tokio::test]
async fn a_hundred_quick_writes_publish_only_a_few_updates() {
    let (host, _repo, worktree) = session().await;
    let mut events = settled(&host, "shop/feat-x").await;

    for n in 0..100 {
        fs::write(worktree.join("README.md"), format!("# write {n}\n")).unwrap();
    }

    let seen = updates(&mut events, "shop/feat-x", Duration::from_secs(2)).await;
    assert!((1..=3).contains(&seen.len()), "{seen:?}");
    assert_eq!(seen.last(), Some(&(1, Some(1))));
}

#[tokio::test]
async fn writing_under_an_ignored_folder_publishes_nothing() {
    let (host, _repo, worktree) = session().await;
    let mut events = settled(&host, "shop/feat-x").await;

    write(&worktree.join("vendor/package/lib.txt"), "ignored\n");
    write(&worktree.join("vendor/package/more.txt"), "ignored\n");

    assert_eq!(
        updates(&mut events, "shop/feat-x", Duration::from_millis(1500)).await,
        []
    );
}

#[tokio::test]
async fn staging_with_git_outside_dailies_publishes_an_update() {
    let (host, _repo, worktree) = session().await;
    fs::write(worktree.join("README.md"), "# changed\n").unwrap();
    let mut events = settled(&host, "shop/feat-x").await;

    git(&worktree, &["add", "README.md"]);

    assert_eq!(next_update(&mut events, "shop/feat-x").await, (1, Some(1)));
    let view = changes(&host, "shop/feat-x", UNCOMMITTED).await;
    assert_eq!(view.files[0].staging, Some(Staged));
}

#[tokio::test]
async fn cutting_a_session_stops_watching_its_worktree() {
    let (host, _repo, worktree) = session().await;
    let mut events = settled(&host, "shop/feat-x").await;

    host.core()
        .cut_session("shop/feat-x", BeforeDelete::Run)
        .await
        .unwrap();
    write(&worktree.join("README.md"), "# after the cut\n");

    assert_eq!(
        updates(&mut events, "shop/feat-x", Duration::from_millis(1500)).await,
        []
    );
}

#[tokio::test]
async fn the_changes_of_a_session_that_does_not_exist_are_refused() {
    let host = TestHost::start().await;

    let error = host
        .core()
        .changes("shop/nothing", UNCOMMITTED)
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::NotFound);
}

/// A host with `shop`, a fake agent that does nothing, and a single session of it in the
/// main checkout. Returns the main checkout and the session.
async fn single_session() -> (TestHost, PathBuf, String) {
    let host = TestHost::start().await;
    let agent = host.dir.path().join("bin/fake-agent");
    write(&agent, "#!/bin/sh\nwhile IFS= read -r line; do :; done\n");
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
    host.core()
        .add_agent(NewAgent {
            name: "Fake".to_owned(),
            command: agent.display().to_string(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::Flag {
                flag: "--prompt".to_owned(),
            },
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();
    let repo = host.repo("shop");
    configure(&repo);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_single_session("shop", "fake", None, false)
        .await
        .unwrap();
    let reference = format!("{}/{}", session.project, session.slug);
    (host, repo, reference)
}

#[tokio::test]
async fn a_single_session_has_the_main_checkout_uncommitted_changes_and_no_branch_changes() {
    let (host, repo, session) = single_session().await;
    fs::write(repo.join("README.md"), "# changed in main\n").unwrap();

    let view = changes(&host, &session, UNCOMMITTED).await;
    let branch = host.core().changes(&session, BRANCH).await.unwrap_err();

    assert_eq!(paths(&view), ["README.md"]);
    assert_eq!((view.branch_count, view.base_branch), (None, None));
    assert_eq!(branch.kind, ErrorKind::Invalid);
    assert!(branch.message.contains("single session"), "{branch}");
}

#[tokio::test]
async fn a_single_session_commits_on_the_main_checkout_current_branch() {
    let (host, repo, session) = single_session().await;
    fs::write(repo.join("README.md"), "# changed in main\n").unwrap();

    host.core()
        .stage(&session, Some(&owned(&["README.md"])))
        .await
        .unwrap();
    host.core()
        .commit(&session, "Fix the readme")
        .await
        .unwrap();

    assert_eq!(
        git(&repo, &["log", "-1", "--format=%s %D"]).trim(),
        "Fix the readme HEAD -> main"
    );
    assert_eq!(porcelain(&repo), "");
}

#[tokio::test]
async fn ending_a_single_session_stops_watching_the_main_checkout() {
    let (host, repo, session) = single_session().await;
    let mut events = settled(&host, &session).await;
    fs::write(repo.join("README.md"), "# watched\n").unwrap();
    assert_eq!(next_update(&mut events, &session).await, (1, None));

    host.core().end_session(&session).await.unwrap();
    fs::write(repo.join("README.md"), "# no longer watched\n").unwrap();

    assert_eq!(
        updates(&mut events, &session, Duration::from_millis(1500)).await,
        []
    );
}
