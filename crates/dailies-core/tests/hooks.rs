//! Lifecycle hooks (EN-8): `after_create` and `before_start` run in the worktree with the
//! session's `DAILIES_*` variables, in the order the config lists them, after `[database]
//! after` and before the processes; `before_delete` runs before a cut removes anything. A
//! failing hook says which command failed and what it last wrote.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use dailies_core::api::{BeforeDelete, ErrorKind, ProjectChoices, SessionChoices};
use dailies_core::view_models::{ProcessView, SessionStatus};
use support::{TestHost, project, wait_for_file, write};

/// The `.dailies.toml` of a project on SQLite with an empty session database, whose
/// `[database] after` and `worker` process each add a line to `hooks.log` in the worktree,
/// followed by `hooks`.
fn config(hooks: &str) -> String {
    format!(
        r#"
[copy]
files = [".env"]

[env.set]
APP_URL = "{{{{url}}}}"
DB_DATABASE = "{{{{database}}}}"

[database]
mode = "empty"
after = "echo after >> hooks.log"

[database.connection]
keys = "DB_*"

[processes]
worker = "echo process >> hooks.log; echo $$ > worker.pid; exec sleep 60"

[hooks]
{hooks}
"#
    )
}

/// A project `name` whose `.dailies.toml` is [`config`] with `hooks`, and whose main
/// checkout's `.env` uses SQLite. Returns its main checkout.
async fn hooks_project(host: &TestHost, name: &str, hooks: &str) -> PathBuf {
    let repo = project(
        host,
        name,
        &[".env", "/database/*.sqlite", "hooks.log", "worker.pid"],
        &config(hooks),
    )
    .await;
    write(&repo.join(".env"), "DB_CONNECTION=sqlite\n");
    fs::create_dir_all(repo.join("database")).unwrap();
    repo
}

/// The lines of `hooks.log` in `worktree` once `last` is among them.
async fn log_through(worktree: &Path, last: &str) -> Vec<String> {
    let path = worktree.join("hooks.log");
    for _ in 0..200 {
        let text = wait_for_file(&path).await;
        if text.lines().any(|line| line == last) {
            return text.lines().map(str::to_owned).collect();
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("`{last}` never reached {}", path.display());
}

#[tokio::test]
async fn hooks_run_in_order_in_the_worktree_after_the_database_and_before_the_processes() {
    let host = TestHost::start().await;
    hooks_project(
        &host,
        "order",
        r#"
after_create = [
    "echo after_create $DAILIES_URL $(pwd -P) >> hooks.log",
    "echo after_create sees $(grep APP_URL .env) >> hooks.log",
]
before_start = ["echo before_start $DAILIES_SESSION >> hooks.log"]
"#,
    )
    .await;

    let session = host
        .core()
        .create_session("order", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let url = format!(
        "https://feat-x.order.localhost:{}",
        host.host.proxy_addr().port()
    );
    let worktree = session.worktree.as_deref().unwrap().canonicalize().unwrap();
    assert_eq!(
        log_through(session.worktree.as_deref().unwrap(), "process").await,
        [
            "after".to_owned(),
            format!("after_create {url} {}", worktree.display()),
            format!("after_create sees APP_URL={url}"),
            "before_start feat-x".to_owned(),
            "process".to_owned(),
        ]
    );
}

#[tokio::test]
async fn a_failing_after_create_hook_fails_setup_with_its_command_and_last_output() {
    let host = TestHost::start().await;
    hooks_project(
        &host,
        "after-create-fails",
        r#"
after_create = [
    "for n in $(seq 1 30); do echo line $n; done; echo no storage >&2; exit 4",
    "echo second >> hooks.log",
]
before_start = ["echo before_start >> hooks.log"]
"#,
    )
    .await;

    let error = host
        .core()
        .create_session("after-create-fails", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(
        error.message.contains(
            "the after_create hook `for n in $(seq 1 30); do echo line $n; done; echo no \
             storage >&2; exit 4` failed"
        ),
        "{error}"
    );
    assert!(error.message.contains("exit status: 4"), "{error}");
    assert!(error.message.contains("no storage"), "{error}");
    assert!(error.message.contains("line 30"), "{error}");
    assert!(
        !error.message.contains("line 1\n"),
        "only the last lines: {error}"
    );
    let [session] = host.core().sessions().await.unwrap().try_into().unwrap();
    assert_eq!(session.status, Some(SessionStatus::Failed));
    assert!(
        session
            .processes
            .iter()
            .all(|process| !process.is_running()),
        "{:?}",
        session.processes
    );
    let log = fs::read_to_string(session.worktree.as_deref().unwrap().join("hooks.log")).unwrap();
    assert_eq!(log, "after\n", "nothing after the failing hook ran");
}

#[tokio::test]
async fn a_failing_before_start_hook_fails_setup_before_any_process_starts() {
    let host = TestHost::start().await;
    hooks_project(
        &host,
        "before-start-fails",
        r#"
after_create = ["echo after_create >> hooks.log"]
before_start = ["echo cache is cold; false"]
"#,
    )
    .await;

    let error = host
        .core()
        .create_session("before-start-fails", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert!(
        error
            .message
            .contains("the before_start hook `echo cache is cold; false` failed"),
        "{error}"
    );
    assert!(error.message.contains("cache is cold"), "{error}");
    let [session] = host.core().sessions().await.unwrap().try_into().unwrap();
    assert_eq!(session.status, Some(SessionStatus::Failed));
    assert!(
        session
            .processes
            .iter()
            .all(|process| !process.is_running()),
        "{:?}",
        session.processes
    );
    let log = fs::read_to_string(session.worktree.as_deref().unwrap().join("hooks.log")).unwrap();
    assert_eq!(log, "after\nafter_create\n", "no process started");
}

/// The `artisan` of a Laravel app, cut down to `storage:link`, which links `public/storage`
/// to `storage/app/public` by absolute path as Laravel's does.
const ARTISAN: &str = r#"<?php
if (($argv[1] ?? '') !== 'storage:link') {
    echo "\n   ERROR  Command \"{$argv[1]}\" is not defined.\n";
    exit(1);
}
$link = __DIR__.'/public/storage';
if (file_exists($link)) {
    echo "\n   ERROR  The [public/storage] link already exists.\n";
    exit(1);
}
symlink(__DIR__.'/storage/app/public', $link);
echo "\n   INFO  The [public/storage] link has been connected to [storage/app/public].\n";
"#;

#[tokio::test]
async fn php_artisan_storage_link_as_an_after_create_hook_links_the_worktrees_own_storage() {
    support::require_php();
    let host = TestHost::start().await;
    let repo = host.repo("storage-link");
    write(&repo.join(".gitignore"), "/public/storage\n");
    write(&repo.join("artisan"), ARTISAN);
    write(&repo.join("public/index.php"), "<?php\n");
    write(
        &repo.join("storage/app/public/.gitignore"),
        "*\n!.gitignore\n",
    );
    support::commit_all(&repo, "a Laravel app");
    support::commit_config(
        &repo,
        "[hooks]\nafter_create = [\"php artisan storage:link\"]\n\n\
         [processes]\nworker = \"exec sleep 60\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("storage-link", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let link = session.worktree.as_deref().unwrap().join("public/storage");
    assert!(
        support::is_symlink(&link),
        "{} is no symlink",
        link.display()
    );
    assert_eq!(
        fs::read_link(&link).unwrap(),
        session
            .worktree
            .as_deref()
            .unwrap()
            .join("storage/app/public")
    );
    assert!(
        !repo.join("public/storage").exists(),
        "the main checkout got a link"
    );
}

/// A `before_delete` hook that writes to `out`, outside the worktree, what is still there
/// when it runs: the session database, the worker's process and the session's variables.
fn reporting_hook(out: &Path) -> String {
    let out = out.display();
    format!(
        r#"before_delete = [
    "ls database > {out}",
    "kill -0 $(cat worker.pid) && echo worker running >> {out}",
    "echo $DAILIES_SESSION $DAILIES_DATABASE >> {out}",
]"#
    )
}

#[tokio::test]
async fn before_delete_hooks_run_before_the_cut_removes_or_stops_anything() {
    let host = TestHost::start().await;
    let out = host.dir.path().join("at-cut");
    let repo = hooks_project(&host, "cut-hooks", &reporting_hook(&out)).await;
    let session = host
        .core()
        .create_session("cut-hooks", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    log_through(session.worktree.as_deref().unwrap(), "process").await;

    host.core()
        .cut_session("cut-hooks/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    let database = session
        .worktree
        .as_deref()
        .unwrap()
        .join("database/database.sqlite");
    assert_eq!(
        fs::read_to_string(&out).unwrap(),
        format!(
            "database.sqlite\nworker running\nfeat-x {}\n",
            database.display()
        )
    );
    assert!(
        !session.worktree.as_deref().unwrap().exists(),
        "the cut went on after the hooks"
    );
    assert_eq!(support::branches(&repo), ["main"]);
}

#[tokio::test]
async fn a_failing_before_delete_hook_stops_the_cut_until_it_is_told_to_go_on_without_it() {
    let host = TestHost::start().await;
    let out = host.dir.path().join("at-cut");
    let repo = hooks_project(
        &host,
        "cut-fails",
        &format!(
            r#"before_delete = ["echo queue is busy; exit 2", "echo second >> {}"]"#,
            out.display()
        ),
    )
    .await;
    let created = host
        .core()
        .create_session("cut-fails", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    log_through(created.worktree.as_deref().unwrap(), "process").await;

    let error = host
        .core()
        .cut_session("cut-fails/feat-x", BeforeDelete::Run)
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::HookFailed);
    assert!(
        error
            .message
            .contains("the before_delete hook `echo queue is busy; exit 2` failed"),
        "{error}"
    );
    assert!(error.message.contains("queue is busy"), "{error}");
    let session = host.core().session("cut-fails/feat-x").await.unwrap();
    assert_eq!(support::owned(&session), support::owned(&created));
    assert!(
        session.processes.iter().all(ProcessView::is_running),
        "the processes were stopped: {:?}",
        session.processes
    );
    assert!(!out.exists(), "a hook after the failing one ran");

    let cut = host
        .core()
        .cut_session("cut-fails/feat-x", BeforeDelete::Skip)
        .await
        .unwrap();

    assert_eq!(cut.removed.len(), created.owned.len());
    assert!(!created.worktree.as_deref().unwrap().exists());
    assert_eq!(support::branches(&repo), ["main"]);
    assert!(!out.exists(), "the hooks ran again");
}
