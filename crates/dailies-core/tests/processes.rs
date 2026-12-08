//! An environment's processes (EN-5, EN-9, ADR-0006): listed by `php artisan dev:list`, or
//! the laravel preset's fallback without it; each with its own port; restarted after a
//! crash with backoff; stopped with everything they started; and their logs.
//!
//! The Laravel apps here are stand-ins: an `artisan` PHP script that knows only the
//! commands Dailies runs, so the tests need `php` but no Composer packages.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use std::time::Duration;

use dailies_core::api::{BeforeDelete, ErrorKind, Events, ProjectChoices, SessionChoices};
use dailies_core::view_models::{EventView, ProcessView, SessionStatus, SessionView};
use support::{TestHost, commit_all, commit_config, pid_of, write};

/// The `dev:list` of a Laravel 13 app that registers queue listeners and drops `server`
/// when `APP_URL` is a Valet `.test` domain, as vensure's `DevServiceProvider` does. PHP
/// prints a deprecation notice before the JSON, as it does for some apps.
const LARAVEL_13: &str = r#"
    $host = parse_url($env['APP_URL'] ?? '', PHP_URL_HOST) ?? '';
    $list = [];
    if (! str_ends_with($host, '.test')) {
        $list[] = ['command' => 'php artisan serve', 'name' => 'server', 'color' => '#a', 'source' => 'x', 'priority' => 0];
    }
    $list[] = ['command' => 'php artisan queue:listen --queue=default --tries=1 --timeout=0', 'name' => 'queue'];
    $list[] = ['command' => 'php artisan queue:listen --queue=exports --tries=1 --timeout=0', 'name' => 'queue-exports'];
    $list[] = ['command' => 'php artisan pail --timeout=0', 'name' => 'logs'];
    $list[] = ['command' => 'npm run dev', 'name' => 'vite'];
    echo "\nDeprecated: a notice PHP printed first\n\n";
    echo json_encode($list), "\n";
"#;

/// Laravel 12 and older: artisan has no `dev` commands, and says so on stdout.
const LARAVEL_12: &str = r#"
    echo "\n   ERROR  There are no commands defined in the \"dev\" namespace.  \n\n";
    exit(1);
"#;

/// Laravel's own router for PHP's built-in server, from
/// `vendor/laravel/framework/src/Illuminate/Foundation/resources/server.php` (Laravel 13),
/// which `php artisan serve` runs from `public/`.
const LARAVEL_SERVER_PHP: &str = r#"<?php

$publicPath = getcwd();

$uri = urldecode(
    parse_url($_SERVER['REQUEST_URI'], PHP_URL_PATH) ?? ''
);

if ($uri !== '/' && file_exists($publicPath.$uri)) {
    return false;
}

$formattedDateTime = date('D M j H:i:s Y');

$requestMethod = $_SERVER['REQUEST_METHOD'];
$remoteAddress = $_SERVER['REMOTE_ADDR'].':'.$_SERVER['REMOTE_PORT'];

file_put_contents('php://stdout', "[$formattedDateTime] $remoteAddress [$requestMethod] URI: $uri\n");

require_once $publicPath.'/index.php';
"#;

/// The app's front controller: says which port it was served on and whether the request
/// reads as HTTPS, as Laravel's `Request::isSecure()` decides it without trusted proxies.
const INDEX_PHP: &str = r"<?php
$https = ! empty($_SERVER['HTTPS']) && strtolower($_SERVER['HTTPS']) !== 'off';
echo 'served on ', getenv('SERVER_PORT'), ' over ', $https ? 'https' : 'http';
";

/// The artisan stand-in. `dev_list` is the PHP that runs for `dev:list`, with the
/// worktree's `.env` in `$env`. The queue and `pail` commands write their arguments to
/// `<command>.args` and wait.
fn artisan(dev_list: &str) -> String {
    format!(
        r#"<?php
$env = [];
foreach (file(__DIR__.'/.env', FILE_IGNORE_NEW_LINES) ?: [] as $line) {{
    if (str_contains($line, '=')) {{
        [$key, $value] = explode('=', $line, 2);
        $env[$key] = trim($value, "'\"");
    }}
}}
$command = $argv[1] ?? '';
switch ($command) {{
    case 'dev:list':
{dev_list}
        break;
    case 'queue:listen':
    case 'pail':
        file_put_contents(__DIR__.'/'.$command.'.args', implode(' ', array_slice($argv, 2))."\n", FILE_APPEND);
        sleep(600);
        break;
    default:
        echo "\n   ERROR  Command \"$command\" is not defined.\n";
        exit(1);
}}
"#
    )
}

/// A Laravel project `name` on SQLite whose artisan runs `dev_list` for `dev:list`, and
/// whose main checkout is served by Valet at `http://<name>.test`. Its `.dailies.toml`
/// names the laravel preset, gives sessions an empty database, and holds `extra` after
/// that. Returns its main checkout.
async fn laravel_project(host: &TestHost, name: &str, dev_list: &str, extra: &str) -> PathBuf {
    let config = format!("stack = \"laravel\"\n\n[database]\nmode = \"empty\"\n\n{extra}");
    laravel_project_with(host, name, dev_list, &config).await
}

/// [`laravel_project`], with `config` as its whole `.dailies.toml`.
async fn laravel_project_with(
    host: &TestHost,
    name: &str,
    dev_list: &str,
    config: &str,
) -> PathBuf {
    support::require_php();
    let repo = host.repo(name);
    write(
        &repo.join(".gitignore"),
        ".env\n/database/*.sqlite\n*.args\n",
    );
    write(&repo.join("artisan"), &artisan(dev_list));
    write(&repo.join("database/.gitignore"), "*.sqlite\n");
    write(&repo.join("public/index.php"), INDEX_PHP);
    write(&repo.join("public/css/app.css"), "body { color: teal; }\n");
    write(
        &repo.join("vendor/laravel/framework/src/Illuminate/Foundation/resources/server.php"),
        LARAVEL_SERVER_PHP,
    );
    commit_all(&repo, "a Laravel app");
    commit_config(&repo, config);
    write(
        &repo.join(".env"),
        &format!("APP_URL=http://{name}.test\nDB_CONNECTION=sqlite\n"),
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    repo
}

/// The names of `session`'s processes, sorted.
fn names(session: &SessionView) -> Vec<&str> {
    let mut names: Vec<&str> = session.processes.iter().map(|p| p.name.as_str()).collect();
    names.sort_unstable();
    names
}

fn port_of(session: &SessionView, process: &str) -> u16 {
    session
        .processes
        .iter()
        .find(|p| p.name == process)
        .unwrap_or_else(|| panic!("no process {process}: {:?}", session.processes))
        .port
}

/// The value of `key` in the env file at `path`.
fn env_value(path: &Path, key: &str) -> Option<String> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{key}=")).map(str::to_owned))
}

#[tokio::test]
async fn the_processes_come_from_artisan_dev_list_run_after_the_env_file_names_the_session() {
    let host = TestHost::start().await;
    laravel_project(
        &host,
        "shop",
        LARAVEL_13,
        "[processes]\nvite = \"exec sleep 60\"\n",
    )
    .await;

    let session = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    // `server` is listed because the session's APP_URL isn't a `.test` domain.
    assert_eq!(
        names(&session),
        ["logs", "queue", "queue-exports", "server", "vite"]
    );
    assert!(
        session.processes.iter().all(ProcessView::is_running),
        "{session:?}"
    );
    assert_eq!(session.status, Some(SessionStatus::Running));
    let server = port_of(&session, "server");
    let page = host.get("feat-x.shop.localhost").await;
    assert!(page.contains(&format!("served on {server}")), "{page}");
    let env = session.worktree.as_deref().unwrap().join(".env");
    assert_eq!(env_value(&env, "SERVER_PORT"), Some(server.to_string()));
    assert_eq!(
        env_value(&env, "APP_URL"),
        Some(format!(
            "https://feat-x.shop.localhost:{}",
            host.host.proxy_addr().port()
        ))
    );
    // Both queue processes append their arguments to this file, in whichever order they
    // start.
    let queues = support::wait_for_file_until(
        &session
            .worktree
            .as_deref()
            .unwrap()
            .join("queue:listen.args"),
        |text| text.lines().count() == 2,
    )
    .await;
    let mut queues: Vec<&str> = queues.lines().collect();
    queues.sort_unstable();
    assert_eq!(
        queues,
        [
            "--queue=default --tries=1 --timeout=0",
            "--queue=exports --tries=1 --timeout=0"
        ]
    );
}

#[tokio::test]
async fn a_project_that_names_only_the_laravel_preset_runs_its_sessions_on_a_cloned_database() {
    let host = TestHost::start().await;
    // What Add project writes for a Laravel folder; `vite` stands in for `npm run dev`.
    let repo = laravel_project_with(
        &host,
        "bare",
        LARAVEL_13,
        "stack = \"laravel\"\n\n[processes]\nvite = \"exec sleep 60\"\n",
    )
    .await;
    rusqlite::Connection::open(repo.join("database/database.sqlite"))
        .and_then(|db| db.execute_batch("CREATE TABLE products (name TEXT)"))
        .unwrap();

    let session = host
        .core()
        .create_session("bare", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(session.status, Some(SessionStatus::Running), "{session:?}");
    let worktree = session.worktree.as_deref().unwrap();
    let file = worktree.join("database/database.sqlite");
    assert_eq!(
        env_value(&worktree.join(".env"), "DB_DATABASE"),
        Some(file.display().to_string())
    );
    let tables: String = rusqlite::Connection::open(&file)
        .and_then(|db| {
            db.query_row("SELECT group_concat(name) FROM sqlite_schema", [], |row| {
                row.get(0)
            })
        })
        .unwrap();
    assert_eq!(tables, "products");
}

#[tokio::test]
async fn a_laravel_session_starts_from_the_main_checkouts_env_file_without_a_copy_table() {
    let host = TestHost::start().await;
    let repo = laravel_project(
        &host,
        "plain",
        LARAVEL_13,
        "[processes]\nvite = \"exec sleep 60\"\n",
    )
    .await;
    write(
        &repo.join(".env"),
        "APP_NAME=plain\nAPP_URL=http://plain.test\nDB_CONNECTION=sqlite\n",
    );

    let session = host
        .core()
        .create_session("plain", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let env = session.worktree.as_deref().unwrap().join(".env");
    assert!(!support::is_symlink(&env), "{} is a symlink", env.display());
    assert_eq!(env_value(&env, "APP_NAME"), Some("plain".to_owned()));
    assert_eq!(
        env_value(&repo.join(".env"), "APP_URL"),
        Some("http://plain.test".to_owned())
    );
    assert_eq!(session.status, Some(SessionStatus::Running));
}

#[tokio::test]
async fn without_artisan_dev_the_laravel_presets_fallback_processes_run() {
    let host = TestHost::start().await;
    laravel_project(
        &host,
        "older",
        LARAVEL_12,
        "[processes]\nvite = \"echo vite ran > vite.args; exec sleep 60\"\n",
    )
    .await;

    let session = host
        .core()
        .create_session("older", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(names(&session), ["queue", "server", "vite"]);
    let page = host.get("feat-x.older.localhost").await;
    assert!(page.contains("served on"), "{page}");
    let queue = support::wait_for_file(
        &session
            .worktree
            .as_deref()
            .unwrap()
            .join("queue:listen.args"),
    )
    .await;
    assert_eq!(queue.trim(), "--tries=1");
    let vite =
        support::wait_for_file(&session.worktree.as_deref().unwrap().join("vite.args")).await;
    assert_eq!(vite.trim(), "vite ran");
}

#[tokio::test]
async fn the_laravel_server_tells_the_app_its_requests_are_https_and_serves_static_files() {
    let host = TestHost::start().await;
    laravel_project(
        &host,
        "secure",
        LARAVEL_13,
        "[processes]\nvite = \"exec sleep 60\"\n",
    )
    .await;
    let session = host
        .core()
        .create_session("secure", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let page = host.get("feat-x.secure.localhost").await;
    let css = host
        .get_path("feat-x.secure.localhost", "/css/app.css")
        .await;

    let server = port_of(&session, "server");
    assert!(
        page.contains(&format!("served on {server} over https")),
        "{page}"
    );
    let css = css.to_ascii_lowercase();
    assert!(css.contains("content-type: text/css"), "{css}");
    assert!(css.ends_with("body { color: teal; }\n"), "{css}");
}

#[tokio::test]
async fn a_dev_list_that_fails_fails_setup_with_its_output_instead_of_falling_back() {
    let host = TestHost::start().await;
    laravel_project(
        &host,
        "broken",
        r#"echo "\n   Error \n\n  Class \"App\\Exports\\Missing\" not found\n"; exit(1);"#,
        "",
    )
    .await;

    let error = host
        .core()
        .create_session("broken", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(
        error
            .message
            .contains("could not list the processes with `php artisan dev:list --json`"),
        "{error}"
    );
    assert!(error.message.contains("not found"), "{error}");
    let [session] = host.core().sessions().await.unwrap().try_into().unwrap();
    assert_eq!(session.status, Some(SessionStatus::Failed));
    assert_eq!(session.processes, Vec::new());
}

#[tokio::test]
async fn a_process_dev_list_names_in_a_way_dailies_cannot_use_fails_setup_naming_it() {
    let host = TestHost::start().await;
    laravel_project(
        &host,
        "bad-name",
        "echo json_encode([['name' => 'Queue High', 'command' => 'php artisan queue:listen']]);",
        "",
    )
    .await;

    let error = host
        .core()
        .create_session("bad-name", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert!(error.message.contains("`Queue High`"), "{error}");
}

#[tokio::test]
async fn each_process_gets_its_port_as_port_and_the_routed_one_also_as_server_port() {
    let host = TestHost::start().await;
    let repo = host.repo("own-ports");
    support::add_php_app(&repo, "");
    commit_config(
        &repo,
        "[processes]\n\
         web = \"echo \\\"$PORT $SERVER_PORT\\\" > web.txt; exec php -S 127.0.0.1:$PORT -t public\"\n\
         worker = \"echo \\\"$PORT ${SERVER_PORT:-none}\\\" > worker.txt; exec sleep 60\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("own-ports", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let (web, worker) = (port_of(&session, "web"), port_of(&session, "worker"));
    let web_seen =
        support::wait_for_file(&session.worktree.as_deref().unwrap().join("web.txt")).await;
    let worker_seen =
        support::wait_for_file(&session.worktree.as_deref().unwrap().join("worker.txt")).await;
    assert_eq!(web_seen.trim(), format!("{web} {web}"));
    assert_eq!(worker_seen.trim(), format!("{worker} none"));
}

/// The next event `pick` returns something for, waiting up to ten seconds.
async fn next_event<T>(events: &mut Events, pick: impl Fn(EventView) -> Option<T>) -> T {
    let wait = async {
        loop {
            let event = events.next().await.expect("the event stream ended");
            if let Some(picked) = pick(event) {
                return picked;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .expect("no such event within ten seconds")
}

/// A project `name` whose only process, `worker`, runs `command`.
async fn worker_project(host: &TestHost, name: &str, command: &str) {
    let repo = host.repo(name);
    commit_config(&repo, &format!("[processes]\nworker = \"{command}\"\n"));
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_process_killed_from_outside_starts_again_and_both_are_events() {
    let host = TestHost::start().await;
    worker_project(&host, "killed", "exec sleep 60").await;
    let session = host
        .core()
        .create_session("killed", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let mut events = host.core().subscribe();
    let first = pid_of(&session, "worker");

    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(first),
        nix::sys::signal::Signal::SIGKILL,
    )
    .unwrap();

    let crashed = next_event(&mut events, |event| match event {
        EventView::ProcessCrashed {
            session,
            process,
            status,
            crashes,
            restart_in_ms,
        } => Some((session, process, status, crashes, restart_in_ms)),
        _ => None,
    })
    .await;
    assert_eq!(crashed.0, "killed/feat-x");
    assert_eq!(crashed.1, "worker");
    assert!(crashed.2.contains("signal: 9"), "{}", crashed.2);
    assert_eq!((crashed.3, crashed.4), (1, 250));
    let restarted = next_event(&mut events, |event| match event {
        EventView::ProcessStarted { process, pid, .. } if process == "worker" => Some(pid),
        _ => None,
    })
    .await;
    let session = host.core().session("killed/feat-x").await.unwrap();
    assert_eq!(
        pid_of(&session, "worker"),
        i32::try_from(restarted).unwrap()
    );
    assert_ne!(pid_of(&session, "worker"), first);
    assert!(session.processes[0].is_running());
    assert!(!support::process_exists(first));
}

#[tokio::test]
async fn a_process_that_keeps_crashing_waits_twice_as_long_before_each_restart() {
    let host = TestHost::start().await;
    let mut events = host.core().subscribe();
    worker_project(&host, "crashing", "echo starting; exit 1").await;

    host.core()
        .create_session("crashing", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let mut waits = Vec::new();
    for _ in 0..3 {
        waits.push(
            next_event(&mut events, |event| match event {
                EventView::ProcessCrashed {
                    status,
                    crashes,
                    restart_in_ms,
                    ..
                } => Some((status, crashes, restart_in_ms)),
                _ => None,
            })
            .await,
        );
    }
    let status = "exit status: 1".to_owned();
    assert_eq!(
        waits,
        [
            (status.clone(), 1, 250),
            (status.clone(), 2, 500),
            (status, 3, 1_000)
        ]
    );
}

#[tokio::test]
async fn a_crashing_process_makes_the_session_crashing_with_its_last_line_as_the_problem() {
    let host = TestHost::start().await;
    let mut events = host.core().subscribe();
    worker_project(&host, "flaky", "echo boom; exit 1").await;

    host.core()
        .create_session("flaky", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    next_event(&mut events, |event| {
        matches!(event, EventView::ProcessCrashed { .. }).then_some(())
    })
    .await;

    let session = host.core().session("flaky/feat-x").await.unwrap();
    assert_eq!(session.status, Some(SessionStatus::Crashing));
    assert_eq!(
        session.problem.as_deref(),
        Some("worker crashed (exit status: 1); it starts again on its own\n  boom")
    );
}

#[tokio::test]
async fn a_process_whose_command_is_not_found_is_given_up_on_until_it_is_restarted() {
    let host = TestHost::start().await;
    let mut events = host.core().subscribe();
    worker_project(&host, "missing", "./run.sh").await;

    let session = host
        .core()
        .create_session("missing", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let gave_up = next_event(&mut events, |event| match event {
        EventView::ProcessGaveUp {
            process, status, ..
        } => Some((process, status)),
        _ => None,
    })
    .await;

    assert_eq!(
        gave_up,
        ("worker".to_owned(), "exit status: 127".to_owned())
    );
    let restarted = tokio::time::timeout(
        Duration::from_secs(1),
        next_event(&mut events, |event| {
            matches!(event, EventView::ProcessStarted { .. }).then_some(())
        }),
    )
    .await;
    assert!(restarted.is_err(), "it started again on its own");
    let down = host.core().session("missing/feat-x").await.unwrap();
    assert_eq!(down.status, Some(SessionStatus::Crashing));
    let problem = down.problem.unwrap();
    assert!(
        problem.starts_with(
            "worker crashed (exit status: 127); its command wasn't found, so it stays down \
             until it is restarted\n  "
        ),
        "{problem}"
    );
    assert!(problem.contains("run.sh"), "{problem}");
    assert!(!down.processes[0].is_running());
    let logs = host
        .core()
        .logs("missing/feat-x", Some("worker"), None)
        .await
        .unwrap();
    assert!(
        logs.lines.iter().any(|line| line
            .text
            .contains("dailies session restart missing/feat-x worker")),
        "{logs:?}"
    );

    let script = session.worktree.as_deref().unwrap().join("run.sh");
    write(&script, "#!/bin/sh\nexec sleep 60\n");
    fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let back = host
        .core()
        .restart("missing/feat-x", Some("worker"))
        .await
        .unwrap();

    assert_eq!(back.status, Some(SessionStatus::Running));
    assert_eq!(back.problem, None);
    assert!(back.processes[0].is_running());
}

/// The processes `pid` started, and the ones they started, from `ps`.
fn descendants(pid: i32) -> Vec<i32> {
    let output = std::process::Command::new("ps")
        .args(["-A", "-o", "pid=,ppid="])
        .output()
        .unwrap();
    let pairs: Vec<(i32, i32)> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace().map(|n| n.parse().ok());
            Some((numbers.next()??, numbers.next()??))
        })
        .collect();
    let mut found = Vec::new();
    let mut parents = vec![pid];
    while let Some(parent) = parents.pop() {
        for (child, _) in pairs.iter().filter(|(_, ppid)| *ppid == parent) {
            found.push(*child);
            parents.push(*child);
        }
    }
    found
}

/// The pids of the processes of `session` named `names` and everything they started, once
/// each of them has started `count` descendants of its own.
async fn process_tree(session: &SessionView, names: &[&str], count: usize) -> Vec<i32> {
    for _ in 0..200 {
        let tree: Vec<(i32, Vec<i32>)> = session
            .processes
            .iter()
            .filter(|process| names.contains(&process.name.as_str()))
            .map(|process| {
                let pid = i32::try_from(process.pid.unwrap()).unwrap();
                (pid, descendants(pid))
            })
            .collect();
        if tree.iter().all(|(_, below)| below.len() >= count) {
            return tree
                .into_iter()
                .flat_map(|(pid, below)| std::iter::once(pid).chain(below))
                .collect();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the processes never started their children");
}

/// Waits up to five seconds for every one of `pids` to be gone, and names those that
/// aren't.
async fn assert_all_gone(pids: &[i32]) {
    for _ in 0..100 {
        if !pids.iter().any(|pid| support::process_exists(*pid)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let left: Vec<i32> = pids
        .iter()
        .copied()
        .filter(|pid| support::process_exists(*pid))
        .collect();
    panic!("these processes are still running: {left:?}");
}

/// Two processes that each start a shell that starts a `sleep`, and a `sleep` of their own.
const TREE: &str = "[processes]\n\
    one = \"sh -c 'sleep 60 & wait' & sleep 60 & wait\"\n\
    two = \"sh -c 'sleep 60 & wait' & sleep 60 & wait\"\n";

#[tokio::test]
async fn cutting_a_session_leaves_none_of_its_processes_or_their_children_running() {
    let host = TestHost::start().await;
    let repo = host.repo("tree-cut");
    commit_config(&repo, TREE);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("tree-cut", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let tree = process_tree(&session, &["one", "two"], 3).await;

    host.core()
        .cut_session("tree-cut/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert_all_gone(&tree).await;
}

#[tokio::test]
async fn stopping_the_host_leaves_none_of_its_processes_or_their_children_running() {
    let host = TestHost::start().await;
    let repo = host.repo("tree-host");
    commit_config(&repo, TREE);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("tree-host", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let tree = process_tree(&session, &["one", "two"], 3).await;

    host.host.shutdown().await;

    assert_all_gone(&tree).await;
}

#[tokio::test]
async fn restarting_a_process_starts_it_again_on_its_port_and_ends_what_its_last_run_started() {
    let host = TestHost::start().await;
    let repo = host.repo("restart-one");
    commit_config(
        &repo,
        "[processes]\n\
         one = \"echo $PORT >> one.txt; sh -c 'sleep 60 & wait' & sleep 60 & wait\"\n\
         two = \"exec sleep 60\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("restart-one", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let before = process_tree(&session, &["one"], 3).await;
    let one = pid_of(&session, "one");
    let two = pid_of(&session, "two");

    let restarted = host
        .core()
        .restart("restart-one/feat-x", Some("one"))
        .await
        .unwrap();

    assert_ne!(pid_of(&restarted, "one"), one);
    assert_eq!(pid_of(&restarted, "two"), two, "only `one` restarts");
    assert_all_gone(&before).await;
    let port = port_of(&session, "one");
    for _ in 0..100 {
        let runs =
            fs::read_to_string(session.worktree.as_deref().unwrap().join("one.txt")).unwrap();
        if runs.lines().count() == 2 {
            assert_eq!(runs, format!("{port}\n{port}\n"));
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the restarted process never ran");
}

#[tokio::test]
async fn restarting_a_session_restarts_every_process() {
    let host = TestHost::start().await;
    let repo = host.repo("restart-all");
    commit_config(&repo, TREE);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("restart-all", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let restarted = host
        .core()
        .restart("restart-all/feat-x", None)
        .await
        .unwrap();

    for name in ["one", "two"] {
        assert_ne!(pid_of(&restarted, name), pid_of(&session, name), "{name}");
    }
}

#[tokio::test]
async fn restarting_a_process_the_session_does_not_have_is_refused() {
    let host = TestHost::start().await;
    worker_project(&host, "restart-none", "exec sleep 60").await;
    host.core()
        .create_session("restart-none", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let error = host
        .core()
        .restart("restart-none/feat-x", Some("web"))
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::NotFound);
    assert!(error.message.contains("has no process web"), "{error}");
}

#[tokio::test]
async fn the_logs_hold_each_processs_output_and_dailies_notes_in_the_order_they_came() {
    let host = TestHost::start().await;
    let repo = host.repo("logs");
    commit_config(
        &repo,
        "[processes]\n\
         worker = \"echo one; echo two >&2; exec sleep 60\"\n\
         crasher = \"echo crashing; sleep 0.2; exit 4\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let mut events = host.core().subscribe();
    host.core()
        .create_session("logs", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    next_event(&mut events, |event| {
        matches!(event, EventView::ProcessCrashed { .. }).then_some(())
    })
    .await;
    // The worker wrote its lines long before the crasher crashed.

    let worker = host
        .core()
        .logs("logs/feat-x", Some("worker"), None)
        .await
        .unwrap();
    let crasher = host
        .core()
        .logs("logs/feat-x", Some("crasher"), None)
        .await
        .unwrap();
    let all = host.core().logs("logs/feat-x", None, None).await.unwrap();

    let texts = |view: &dailies_core::view_models::LogsView| -> Vec<String> {
        view.lines.iter().map(|line| line.text.clone()).collect()
    };
    let mut worker_lines = texts(&worker);
    worker_lines.sort();
    assert_eq!(worker_lines, ["one", "two"]);
    let crasher_lines = texts(&crasher);
    assert_eq!(crasher_lines[0], "crashing");
    assert_eq!(
        crasher_lines[1],
        "crashed (exit status: 4); starting again in 250ms"
    );
    assert_eq!(
        crasher.lines[1].source,
        dailies_core::view_models::LogSource::Dailies
    );
    let numbers: Vec<u64> = all.lines.iter().map(|line| line.number).collect();
    assert!(numbers.is_sorted(), "{numbers:?}");
    assert!(all.lines.len() >= 4, "{:?}", all.lines);

    let later = host
        .core()
        .logs("logs/feat-x", None, Some(all.next))
        .await
        .unwrap();
    assert!(
        later.lines.iter().all(|line| line.number > all.next),
        "{:?}",
        later.lines
    );
}

#[tokio::test]
async fn the_logs_of_a_process_the_session_does_not_have_are_refused() {
    let host = TestHost::start().await;
    worker_project(&host, "logs-none", "exec sleep 60").await;
    host.core()
        .create_session("logs-none", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let error = host
        .core()
        .logs("logs-none/feat-x", Some("web"), None)
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::NotFound);
}

#[tokio::test]
async fn the_environment_view_names_the_stack_preset_and_the_process_source() {
    let host = TestHost::start().await;
    laravel_project(&host, "shop", LARAVEL_13, "").await;
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let view = host.core().environment("shop/feat-x").await.unwrap();

    assert_eq!(view.preset.as_deref(), Some("laravel"));
    assert_eq!(view.process_source.as_deref(), Some("php artisan dev"));
    assert_eq!(view.routed_process.as_deref(), Some("server"));
    let order: Vec<&str> = view
        .processes
        .iter()
        .map(|process| process.name.as_str())
        .collect();
    assert_eq!(order, ["server", "queue", "queue-exports", "logs", "vite"]);
    assert!(
        view.setup_steps
            .iter()
            .any(|step| step.label == "Listed the processes"
                && step.detail == "server, queue, queue-exports, logs, vite from php artisan dev"),
        "{:?}",
        view.setup_steps
    );
}
