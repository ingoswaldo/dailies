//! `dailies env show`, `stop`, `start` and `restart` against a running host (EN-9).

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::path::PathBuf;

use support::{Sandbox, assert_success, commit_all, stderr, stdout, write};

/// A SQLite project `name` with two processes, `worker` and `queue`, whose main checkout's
/// `.env` names its URL and no database file, added to the running host with the session
/// `<name>/feat-x` created. Returns the main checkout.
fn env_session(sandbox: &Sandbox, name: &str) -> PathBuf {
    let repo = sandbox.repo(name);
    write(&repo, ".gitignore", ".env\n/database/*.sqlite\n");
    write(
        &repo,
        ".dailies.toml",
        "[copy]\nfiles = [\".env\"]\n\n\
         [env.set]\nAPP_URL = \"{{url}}\"\nDB_DATABASE = \"{{database}}\"\n\n\
         [database]\nmode = \"empty\"\n\n[database.connection]\nkeys = \"DB_*\"\n\n\
         [processes]\nworker = \"exec sleep 60\"\nqueue = \"exec sleep 60\"\n",
    );
    commit_all(&repo);
    write(
        &repo,
        ".env",
        &format!("APP_URL=https://{name}.test\nDB_CONNECTION=sqlite\n"),
    );
    std::fs::create_dir_all(repo.join("database")).unwrap();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", name, "feat-x"]));
    repo
}

/// What `env show <session>` prints.
fn show(sandbox: &Sandbox, session: &str) -> String {
    let shown = sandbox.dailies(&["env", "show", session]);
    assert_success(&shown);
    stdout(&shown)
}

/// The line `env show` prints for `process`.
fn process_line(shown: &str, process: &str) -> String {
    shown
        .lines()
        .find(|line| line.trim_start().starts_with(&format!("{process} ")))
        .unwrap_or_else(|| panic!("no {process} in:\n{shown}"))
        .to_owned()
}

#[test]
fn env_show_prints_the_processes_database_env_values_and_setup_steps() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    env_session(&sandbox, "shop");

    let shown = show(&sandbox, "shop/feat-x");

    assert!(
        shown.starts_with("shop/feat-x  running · ready in "),
        "{shown}"
    );
    assert!(
        shown.contains("  .dailies.toml · processes from [processes]\n"),
        "{shown}"
    );
    let worker = process_line(&shown, "worker");
    assert!(worker.contains(" running "), "{worker}");
    assert!(worker.contains(" :2"), "{worker}");
    assert!(worker.ends_with("exec sleep 60"), "{worker}");
    assert!(shown.contains("  mode    empty\n"), "{shown}");
    assert!(shown.contains("  server  SQLite · "), "{shown}");
    assert!(
        shown.contains(".env — rewritten for this session"),
        "{shown}"
    );
    let app_url = process_line(&shown, "APP_URL");
    assert!(
        app_url.contains("https://feat-x.shop.localhost"),
        "{app_url}"
    );
    assert!(app_url.ends_with("https://shop.test"), "{app_url}");
    let db = process_line(&shown, "DB_DATABASE");
    assert!(db.ends_with(" -"), "{db}");
    assert!(
        shown.contains("done  Created worktree and branch"),
        "{shown}"
    );
    assert!(shown.contains("done  Created empty database"), "{shown}");
    assert!(shown.contains("done  Started 2 processes"), "{shown}");
    assert!(shown.contains("\n  ready in "), "{shown}");
}

#[test]
fn env_stop_and_start_act_on_one_process() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    env_session(&sandbox, "shop");

    let stopped = sandbox.dailies(&["env", "stop", "shop/feat-x", "queue"]);

    assert_success(&stopped);
    assert_eq!(
        stdout(&stopped),
        "Stopped queue of shop/feat-x; it stays down until it is started\n"
    );
    let shown = show(&sandbox, "shop/feat-x");
    assert!(
        process_line(&shown, "queue").contains(" stopped "),
        "{shown}"
    );
    assert!(
        process_line(&shown, "worker").contains(" running "),
        "{shown}"
    );
    assert!(shown.contains("1 of 2 processes running"), "{shown}");

    let started = sandbox.dailies(&["env", "start", "shop/feat-x", "queue"]);

    assert_success(&started);
    assert_eq!(stdout(&started), "Started queue of shop/feat-x\n");
    let shown = show(&sandbox, "shop/feat-x");
    assert!(
        process_line(&shown, "queue").contains(" running "),
        "{shown}"
    );
}

#[test]
fn env_stop_and_start_act_on_the_whole_environment() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    env_session(&sandbox, "shop");

    let stopped = sandbox.dailies(&["env", "stop", "shop/feat-x"]);

    assert_success(&stopped);
    assert_eq!(
        stdout(&stopped),
        "Stopped the environment of shop/feat-x; its agent keeps running\n"
    );
    assert!(show(&sandbox, "shop/feat-x").starts_with("shop/feat-x  stopped"));

    let started = sandbox.dailies(&["env", "start", "shop/feat-x"]);

    assert_success(&started);
    assert_eq!(stdout(&started), "Started the environment of shop/feat-x\n");
    let shown = show(&sandbox, "shop/feat-x");
    assert!(shown.starts_with("shop/feat-x  running"), "{shown}");
    assert!(
        process_line(&shown, "queue").contains(" running "),
        "{shown}"
    );
}

#[test]
fn env_restart_brings_back_a_process_stopped_by_hand() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    env_session(&sandbox, "shop");
    assert_success(&sandbox.dailies(&["env", "stop", "shop/feat-x", "queue"]));

    let restarted = sandbox.dailies(&["env", "restart", "shop/feat-x"]);

    assert_success(&restarted);
    assert_eq!(
        stdout(&restarted),
        "Restarted every process of shop/feat-x\n"
    );
    let shown = show(&sandbox, "shop/feat-x");
    assert!(
        process_line(&shown, "queue").contains(" running "),
        "{shown}"
    );
}

#[test]
fn an_unknown_process_fails_with_a_clear_message() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    env_session(&sandbox, "shop");

    let stopped = sandbox.dailies(&["env", "stop", "shop/feat-x", "mailer"]);

    assert!(!stopped.status.success());
    assert!(
        stderr(&stopped).contains("shop/feat-x has no process mailer"),
        "{}",
        stderr(&stopped)
    );
}
