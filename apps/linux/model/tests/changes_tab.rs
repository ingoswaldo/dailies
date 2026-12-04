//! The selected session's Changes tab against a fake core, with changes and diffs built by
//! hand: the files each view lists, the selected file's diff and its split rows, the diff
//! layout and how it is remembered, how the selection follows the changes as events report
//! them, and opening a file in the editor.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use dailies_core::view_models::{
    BranchCommitView, ChangedFileView, ChangesKindView, DiffLineKind as CoreLineKind, DiffLineView,
    DiffView, EventView, FileKindView, HunkView, SessionStatus, SplitRowView,
};
use dailies_linux_model::{
    BranchCommit, ChangedFile, ChangesKind, ChangesTab, DiffLayout, DiffLine, DiffLineKind,
    DiffPane, FileKind, HostModel, LineCount, Selection, Totals,
};

use crate::fake::{FakeCore, invalid, project, single_session, worktree_session};

/// Long enough for an event to reach the model and its read of the changes to finish.
const SETTLE: Duration = Duration::from_millis(400);

const SESSION: &str = "shop/feat-cart";

/// A text file of `kind` at `path`, with `added` and `removed` lines, without the staging
/// the tests here don't look at.
fn file(path: &str, kind: FileKindView, added: u32, removed: u32) -> ChangedFileView {
    ChangedFileView {
        path: path.to_owned(),
        old_path: None,
        kind,
        added: Some(added),
        removed: Some(removed),
        binary: false,
        staging: None,
        discard: None,
    }
}

/// A binary file of `kind` at `path`.
fn binary(path: &str, kind: FileKindView) -> ChangedFileView {
    ChangedFileView {
        added: None,
        removed: None,
        binary: true,
        ..file(path, kind, 0, 0)
    }
}

fn line(kind: CoreLineKind, old: Option<u32>, new: Option<u32>, text: &str) -> DiffLineView {
    DiffLineView {
        kind,
        text: text.to_owned(),
        old,
        new,
        no_newline: false,
    }
}

/// The diff of `file` in the `view` of the session's changes: one hunk with `lines`.
fn diff(view: ChangesKindView, file: ChangedFileView, lines: Vec<DiffLineView>) -> DiffView {
    DiffView {
        session: SESSION.to_owned(),
        view,
        file,
        hunks: vec![HunkView {
            header: "@@ -10,3 +10,4 @@ class Cart".to_owned(),
            lines,
            split: Vec::new(),
        }],
        binary: false,
        truncated: false,
    }
}

/// A model running on a core with the project `shop` and its running worktree session
/// `feat-cart`, whose uncommitted and branch changes are `uncommitted` and `branch`, and the
/// session selected.
async fn selected(
    uncommitted: Vec<ChangedFileView>,
    branch: Vec<ChangedFileView>,
) -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    core.add_session(worktree_session(
        "shop",
        "feat-cart",
        SessionStatus::Running,
    ));
    core.set_changes(SESSION, ChangesKindView::Uncommitted, uncommitted);
    core.set_changes(SESSION, ChangesKindView::Branch, branch);
    core.set_commits(
        SESSION,
        vec![BranchCommitView {
            id: "a1b2c3d".to_owned(),
            subject: "Sum the cart from its items".to_owned(),
            author: "Dev".to_owned(),
            time: 1_764_500_000,
        }],
    );
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session(SESSION.to_owned()));
    glib::timeout_future(SETTLE).await;
    (core, model)
}

fn tab(model: &HostModel) -> ChangesTab {
    model
        .changes_tab()
        .expect("the session's changes were read")
}

fn paths(tab: &ChangesTab) -> Vec<&str> {
    tab.files.iter().map(|file| file.path.as_str()).collect()
}

#[glib::async_test]
async fn a_worktree_session_shows_its_branch_changes_and_can_show_its_uncommitted_ones() {
    let (_core, model) = selected(
        vec![file("app/Cart.php", FileKindView::Modified, 4, 1)],
        vec![
            file("app/Cart.php", FileKindView::Modified, 12, 3),
            file("routes/web.php", FileKindView::Added, 8, 0),
            binary("public/logo.png", FileKindView::Deleted),
        ],
    )
    .await;

    let branch = tab(&model);
    assert_eq!(branch.session, SESSION);
    assert_eq!(branch.view, ChangesKind::Branch);
    let titles: Vec<&str> = branch
        .views
        .iter()
        .map(|view| view.title.as_str())
        .collect();
    assert_eq!(titles, ["Uncommitted \u{b7} 1", "Branch vs main \u{b7} 3"]);
    assert_eq!(
        paths(&branch),
        ["app/Cart.php", "routes/web.php", "public/logo.png"]
    );
    assert_eq!(
        branch.files[2],
        ChangedFile {
            path: "public/logo.png".to_owned(),
            old_path: None,
            kind: FileKind::Deleted,
            lines: None,
            staging: None,
            discard: None,
        }
    );
    assert_eq!(
        branch.totals,
        Some(Totals {
            lines: LineCount {
                added: 20,
                removed: 3,
            },
            view: ChangesKind::Branch,
        })
    );
    assert!(branch.is_live);
    assert_eq!(branch.title(), "Changes \u{b7} 3");
    assert_eq!(branch.file_count(), "3 files");
    assert_eq!(
        branch.commits,
        Some(vec![BranchCommit {
            id: "a1b2c3d".to_owned(),
            subject: "Sum the cart from its items".to_owned(),
            author: "Dev".to_owned(),
            time: 1_764_500_000,
        }])
    );
    assert_eq!(branch.empty_notice, None);
    assert_eq!(branch.problem, None);

    model.show_changes(ChangesKind::Uncommitted).await;

    let uncommitted = tab(&model);
    assert_eq!(uncommitted.view, ChangesKind::Uncommitted);
    assert_eq!(
        uncommitted.commits, None,
        "only the branch view lists commits"
    );
    assert_eq!(uncommitted.file_count(), "1 file");
    assert_eq!(paths(&uncommitted), ["app/Cart.php"]);
    assert_eq!(
        uncommitted.files[0].lines,
        Some(LineCount {
            added: 4,
            removed: 1,
        })
    );
    assert_eq!(
        uncommitted.totals,
        Some(Totals {
            lines: LineCount {
                added: 4,
                removed: 1,
            },
            view: ChangesKind::Uncommitted,
        })
    );
}

#[glib::async_test]
async fn the_first_file_is_selected_and_choosing_another_shows_its_diff() {
    let cart = file("app/Cart.php", FileKindView::Modified, 1, 1);
    let routes = file("routes/web.php", FileKindView::Added, 1, 0);
    let logo = binary("public/logo.png", FileKindView::Added);
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    core.add_session(worktree_session(
        "shop",
        "feat-cart",
        SessionStatus::Running,
    ));
    core.set_changes(
        SESSION,
        ChangesKindView::Branch,
        vec![
            cart.clone(),
            routes.clone(),
            logo.clone(),
            file("README.md", FileKindView::Modified, 1, 0),
        ],
    );
    core.set_diff(diff(
        ChangesKindView::Branch,
        cart,
        vec![
            line(CoreLineKind::Context, Some(10), Some(10), "class Cart"),
            line(CoreLineKind::Removed, Some(11), None, "    $total = 0;"),
            line(
                CoreLineKind::Added,
                None,
                Some(11),
                "    $total = $this->sum();",
            ),
        ],
    ));
    core.set_diff(diff(
        ChangesKindView::Branch,
        routes,
        vec![line(
            CoreLineKind::Added,
            None,
            Some(1),
            "Route::get('/cart');",
        )],
    ));
    core.set_diff(DiffView {
        hunks: Vec::new(),
        binary: true,
        ..diff(ChangesKindView::Branch, logo, Vec::new())
    });
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session(SESSION.to_owned()));
    glib::timeout_future(SETTLE).await;

    let shown = tab(&model);
    assert_eq!(shown.selected.as_deref(), Some("app/Cart.php"));
    let DiffPane::Lines(diff) = shown.diff else {
        panic!("the diff of app/Cart.php shows, not {:?}", shown.diff);
    };
    assert_eq!(diff.path, "app/Cart.php");
    assert_eq!(diff.hunks.len(), 1);
    assert_eq!(diff.hunks[0].header, "@@ -10,3 +10,4 @@ class Cart");
    assert_eq!(
        diff.hunks[0].lines[1..],
        [
            DiffLine {
                kind: DiffLineKind::Removed,
                old: Some(11),
                new: None,
                text: "    $total = 0;".to_owned(),
                no_newline: false,
            },
            DiffLine {
                kind: DiffLineKind::Added,
                old: None,
                new: Some(11),
                text: "    $total = $this->sum();".to_owned(),
                no_newline: false,
            },
        ]
    );

    model.select_changed_file("routes/web.php").await;
    let shown = tab(&model);
    assert_eq!(shown.selected.as_deref(), Some("routes/web.php"));
    let DiffPane::Lines(diff) = shown.diff else {
        panic!("the diff of routes/web.php shows, not {:?}", shown.diff);
    };
    assert_eq!(diff.path, "routes/web.php");
    assert_eq!(diff.hunks[0].lines[0].text, "Route::get('/cart');");

    model.select_changed_file("public/logo.png").await;
    assert_eq!(tab(&model).diff, DiffPane::Binary);

    // The fake has no diff of it: the core refuses it.
    model.select_changed_file("README.md").await;
    assert_eq!(
        tab(&model).diff,
        DiffPane::Problem("README.md isn't in these changes".to_owned())
    );

    // A file the tab doesn't list can't be chosen.
    model.select_changed_file("composer.json").await;
    assert_eq!(tab(&model).selected.as_deref(), Some("README.md"));
}

#[glib::async_test]
async fn the_split_view_pairs_lines_as_the_core_does() {
    let cart = file("app/Cart.php", FileKindView::Modified, 2, 1);
    let lines = vec![
        line(CoreLineKind::Context, Some(10), Some(10), "class Cart"),
        line(CoreLineKind::Removed, Some(11), None, "    $total = 0;"),
        line(
            CoreLineKind::Added,
            None,
            Some(11),
            "    $total = $this->sum();",
        ),
        line(CoreLineKind::Added, None, Some(12), "    return $total;"),
    ];
    let mut split_diff = diff(ChangesKindView::Branch, cart.clone(), lines);
    split_diff.hunks[0].split = vec![
        SplitRowView {
            left: Some(0),
            right: Some(0),
        },
        SplitRowView {
            left: Some(1),
            right: Some(2),
        },
        SplitRowView {
            left: None,
            right: Some(3),
        },
    ];
    // README.md is selected first, so choosing app/Cart.php reads its diff.
    let readme = file("README.md", FileKindView::Modified, 1, 0);
    let (core, model) = selected(Vec::new(), vec![readme, cart]).await;
    core.set_diff(split_diff);
    model.select_changed_file("app/Cart.php").await;

    let shown = tab(&model);
    let DiffPane::Lines(diff) = shown.diff else {
        panic!("the diff of app/Cart.php shows, not {:?}", shown.diff);
    };
    let hunk = &diff.hunks[0];
    let rows: Vec<_> = hunk
        .split
        .iter()
        .map(|row| (text(row.left.as_ref()), text(row.right.as_ref())))
        .collect();
    assert_eq!(
        rows,
        [
            (Some("class Cart"), Some("class Cart")),
            (Some("    $total = 0;"), Some("    $total = $this->sum();")),
            (None, Some("    return $total;")),
        ]
    );
    assert_eq!(
        hunk.split[1].left.as_ref().and_then(|line| line.old),
        Some(11)
    );
    assert_eq!(
        hunk.split[1].right.as_ref().and_then(|line| line.new),
        Some(11)
    );
}

/// The text of a split row's side, if it has a line.
fn text(side: Option<&DiffLine>) -> Option<&str> {
    side.map(|line| line.text.as_str())
}

/// A preferences file of its own for the test `name`, which doesn't exist yet.
fn preferences_file(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("dailies-linux-model-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder.join("app.ini")
}

#[glib::async_test]
async fn the_diff_layout_is_unified_until_split_is_chosen() {
    let (_core, model) = selected(Vec::new(), Vec::new()).await;

    assert_eq!(model.diff_layout(), DiffLayout::Unified);

    model.set_diff_layout(DiffLayout::Split).await;

    assert_eq!(model.diff_layout(), DiffLayout::Split);
}

#[glib::async_test]
async fn the_diff_layout_stays_across_sessions() {
    let (core, model) = selected(Vec::new(), Vec::new()).await;
    core.add_session(worktree_session("shop", "fix-tax", SessionStatus::Running));
    model.refresh().await;
    model.set_diff_layout(DiffLayout::Split).await;

    model.select(&Selection::Session("shop/fix-tax".to_owned()));

    assert_eq!(model.diff_layout(), DiffLayout::Split);
}

#[glib::async_test]
async fn the_diff_layout_is_remembered_across_launches() {
    let file = preferences_file("diff-layout");
    let model = HostModel::new();
    model.remember_preferences_in(&file).await;
    assert_eq!(model.diff_layout(), DiffLayout::Unified);

    model.set_diff_layout(DiffLayout::Split).await;

    let relaunched = HostModel::new();
    relaunched.remember_preferences_in(&file).await;
    assert_eq!(relaunched.diff_layout(), DiffLayout::Split);

    relaunched.set_diff_layout(DiffLayout::Unified).await;
    let again = HostModel::new();
    again.remember_preferences_in(&file).await;
    assert_eq!(again.diff_layout(), DiffLayout::Unified);
}

#[glib::async_test]
async fn the_last_of_two_quick_diff_layout_changes_is_the_one_remembered() {
    let file = preferences_file("quick-changes");
    let model = HostModel::new();
    model.remember_preferences_in(&file).await;

    let changes = [DiffLayout::Split, DiffLayout::Unified].map(|layout| {
        let model = model.clone();
        glib::spawn_future_local(async move { model.set_diff_layout(layout).await })
    });
    for change in changes {
        change.await.expect("the change finishes");
    }

    let relaunched = HostModel::new();
    relaunched.remember_preferences_in(&file).await;
    assert_eq!(relaunched.diff_layout(), DiffLayout::Unified);
}

#[glib::async_test]
async fn an_unreadable_preferences_file_lays_diffs_out_unified() {
    let file = preferences_file("unreadable");
    std::fs::create_dir_all(file.parent().expect("the file is in a folder"))
        .expect("the folder can be made");
    std::fs::write(&file, "not a key file [").expect("the file can be written");

    let model = HostModel::new();
    model.remember_preferences_in(&file).await;

    assert_eq!(model.diff_layout(), DiffLayout::Unified);
}

fn changes_updated(uncommitted: u32, branch: u32) -> EventView {
    EventView::ChangesUpdated {
        session: SESSION.to_owned(),
        uncommitted,
        branch: Some(branch),
    }
}

#[glib::async_test]
async fn a_change_event_that_removes_the_selected_file_selects_the_first_one_left() {
    let cart = file("app/Cart.php", FileKindView::Modified, 1, 1);
    let routes = file("routes/web.php", FileKindView::Added, 1, 0);
    let views = file("resources/cart.blade.php", FileKindView::Added, 3, 0);
    let (core, model) = selected(
        Vec::new(),
        vec![cart.clone(), routes.clone(), views.clone()],
    )
    .await;
    core.set_diff(diff(
        ChangesKindView::Branch,
        cart.clone(),
        vec![line(CoreLineKind::Added, None, Some(1), "cart")],
    ));
    model.select_changed_file("routes/web.php").await;
    assert_eq!(tab(&model).selected.as_deref(), Some("routes/web.php"));

    // The agent deletes the file it had added: the branch no longer has it.
    core.set_changes(SESSION, ChangesKindView::Branch, vec![cart, views]);
    core.send(changes_updated(0, 2));
    glib::timeout_future(SETTLE).await;

    let shown = tab(&model);
    assert_eq!(paths(&shown), ["app/Cart.php", "resources/cart.blade.php"]);
    assert_eq!(shown.selected.as_deref(), Some("app/Cart.php"));
    let DiffPane::Lines(diff) = shown.diff else {
        panic!("the diff of app/Cart.php shows, not {:?}", shown.diff);
    };
    assert_eq!(diff.path, "app/Cart.php");
    assert_eq!(shown.views[1].title, "Branch vs main \u{b7} 2");

    // Every file goes: none is selected.
    core.set_changes(SESSION, ChangesKindView::Branch, Vec::new());
    core.send(changes_updated(0, 0));
    glib::timeout_future(SETTLE).await;

    let shown = tab(&model);
    assert_eq!(shown.selected, None);
    assert_eq!(shown.diff, DiffPane::NoFile);
    assert_eq!(
        shown.empty_notice.as_deref(),
        Some("No changes on this branch yet")
    );
}

#[glib::async_test]
async fn a_burst_of_change_events_reads_the_changes_once_and_the_selected_diff_again() {
    let cart = file("app/Cart.php", FileKindView::Modified, 1, 0);
    let (core, model) = selected(vec![cart.clone()], vec![cart.clone()]).await;
    core.set_diff(diff(
        ChangesKindView::Branch,
        cart.clone(),
        vec![line(CoreLineKind::Added, None, Some(1), "first")],
    ));
    model.read_changes().await;
    let (reads, diff_reads) = (core.changes_reads(), core.diff_reads());

    // The agent edits the same file again and again.
    core.set_diff(diff(
        ChangesKindView::Branch,
        file("app/Cart.php", FileKindView::Modified, 2, 0),
        vec![
            line(CoreLineKind::Added, None, Some(1), "first"),
            line(CoreLineKind::Added, None, Some(2), "second"),
        ],
    ));
    for _ in 0..5 {
        core.send(changes_updated(1, 1));
    }
    glib::timeout_future(SETTLE).await;

    assert_eq!(core.changes_reads(), reads + 1);
    assert_eq!(core.diff_reads(), diff_reads + 1);
    let DiffPane::Lines(diff) = tab(&model).diff else {
        panic!("the diff of app/Cart.php shows");
    };
    assert_eq!(diff.hunks[0].lines.len(), 2);
}

#[glib::async_test]
async fn another_sessions_change_event_reads_nothing() {
    let (core, model) = selected(Vec::new(), Vec::new()).await;
    let reads = core.changes_reads();

    core.send(EventView::ChangesUpdated {
        session: "shop/other".to_owned(),
        uncommitted: 3,
        branch: Some(3),
    });
    glib::timeout_future(SETTLE).await;

    assert_eq!(core.changes_reads(), reads);
    assert_eq!(tab(&model).views[0].title, "Uncommitted \u{b7} 0");
}

#[glib::async_test]
async fn a_single_session_shows_only_its_uncommitted_changes() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let session = single_session("shop", "claude");
    let reference = session.reference();
    core.add_session(session);
    core.set_changes(
        &reference,
        ChangesKindView::Uncommitted,
        vec![file("app/Cart.php", FileKindView::Modified, 2, 2)],
    );
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session(reference));
    glib::timeout_future(SETTLE).await;

    let shown = tab(&model);
    assert_eq!(shown.view, ChangesKind::Uncommitted);
    assert!(
        shown.views.is_empty(),
        "a single session has no branch changes"
    );
    assert_eq!(paths(&shown), ["app/Cart.php"]);

    model.show_changes(ChangesKind::Branch).await;
    assert_eq!(tab(&model).view, ChangesKind::Uncommitted);
}

#[glib::async_test]
async fn a_view_that_cant_be_read_says_why_instead_of_listing_files() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    core.add_session(worktree_session(
        "shop",
        "feat-cart",
        SessionStatus::Running,
    ));
    core.set_changes_problem(SESSION, "The session's worktree is missing.");
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session(SESSION.to_owned()));
    glib::timeout_future(SETTLE).await;

    let shown = tab(&model);
    assert_eq!(
        shown.problem.as_deref(),
        Some("The session's worktree is missing.")
    );
    assert_eq!(shown.files, []);
    assert_eq!(shown.empty_notice, None);
    assert_eq!(shown.totals, None);
}

#[glib::async_test]
async fn a_changed_file_opens_in_the_editor_unless_it_was_deleted() {
    let (core, model) = selected(
        Vec::new(),
        vec![
            file("app/Cart.php", FileKindView::Modified, 1, 0),
            file("app/Old.php", FileKindView::Deleted, 0, 9),
        ],
    )
    .await;

    model.open_in_editor("app/Cart.php").await;
    model.open_in_editor("app/Old.php").await;
    assert_eq!(
        *core.calls.borrow(),
        ["open-in-editor shop/feat-cart app/Cart.php"]
    );
    assert_eq!(tab(&model).open_problem, None);

    core.editor_refusal
        .replace(Some(invalid("no editor is set; choose one in Settings")));
    model.open_in_editor("app/Cart.php").await;
    assert_eq!(
        tab(&model).open_problem.as_deref(),
        Some("no editor is set; choose one in Settings")
    );

    core.editor_refusal.replace(None);
    model.open_in_editor("app/Cart.php").await;
    assert_eq!(tab(&model).open_problem, None);
}

#[test]
fn a_screen_reader_reads_each_files_kind_of_change_and_path() {
    let renamed = ChangedFile {
        path: "app/Basket.php".to_owned(),
        old_path: Some("app/Cart.php".to_owned()),
        kind: FileKind::Renamed,
        lines: Some(LineCount {
            added: 1,
            removed: 2,
        }),
        staging: None,
        discard: None,
    };
    assert_eq!(
        renamed.label(),
        "Renamed app/Basket.php from app/Cart.php, 1 line added, 2 removed"
    );
    assert_eq!(
        renamed.tooltip(),
        "app/Basket.php, renamed from app/Cart.php"
    );
    let logo = ChangedFile {
        path: "public/logo.png".to_owned(),
        old_path: None,
        kind: FileKind::Added,
        lines: None,
        staging: None,
        discard: None,
    };
    assert_eq!(logo.label(), "Added public/logo.png, binary");
    assert_eq!(logo.tooltip(), "public/logo.png");
}

#[test]
fn a_commits_byline_says_who_made_it_and_how_long_ago() {
    let commit = BranchCommit {
        id: "a1b2c3d".to_owned(),
        subject: "Sum the cart from its items".to_owned(),
        author: "Dev".to_owned(),
        time: 1_000_000,
    };
    let after = |seconds: i64| commit.byline(1_000_000 + seconds);
    assert_eq!(after(30), "Dev \u{b7} just now");
    assert_eq!(after(60), "Dev \u{b7} 1 minute ago");
    assert_eq!(after(3 * 3600 + 59), "Dev \u{b7} 3 hours ago");
    assert_eq!(after(30 * 3600), "Dev \u{b7} yesterday");
    assert_eq!(after(5 * 86_400), "Dev \u{b7} 5 days ago");
    // A clock behind the commit's says it was just made.
    assert_eq!(after(-120), "Dev \u{b7} just now");
}
