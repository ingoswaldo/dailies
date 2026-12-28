//! The session preview: what the New session dialog shows before anything is created.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use dailies_core::api::{NewAgent, ProjectChoices, SessionChoices};
use dailies_core::view_models::{
    BranchOutcomeView, PromptArgumentView, ResumeArgumentView, SessionModeView, SessionPreviewView,
};
use support::{TestHost, branch_with_commit, commit_config, git, remote_with};

/// A repository `name` on `main` with one commit, added as a project.
async fn host_with(name: &str) -> (TestHost, PathBuf) {
    let host = TestHost::start().await;
    let repo = host.repo(name);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    (host, repo)
}

/// The preview of a session of `project` in the default mode on `branch`, with `choices`.
async fn preview(
    host: &TestHost,
    project: &str,
    branch: &str,
    choices: &SessionChoices,
) -> SessionPreviewView {
    host.core()
        .preview_session(project, None, branch, choices)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_default_mode_is_the_configs_or_a_worktree_session_when_it_sets_none() {
    let (host, repo) = host_with("modes").await;

    let unset = preview(&host, "modes", "", &SessionChoices::default()).await;
    commit_config(&repo, "default_mode = \"single\"\n");
    let single = preview(&host, "modes", "", &SessionChoices::default()).await;

    assert_eq!(unset.default_mode, SessionModeView::Worktree);
    assert_eq!(unset.mode, SessionModeView::Worktree);
    assert_eq!(single.default_mode, SessionModeView::Single);
    assert_eq!(single.mode, SessionModeView::Single);
}

/// The base branches of `preview` as `(name, is_default)`.
fn base_branches(preview: &SessionPreviewView) -> Vec<(&str, bool)> {
    preview
        .base_branches
        .iter()
        .map(|base| (base.name.as_str(), base.is_default))
        .collect()
}

#[tokio::test]
async fn the_base_branches_are_the_local_ones_with_the_default_marked() {
    let (host, repo) = host_with("bases").await;
    git(&repo, &["branch", "develop"]);

    let from_main_checkout = preview(&host, "bases", "", &SessionChoices::default()).await;
    commit_config(&repo, "base_branch = \"develop\"\n");
    let from_config = preview(&host, "bases", "", &SessionChoices::default()).await;

    assert_eq!(
        base_branches(&from_main_checkout),
        [("develop", false), ("main", true)]
    );
    assert_eq!(
        base_branches(&from_config),
        [("develop", true), ("main", false)]
    );
}

/// The branch check of `preview`: its outcome and message.
fn branch_check(preview: &SessionPreviewView) -> (BranchOutcomeView, &str) {
    let check = preview.branch.as_ref().expect("a branch check");
    (check.outcome, check.message.as_str())
}

#[tokio::test]
async fn a_new_branch_starts_from_the_base_branch_and_says_to_fetch_a_teammates_first() {
    let (host, _repo) = host_with("check-new").await;

    let preview = preview(&host, "check-new", "feat-x", &SessionChoices::default()).await;

    let (outcome, message) = branch_check(&preview);
    assert_eq!(outcome, BranchOutcomeView::New);
    assert!(message.contains("from main"), "{message}");
    assert!(message.contains("git fetch"), "{message}");
}

#[tokio::test]
async fn an_existing_local_branch_is_used_as_it_is_and_kept_by_cut() {
    let (host, repo) = host_with("check-local").await;
    branch_with_commit(&repo, "teammate");

    let preview = preview(&host, "check-local", "teammate", &SessionChoices::default()).await;

    let (outcome, message) = branch_check(&preview);
    assert_eq!(outcome, BranchOutcomeView::Local);
    assert!(message.contains("keeps it"), "{message}");
}

#[tokio::test]
async fn a_branch_one_remote_has_is_made_from_its_remote_tracking_branch() {
    let (host, repo) = host_with("check-remote").await;
    remote_with(&host, &repo, "origin", &["teammate"]);

    let preview = preview(
        &host,
        "check-remote",
        "teammate",
        &SessionChoices::default(),
    )
    .await;

    let check = preview.branch.as_ref().unwrap();
    assert_eq!(check.outcome, BranchOutcomeView::Remote);
    assert_eq!(check.remote.as_deref(), Some("origin"));
    assert!(
        check.message.contains("origin/teammate"),
        "{}",
        check.message
    );
}

#[tokio::test]
async fn each_branch_the_session_cannot_use_is_a_problem_saying_why() {
    let (host, repo) = host_with("check-problems").await;
    git(&repo, &["branch", "elsewhere"]);
    let other = host.dir.path().join("other-worktree");
    git(
        &repo,
        &[
            "worktree",
            "add",
            "--quiet",
            other.to_str().unwrap(),
            "elsewhere",
        ],
    );
    remote_with(&host, &repo, "origin", &["shared"]);
    git(&repo, &["branch", "--quiet", "shared", "origin/shared"]);
    remote_with(&host, &repo, "upstream", &["shared"]);

    for (branch, expected) in [
        ("feat..x", "not a valid branch name"),
        ("elsewhere", "already checked out"),
        ("main", "base branch"),
        ("shared", "origin, upstream"),
    ] {
        let preview = preview(&host, "check-problems", branch, &SessionChoices::default()).await;
        let check = preview.branch.as_ref().unwrap();
        assert_eq!(check.outcome, BranchOutcomeView::Problem, "{branch}");
        assert!(
            check.message.contains(expected),
            "{branch}: {}",
            check.message
        );
        assert_eq!(check.session_url, None, "{branch}");
        assert!(!preview.can_create, "{branch}");
    }
}

#[tokio::test]
async fn the_session_url_is_the_slugs_and_says_when_a_suffix_is_added() {
    let (host, _repo) = host_with("urls").await;
    let port = host.host.proxy_addr().port();
    host.core()
        .create_session("urls", "feat/x", &SessionChoices::default())
        .await
        .unwrap();

    let free = preview(&host, "urls", "feat-y", &SessionChoices::default()).await;
    let taken = preview(&host, "urls", "feat-x", &SessionChoices::default()).await;

    let free = free.branch.unwrap();
    assert_eq!(
        free.session_url.as_deref(),
        Some(format!("https://feat-y.urls.localhost:{port}").as_str())
    );
    assert!(!free.is_slug_suffixed);
    let taken = taken.branch.unwrap();
    let url = taken.session_url.unwrap();
    assert!(url.starts_with("https://feat-x-"), "{url}");
    assert!(url.ends_with(&format!(".urls.localhost:{port}")), "{url}");
    assert!(taken.is_slug_suffixed);
}

#[tokio::test]
async fn no_branch_typed_yet_has_no_check_and_cannot_be_created() {
    let (host, _repo) = host_with("no-branch").await;

    let preview = preview(&host, "no-branch", "", &SessionChoices::default()).await;

    assert_eq!(preview.branch, None);
    assert!(!preview.can_create);
}

/// A project `name` on MySQL in `mode`, migrated by `after`, whose main checkout's `.env`
/// names the database `shop` on 127.0.0.1:3306.
async fn mysql_project(host: &TestHost, name: &str, mode: &str) -> PathBuf {
    let repo = support::project(
        host,
        name,
        &[".env"],
        &format!(
            "[copy]\nfiles = [\".env\"]\n[env.set]\nDB_DATABASE = \"{{{{database}}}}\"\n\
             [database]\nmode = \"{mode}\"\nafter = \"php artisan migrate --force\"\n\
             [database.connection]\nkeys = \"DB_*\"\n"
        ),
    )
    .await;
    support::write(
        &repo.join(".env"),
        "DB_CONNECTION=mysql\nDB_HOST=127.0.0.1\nDB_PORT=3306\nDB_DATABASE=shop\n\
         DB_USERNAME=shop\nDB_PASSWORD=secret\n",
    );
    repo
}

#[tokio::test]
async fn the_database_shows_its_default_mode_where_it_came_from_and_what_the_chosen_one_does() {
    let host = TestHost::start().await;
    mysql_project(&host, "shop", "clone").await;

    let default = preview(
        &host,
        "shop",
        "feat-checkout-v2",
        &SessionChoices::default(),
    )
    .await;
    let empty = preview(
        &host,
        "shop",
        "feat-checkout-v2",
        &SessionChoices {
            database: Some("empty".to_owned()),
            ..SessionChoices::default()
        },
    )
    .await;
    let shared = preview(
        &host,
        "shop",
        "feat-checkout-v2",
        &SessionChoices {
            database: Some("shared".to_owned()),
            ..SessionChoices::default()
        },
    )
    .await;

    let database = default.database.unwrap();
    assert_eq!(database.default_mode, "clone");
    assert_eq!(database.default_origin, ".dailies.toml");
    assert_eq!(database.mode, "clone");
    assert_eq!(
        database.description,
        "Clones shop into shop_feat_checkout_v2 on 127.0.0.1:3306, then runs php artisan \
         migrate --force."
    );
    let empty = empty.database.unwrap();
    assert_eq!(empty.mode, "empty");
    assert_eq!(
        empty.description,
        "Creates an empty shop_feat_checkout_v2 on 127.0.0.1:3306, then runs php artisan \
         migrate --force."
    );
    let shared = shared.database.unwrap();
    assert!(
        shared
            .description
            .starts_with("Uses the main checkout's database shop on 127.0.0.1:3306"),
        "{}",
        shared.description
    );
    assert!(default.can_create);
}

#[tokio::test]
async fn a_project_whose_sessions_get_no_database_has_none_and_refuses_a_mode() {
    let (host, _repo) = host_with("no-database").await;

    let none = preview(&host, "no-database", "feat-x", &SessionChoices::default()).await;
    let chosen = preview(
        &host,
        "no-database",
        "feat-x",
        &SessionChoices {
            database: Some("clone".to_owned()),
            ..SessionChoices::default()
        },
    )
    .await;

    assert_eq!(none.database, None);
    assert_eq!(none.database_problem, None);
    assert!(none.can_create);
    assert!(chosen.database_problem.unwrap().contains("no database"));
    assert!(!chosen.can_create);
}

/// Adds the custom agent `name` whose command is `command`, taking no first prompt.
async fn add_agent(host: &TestHost, name: &str, command: &str) {
    host.core()
        .add_agent(NewAgent {
            name: name.to_owned(),
            command: command.to_owned(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::None,
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();
}

/// An executable that does nothing, for an agent that is detected.
fn write_agent(host: &TestHost) -> String {
    let file = host.dir.path().join("bin/present-agent");
    support::write(&file, "#!/bin/sh\nexit 0\n");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    file.display().to_string()
}

#[tokio::test]
async fn the_agents_are_listed_with_whether_each_is_detected_and_an_undetected_choice_is_a_problem()
{
    let (host, _repo) = host_with("agents").await;
    add_agent(&host, "Present", &write_agent(&host)).await;
    add_agent(&host, "Absent", "/nowhere/absent-agent").await;

    let present = preview(
        &host,
        "agents",
        "feat-x",
        &SessionChoices::with_agent("present", Some("go")),
    )
    .await;
    let absent = preview(
        &host,
        "agents",
        "feat-x",
        &SessionChoices::with_agent("absent", None),
    )
    .await;

    let found: Vec<(&str, bool)> = present
        .agents
        .iter()
        .filter(|agent| !agent.built_in)
        .map(|agent| (agent.key.as_str(), agent.found.is_some()))
        .collect();
    assert_eq!(found, [("present", true), ("absent", false)]);
    assert_eq!(present.agent_problem, None);
    assert!(present.can_create);
    assert!(absent.agent_problem.unwrap().contains("absent"));
    assert!(!absent.can_create);
}

/// The preview of a single session of `project` with `choices`.
async fn single_preview(
    host: &TestHost,
    project: &str,
    choices: &SessionChoices,
) -> SessionPreviewView {
    host.core()
        .preview_session(project, Some("single"), "", choices)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_single_session_shows_the_main_checkout_and_warns_while_another_is_active() {
    let (host, repo) = host_with("single").await;
    add_agent(&host, "Present", &write_agent(&host)).await;
    let choices = SessionChoices::with_agent("present", None);

    let alone = single_preview(&host, "single", &choices).await;
    host.core()
        .create_single_session("single", "present", None, false)
        .await
        .unwrap();
    let beside = single_preview(&host, "single", &choices).await;

    assert_eq!(alone.mode, SessionModeView::Single);
    assert_eq!(alone.main_checkout, repo);
    assert_eq!(alone.main_checkout_branch, "main");
    assert_eq!(alone.active_single_sessions, Vec::new());
    assert_eq!(alone.single_warning, None);
    assert!(alone.can_create);
    let [active] = beside.active_single_sessions.as_slice() else {
        panic!("{:?}", beside.active_single_sessions);
    };
    assert_eq!(active.name, "Present on main");
    let warning = beside.single_warning.unwrap();
    assert!(warning.contains(&repo.display().to_string()), "{warning}");
    assert!(warning.contains("Present on main"), "{warning}");
    assert!(beside.can_create);
}

const LOADS_ANOTHERS: &str = "may load another session's conversation";

#[tokio::test]
async fn an_agent_that_resumes_the_latest_conversation_is_warned_of_while_another_is_active() {
    let (host, _repo) = host_with("single-latest").await;
    add_agent(&host, "Present", &write_agent(&host)).await;
    host.core()
        .add_agent(NewAgent {
            name: "Latest".to_owned(),
            command: write_agent(&host),
            arguments: Vec::new(),
            prompt: PromptArgumentView::None,
            resume: ResumeArgumentView::Latest {
                arguments: vec!["--continue".to_owned()],
            },
        })
        .await
        .unwrap();
    let latest = SessionChoices::with_agent("latest", None);

    let alone = single_preview(&host, "single-latest", &latest).await;
    host.core()
        .create_single_session("single-latest", "present", None, false)
        .await
        .unwrap();
    let beside = single_preview(&host, "single-latest", &latest).await;

    assert_eq!(alone.single_warning, None);
    let warning = beside.single_warning.unwrap();
    assert!(warning.contains("Present on main"), "{warning}");
    assert!(warning.contains(LOADS_ANOTHERS), "{warning}");
    assert!(beside.can_create);
}

#[tokio::test]
async fn an_agent_that_resumes_its_own_conversation_is_not_warned_of() {
    let (host, _repo) = host_with("single-exact").await;
    add_agent(&host, "Present", &write_agent(&host)).await;
    host.core()
        .create_single_session("single-exact", "present", None, false)
        .await
        .unwrap();

    for key in ["claude-code", "codex", "gemini-cli", "opencode", "present"] {
        let preview = single_preview(
            &host,
            "single-exact",
            &SessionChoices::with_agent(key, None),
        )
        .await;
        let warning = preview.single_warning.unwrap();
        assert!(!warning.contains(LOADS_ANOTHERS), "{key}: {warning}");
    }
}

#[tokio::test]
async fn a_single_session_needs_an_agent() {
    let (host, _repo) = host_with("single-agentless").await;

    let preview = single_preview(&host, "single-agentless", &SessionChoices::default()).await;

    assert!(preview.agent_problem.unwrap().contains("needs an agent"));
    assert!(!preview.can_create);
}

#[tokio::test]
async fn an_invalid_config_is_a_problem_as_config_show_says_it() {
    let (host, repo) = host_with("invalid-config").await;
    commit_config(&repo, "[processes\nweb = 1\n");

    let preview = preview(
        &host,
        "invalid-config",
        "feat-x",
        &SessionChoices::default(),
    )
    .await;
    let shown = host.core().config("invalid-config").await.unwrap_err();

    assert_eq!(
        preview.config_problem.as_deref(),
        Some(shown.message.as_str())
    );
    assert!(!preview.can_create);
}

#[tokio::test]
async fn a_dailies_toml_the_checked_out_branch_does_not_have_is_a_problem() {
    let (host, repo) = host_with("uncommitted-config").await;
    branch_with_commit(&repo, "teammate");
    commit_config(&repo, "[processes]\nworker = \"exec sleep 60\"\n");

    let committed = preview(
        &host,
        "uncommitted-config",
        "feat-x",
        &SessionChoices::default(),
    )
    .await;
    let lacking = preview(
        &host,
        "uncommitted-config",
        "teammate",
        &SessionChoices::default(),
    )
    .await;
    git(&repo, &["rm", "--quiet", ".dailies.toml"]);
    support::commit_all(&repo, "remove .dailies.toml");
    std::fs::write(repo.join(".dailies.toml"), "stack = \"laravel\"\n").unwrap();
    let untracked = preview(
        &host,
        "uncommitted-config",
        "feat-y",
        &SessionChoices::default(),
    )
    .await;

    assert_eq!(committed.config_problem, None);
    assert!(committed.can_create);
    let lacking = lacking.config_problem.unwrap();
    assert!(lacking.contains("commit it to teammate"), "{lacking}");
    let untracked = untracked.config_problem.unwrap();
    assert!(untracked.contains("commit it to main"), "{untracked}");
}

#[tokio::test]
async fn a_branch_with_its_own_dailies_toml_needs_consent_to_run_it() {
    let (host, repo) = host_with("branch-config").await;
    commit_config(&repo, "[processes]\nworker = \"exec sleep 60\"\n");
    branch_with_commit(&repo, "same");
    git(&repo, &["switch", "--quiet", "--create", "changed"]);
    commit_config(&repo, "[processes]\nworker = \"exec sleep 61\"\n");
    git(&repo, &["switch", "--quiet", "main"]);
    let none = SessionChoices::default();

    let new = preview(&host, "branch-config", "feat-x", &none).await;
    let same = preview(&host, "branch-config", "same", &none).await;
    let changed = preview(&host, "branch-config", "changed", &none).await;
    let from_changed = SessionChoices {
        base_branch: Some("changed".to_owned()),
        ..none.clone()
    };
    let based = preview(&host, "branch-config", "feat-y", &from_changed).await;

    assert_eq!(new.config_warning, None);
    assert_eq!(same.config_warning, None);
    let warning = changed.config_warning.unwrap();
    assert!(
        warning.contains("git show 'refs/heads/changed:.dailies.toml'"),
        "{warning}"
    );
    assert!(changed.can_create);
    assert!(based.config_warning.is_some());
}

#[tokio::test]
async fn a_session_of_a_branch_with_its_own_dailies_toml_is_refused_without_consent() {
    let (host, repo) = host_with("branch-config-create").await;
    commit_config(&repo, "[processes]\nworker = \"exec sleep 60\"\n");
    git(&repo, &["switch", "--quiet", "--create", "changed"]);
    commit_config(&repo, "[processes]\nworker = \"exec sleep 61\"\n");
    git(&repo, &["switch", "--quiet", "main"]);

    let refused = host
        .core()
        .create_session(
            "branch-config-create",
            "changed",
            &SessionChoices::default(),
        )
        .await
        .unwrap_err();
    let accepted = SessionChoices {
        accepts_branch_config: true,
        ..SessionChoices::default()
    };
    let session = host
        .core()
        .create_session("branch-config-create", "changed", &accepted)
        .await
        .unwrap();

    assert!(refused.message.contains("--accept-config"), "{refused:?}");
    assert_eq!(session.name, "changed");
}

#[tokio::test]
async fn a_value_naming_the_session_database_without_a_database_mode_is_a_problem() {
    let (host, repo) = host_with("no-database-mode").await;
    commit_config(&repo, "[env.set]\nDATABASE_URL = \"{{database_url}}\"\n");

    let preview = preview(
        &host,
        "no-database-mode",
        "feat-x",
        &SessionChoices::default(),
    )
    .await;

    let problem = preview.config_problem.unwrap();
    assert!(problem.contains("DATABASE_URL"), "{problem}");
    assert!(problem.contains("no [database] mode"), "{problem}");
    assert!(!preview.can_create);
}

#[tokio::test]
async fn previewing_changes_nothing_in_the_repository_or_the_store() {
    let host = TestHost::start().await;
    let repo = mysql_project(&host, "untouched", "clone").await;
    branch_with_commit(&repo, "teammate");
    remote_with(&host, &repo, "origin", &["remote-only"]);
    let refs = || {
        git(
            &repo,
            &["for-each-ref", "--format=%(refname) %(objectname)"],
        )
    };
    let (refs_before, status_before) = (refs(), support::status(&repo));
    let worktrees_before = support::worktrees(&repo);

    for branch in ["feat-x", "teammate", "remote-only", "main", "feat..x", ""] {
        for mode in [None, Some("single"), Some("worktree")] {
            host.core()
                .preview_session(
                    "untouched",
                    mode,
                    branch,
                    &SessionChoices {
                        database: Some("empty".to_owned()),
                        ..SessionChoices::default()
                    },
                )
                .await
                .unwrap();
        }
    }

    assert_eq!(refs(), refs_before);
    assert_eq!(support::status(&repo), status_before);
    assert_eq!(support::worktrees(&repo), worktrees_before);
    assert_eq!(host.core().sessions().await.unwrap(), Vec::new());
    assert!(!host.home().join("worktrees").exists());
}

#[tokio::test]
async fn a_base_branch_that_does_not_exist_or_a_detached_main_checkout_is_a_problem() {
    let (host, repo) = host_with("base-problems").await;

    let missing = preview(
        &host,
        "base-problems",
        "feat-x",
        &SessionChoices {
            base_branch: Some("nope".to_owned()),
            ..SessionChoices::default()
        },
    )
    .await;
    git(&repo, &["switch", "--quiet", "--detach"]);
    let detached = preview(&host, "base-problems", "feat-x", &SessionChoices::default()).await;

    assert!(missing.base_branch_problem.unwrap().contains("nope"));
    assert!(!missing.can_create);
    assert_eq!(detached.base_branch, None);
    assert!(
        detached
            .base_branch_problem
            .unwrap()
            .contains("not on a branch")
    );
    assert!(detached.base_branches.iter().all(|base| !base.is_default));
    assert!(!detached.can_create);
}
