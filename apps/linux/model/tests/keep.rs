//! The Keep dialog against a fake core, with Keep checks and outcomes built by hand: what
//! it shows for a merge project and a `pull-request` project, the clean-up it lets the user
//! pick, what keeping sends the core, conflicts and refusals, and the selection after a
//! session is kept.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;

use dailies_core::api::{ApiError, ErrorKind, KeepChoices};
use dailies_core::view_models::{
    ActiveSingleView, KeepCheckView, KeepConflictView, KeepOutcomeView, LeftView, MergePlaceView,
    PullRequestStateView, SessionStatus,
};
use dailies_linux_model::{
    CoreError, Dialog, HostModel, Keep, KeepBody, KeepCheck, KeepStrategy, Landed, Selection,
    SessionOutcome, SidebarItem,
};
use gio::prelude::*;

use crate::fake::{
    FakeCore, kept_of, landing_check, merge_check, project, single_session, with_agent,
    worktree_session,
};

const SESSION: &str = "shop/feat-cart";

/// A model running on a core with the project `shop` and its running worktree session
/// `feat-cart`, whose agent Claude Code runs and whose Keep check is `check`, with the
/// session selected.
async fn running(check: KeepCheckView) -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    core.add_session(with_agent(
        worktree_session("shop", "feat-cart", SessionStatus::Running),
        "Claude Code",
    ));
    core.set_keep_check(check);
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session(SESSION.to_owned()));
    (core, model)
}

/// Opens Keep on the selected session, and returns it once its Keep check is read.
async fn open(model: &HostModel) -> Keep {
    model.open_keep().await;
    assert_eq!(model.dialog(), Dialog::Keep);
    model.keep().expect("Keep is open")
}

/// What Keep shows of its Keep check.
fn check(keep: &Keep) -> KeepCheck {
    keep.check().expect("the Keep check was read")
}

#[glib::async_test]
async fn keep_shows_what_it_merges_where_in_a_merge_project() {
    let (_core, model) = running(merge_check(SESSION)).await;

    let keep = open(&model).await;

    let check = check(&keep);
    assert_eq!(check.title, "Keep feat-cart");
    assert_eq!(
        check.subtitle,
        "Merge into main, then clean up \u{b7} 2 commits \u{b7} 3 files \u{b7} +40 \u{2212}6"
    );
    let KeepBody::Merge(merging) = &check.body else {
        panic!("Keep merges: {:?}", check.body);
    };
    assert_eq!(merging.merge_detail, "keeps the 2 commits");
    assert!(!merging.is_nothing_to_merge);
    assert_eq!(merging.uncommitted, None);
    let place = merging
        .place
        .as_ref()
        .expect("the merge runs in the main checkout");
    assert_eq!(
        place.label,
        "The merge runs in the main checkout /code/shop"
    );
    assert_eq!(
        place
            .preconditions
            .iter()
            .map(|precondition| (precondition.title.as_str(), precondition.is_passed))
            .collect::<Vec<_>>(),
        [
            ("On main, the base branch", true),
            ("No uncommitted changes", true),
            ("No active single session", true),
        ]
    );
    assert_eq!(
        check.footnote,
        "Only resources Dailies created are removed. The main checkout's database shop is \
         never touched. On a merge conflict nothing changes, and Dailies offers to ask the \
         agent to rebase onto main."
    );
    assert_eq!(check.keep_label, "Keep");
    assert_eq!(keep.squash_message(), "Merge feat-cart");
    assert!(keep.can_keep());
}

/// The clean-up rows, as `[x] <title>` or `[ ] <title>`, with what they remove.
fn cleanup(keep: &Keep) -> Vec<String> {
    keep.cleanup()
        .expect("the Keep check was read")
        .rows
        .iter()
        .map(|row| {
            let tick = if row.is_ticked { "[x]" } else { "[ ]" };
            let required = if row.required.is_some() {
                " (required)"
            } else {
                ""
            };
            let name = row.name.as_deref().unwrap_or_default();
            format!("{tick} {}{required}: {name}", row.title)
        })
        .collect()
}

/// The sessions the sidebar lists.
fn listed(model: &HostModel) -> Vec<String> {
    model
        .sidebar()
        .iter::<SidebarItem>()
        .map(|item| item.expect("the sidebar lists sidebar items"))
        .filter_map(|item| item.session())
        .collect()
}

/// What the fake core was asked to do, Keep checks and pull requests left out.
fn keep_calls(core: &FakeCore) -> Vec<String> {
    core.calls
        .borrow()
        .iter()
        .filter(|call| {
            call.starts_with("keep ") || call.starts_with("ask-agent") || call.starts_with("end ")
        })
        .cloned()
        .collect()
}

#[glib::async_test]
async fn the_session_offers_keep_which_opens_on_its_keep_check() {
    let (core, model) = running(merge_check(SESSION)).await;

    let header = model.session_header().expect("a session is selected");
    assert!(header.can_choose(SessionOutcome::Keep));
    let keep = open(&model).await;

    assert_eq!(keep.session(), SESSION);
    assert!(
        core.calls
            .borrow()
            .contains(&format!("keep-check {SESSION}"))
    );
}

#[glib::async_test]
async fn every_clean_up_item_starts_ticked_and_the_processes_stay_ticked() {
    let (_core, model) = running(merge_check(SESSION)).await;
    let keep = open(&model).await;

    keep.toggle_cleanup("processes");

    assert_eq!(
        cleanup(&keep),
        [
            "[x] Stop the processes and remove the session URL (required): \
             feat-cart.shop.localhost:7443",
            "[x] Drop the session database: shop_feat-cart",
            "[x] Remove the worktree: /home/dev/.dailies/worktrees/shop/feat-cart",
            "[x] Delete the branch: feat-cart",
        ]
    );
}

#[glib::async_test]
async fn unticking_the_worktree_leaves_the_branch_and_ticking_the_branch_ticks_it_again() {
    let (_core, model) = running(merge_check(SESSION)).await;
    let keep = open(&model).await;

    keep.toggle_cleanup("worktree");
    let left = cleanup(&keep);
    keep.toggle_cleanup("branch");

    assert_eq!(
        &left[2..],
        [
            "[ ] Remove the worktree: /home/dev/.dailies/worktrees/shop/feat-cart",
            "[ ] Delete the branch: feat-cart",
        ]
    );
    assert_eq!(
        &cleanup(&keep)[2..],
        [
            "[x] Remove the worktree: /home/dev/.dailies/worktrees/shop/feat-cart",
            "[x] Delete the branch: feat-cart",
        ]
    );
}

#[glib::async_test]
async fn keeping_merges_and_removes_only_what_the_user_ticked_then_the_session_leaves() {
    let (core, model) = running(merge_check(SESSION)).await;
    let keep = open(&model).await;
    keep.toggle_cleanup("database");

    let done = model.confirm_keep(false).await;

    assert_eq!(done.as_deref(), Some("Kept feat-cart"));
    // The squash message is the core's, untouched, so the core names the commit itself.
    assert_eq!(
        keep_calls(&core),
        [format!("keep {SESSION} strategy=squash leave=database")]
    );
    let kept = keep.kept().expect("the dialog shows what keeping did");
    assert_eq!(kept.subtitle, "Squashed into main as c0ffee1");
    assert_eq!(
        kept.removed,
        "Removed the processes, the session URL, the worktree and the branch."
    );
    assert_eq!(
        kept.left_behind.as_deref(),
        Some("Left in place, and no longer Dailies': the session database shop_feat-cart")
    );
    assert_eq!(
        kept.commands
            .iter()
            .map(|command| command.command.as_str())
            .collect::<Vec<_>>(),
        ["php artisan migrate"]
    );
    assert!(!keep.can_keep(), "a kept session can't be kept again");
    assert_eq!(listed(&model), Vec::<String>::new());
    assert_eq!(model.selection(), Selection::Home);
}

#[glib::async_test]
async fn a_session_whose_clean_up_failed_stays_selected() {
    let (core, model) = running(merge_check(SESSION)).await;
    let mut kept = kept_of(&merge_check(SESSION), &KeepChoices::default());
    let worktree = kept.removed.remove(2);
    kept.failed = vec![LeftView {
        resource: worktree,
        problem: "it has files git doesn't track".to_owned(),
    }];
    *core.keep_outcome.borrow_mut() = Some(Ok(KeepOutcomeView::Kept(kept)));
    let keep = open(&model).await;

    model.confirm_keep(false).await;

    let kept = keep.kept().expect("the dialog shows what keeping did");
    assert_eq!(
        kept.failed,
        [
            "the worktree /home/dev/.dailies/worktrees/shop/feat-cart: it has files git doesn't \
             track"
        ]
    );
    assert_eq!(model.selection(), Selection::Session(SESSION.to_owned()));
}

#[glib::async_test]
async fn an_edited_squash_message_or_another_strategy_goes_to_the_core() {
    let (core, model) = running(merge_check(SESSION)).await;
    let keep = open(&model).await;

    keep.set_squash_message("Add the cart");
    model.confirm_keep(false).await;
    model.close_dialog();
    core.add_session(worktree_session(
        "shop",
        "feat-cart",
        SessionStatus::Running,
    ));
    model.refresh().await;
    model.select(&Selection::Session(SESSION.to_owned()));
    let keep = open(&model).await;
    keep.set_strategy(KeepStrategy::Merge);
    model.confirm_keep(false).await;

    assert_eq!(
        keep_calls(&core),
        [
            format!("keep {SESSION} strategy=squash message=Add the cart"),
            format!("keep {SESSION} strategy=merge"),
        ]
    );
}

#[glib::async_test]
async fn keep_needs_a_squash_message_and_a_commit_message_for_uncommitted_files() {
    let mut check = merge_check(SESSION);
    check.uncommitted = vec!["app/Cart.php".to_owned()];
    let (core, model) = running(check).await;
    let keep = open(&model).await;

    let KeepBody::Merge(merging) = keep.check().expect("read").body else {
        panic!("Keep merges");
    };
    assert_eq!(
        merging.uncommitted.as_deref(),
        Some("1 session file is uncommitted. Commit it first as")
    );
    assert!(!keep.can_keep(), "the uncommitted files need a message");
    keep.set_commit_message("Add the cart");
    keep.set_squash_message("  ");
    assert!(!keep.can_keep(), "a squash needs a message");
    keep.set_strategy(KeepStrategy::Rebase);
    assert!(keep.can_keep());

    model.confirm_keep(false).await;

    assert_eq!(
        keep_calls(&core),
        [format!(
            "keep {SESSION} strategy=rebase commit=Add the cart"
        )]
    );
}

#[glib::async_test]
async fn a_main_checkout_that_isnt_ready_refuses_keep_and_end_ends_its_single_session() {
    let mut check = merge_check(SESSION);
    check.can_keep = false;
    check.preconditions[0].is_passed = false;
    check.preconditions[0].instead = Some("feat-old".to_owned());
    let active = &mut check.preconditions[2];
    active.is_passed = false;
    active.sessions = vec![ActiveSingleView {
        session: "shop/claude-code-on-main".to_owned(),
        name: "Claude Code on main".to_owned(),
        agent: "Claude Code".to_owned(),
        is_agent_running: true,
    }];
    let (core, model) = running(check).await;
    core.add_session(single_session("shop", "Claude Code"));
    model.refresh().await;
    let keep = open(&model).await;

    let check = keep.check().expect("read");
    let KeepBody::Refused(refusal) = &check.body else {
        panic!("Keep is refused: {:?}", check.body);
    };
    let place = refusal
        .place
        .as_ref()
        .expect("the main checkout isn't ready");
    let lines: Vec<_> = place
        .preconditions
        .iter()
        .map(|precondition| (precondition.title.as_str(), precondition.fix.as_deref()))
        .collect();
    assert_eq!(
        lines,
        [
            (
                "On feat-old, not the base branch main",
                Some(
                    "Switch it to main yourself; Dailies never changes the main checkout's \
                     branch."
                )
            ),
            ("No uncommitted changes", None),
            (
                "A single session is active: Claude Code on main",
                Some("End it first, so its agent isn't editing while the merge runs.")
            ),
        ]
    );
    assert!(check.can_check_again);
    assert!(!keep.can_keep());

    let endable = place.preconditions[2].endable[0].session.clone();
    model.end_for_keep(&endable).await;

    assert_eq!(keep_calls(&core), ["end shop/claude-code-on-main"]);
    assert_eq!(listed(&model), [SESSION]);
}

#[glib::async_test]
async fn in_a_pull_request_project_keep_waits_for_the_pull_request_to_be_merged() {
    let (core, model) = running(landing_check(SESSION, PullRequestStateView::Open)).await;
    let keep = open(&model).await;

    let check = keep.check().expect("read");
    assert_eq!(
        check.subtitle,
        "Lands in main through #12, so Keep merges nothing, then cleans up"
    );
    let KeepBody::Refused(refusal) = &check.body else {
        panic!("Keep waits for the pull request: {:?}", check.body);
    };
    assert_eq!(
        refusal.blocked.as_deref(),
        Some("#12 isn't merged on GitHub yet: merge it there first")
    );
    assert!(!keep.can_keep());

    core.set_keep_check(landing_check(SESSION, PullRequestStateView::Merged));
    keep.read_check().await;

    let check = keep.check().expect("read");
    assert_eq!(
        check.body,
        KeepBody::Landed(Landed::Merged(
            "#12 is merged on the code host, so Keep merges nothing: it only cleans up.".to_owned()
        ))
    );
    assert_eq!(
        check.footnote,
        "Only resources Dailies created are removed. The main checkout's database shop is \
         never touched. The branch on the remote and its pull request stay as they are."
    );
    assert!(keep.can_keep());
    model.confirm_keep(false).await;
    assert_eq!(
        keep.kept().expect("kept").subtitle,
        "Merged into main through #12; Dailies merged nothing"
    );
}

#[glib::async_test]
async fn without_the_code_host_keep_waits_for_the_user_to_confirm_the_merge() {
    let mut check = landing_check(SESSION, PullRequestStateView::Merged);
    check.pull_request = None;
    check.confirm_merged = Some("no gh or glab is logged in to github.com".to_owned());
    let (core, model) = running(check).await;
    let keep = open(&model).await;

    assert_eq!(
        keep.check().expect("read").body,
        KeepBody::Landed(Landed::Confirm {
            reason: "No gh or glab is logged in to github.com.".to_owned(),
            label: "feat-cart was merged into main on the code host".to_owned(),
        })
    );
    assert!(!keep.can_keep());
    keep.set_is_merge_confirmed(true);
    model.confirm_keep(false).await;

    assert_eq!(
        keep_calls(&core),
        [format!("keep {SESSION} strategy=squash merged-confirmed")]
    );
}

#[glib::async_test]
async fn a_conflict_changes_nothing_and_offers_to_ask_the_agent_to_rebase() {
    let (core, model) = running(merge_check(SESSION)).await;
    *core.keep_outcome.borrow_mut() = Some(Ok(KeepOutcomeView::Conflict(KeepConflictView {
        session: SESSION.to_owned(),
        base_branch: "main".to_owned(),
        files: vec!["app/Cart.php".to_owned()],
        rebase_request: "Rebase onto main".to_owned(),
        can_ask_agent: true,
    })));
    let keep = open(&model).await;

    let done = model.confirm_keep(false).await;
    keep.ask_agent_to_rebase().await;

    assert_eq!(done, None);
    let conflict = keep.conflict().expect("the dialog shows the conflict");
    assert_eq!(conflict.files, ["app/Cart.php"]);
    assert_eq!(
        conflict.asked.as_deref(),
        Some("Asked the agent to rebase onto main.")
    );
    assert_eq!(
        keep_calls(&core),
        [
            format!("keep {SESSION} strategy=squash"),
            format!("ask-agent {SESSION}"),
        ]
    );
    assert_eq!(model.selection(), Selection::Session(SESSION.to_owned()));
    assert!(keep.can_keep(), "the user can try again once it is rebased");
}

#[glib::async_test]
async fn the_cores_refusal_shows_in_the_dialog_with_the_check_read_again() {
    let (core, model) = running(merge_check(SESSION)).await;
    *core.keep_outcome.borrow_mut() = Some(Err(CoreError::Api(ApiError {
        kind: ErrorKind::Conflict,
        message: "Dailies can't keep shop/feat-cart yet; nothing has changed".to_owned(),
    })));
    let keep = open(&model).await;

    model.confirm_keep(false).await;

    assert_eq!(
        keep.problem().as_deref(),
        Some("Dailies can't keep shop/feat-cart yet; nothing has changed")
    );
    let checks = core
        .calls
        .borrow()
        .iter()
        .filter(|call| call.starts_with("keep-check"))
        .count();
    assert_eq!(checks, 2);
}

#[glib::async_test]
async fn a_failing_hook_after_the_merge_offers_to_clean_up_without_the_hooks() {
    let (core, model) = running(merge_check(SESSION)).await;
    *core.keep_outcome.borrow_mut() = Some(Err(CoreError::Api(ApiError {
        kind: ErrorKind::HookFailed,
        message: "php artisan cache:clear exited with 1".to_owned(),
    })));
    let keep = open(&model).await;
    model.confirm_keep(false).await;
    let mut merged = merge_check(SESSION);
    merged.is_merged = true;
    core.set_keep_check(merged);
    keep.read_check().await;
    *core.keep_outcome.borrow_mut() = None;

    let failure = keep.hook_failure();
    let check = keep.check().expect("read");
    model.confirm_keep(true).await;

    assert_eq!(
        failure.as_deref(),
        Some("php artisan cache:clear exited with 1")
    );
    assert_eq!(check.body, KeepBody::CleanUp);
    assert_eq!(check.keep_label, "Clean up");
    assert_eq!(
        keep_calls(&core),
        [
            format!("keep {SESSION} strategy=squash"),
            format!("keep {SESSION} strategy=squash skip-hooks"),
        ]
    );
}

#[glib::async_test]
async fn closing_keep_keeps_nothing() {
    let (core, model) = running(merge_check(SESSION)).await;
    open(&model).await;

    model.close_dialog();

    assert_eq!(model.dialog(), Dialog::None);
    assert_eq!(model.keep(), None);
    assert_eq!(keep_calls(&core), Vec::<String>::new());
}

#[glib::async_test]
async fn a_merge_without_a_checkout_says_so() {
    let mut check = merge_check(SESSION);
    check.place = Some(MergePlaceView::WithoutCheckout);
    check.preconditions.clear();
    let (_core, model) = running(check).await;
    let keep = open(&model).await;

    let KeepBody::Merge(merging) = keep.check().expect("read").body else {
        panic!("Keep merges");
    };
    let place = merging.place.expect("it says where the merge runs");
    assert_eq!(
        place.label,
        "main isn't checked out anywhere, so Dailies merges without a checkout."
    );
    assert_eq!(place.preconditions.len(), 0);
}
