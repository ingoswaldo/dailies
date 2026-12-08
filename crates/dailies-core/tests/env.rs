//! A worktree session's env file (EN-4, ADR-0005): rewritten with the `[env.set]` values
//! during setup, while the main checkout's env file is never written. And the `DAILIES_*`
//! variables every process of the session gets.

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

use dailies_core::api::{ErrorKind, ProjectChoices, SessionChoices};
use support::{TestHost, is_symlink, project, write};

/// The URL of the session `feat-x` of `project`.
fn session_url(host: &TestHost, project: &str) -> String {
    let port = host.host.proxy_addr().port();
    format!("https://feat-x.{project}.localhost:{port}")
}

/// Writes `text` to the main checkout's env file at `path`, dated a day ago, so that any
/// later write shows in its modification time.
fn write_main_env(path: &Path, text: &str) -> SystemTime {
    write(path, text);
    let day_ago = SystemTime::now() - Duration::from_hours(24);
    fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(day_ago))
        .expect("back-date the env file");
    modified(path)
}

fn modified(path: &Path) -> SystemTime {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .expect("read the modification time")
}

/// Asserts that the main checkout's env file at `path` still holds `text` and was not
/// written since `when`.
fn assert_untouched(path: &Path, text: &str, when: SystemTime) {
    let now = fs::read_to_string(path).expect("read the main checkout's env file");
    assert_eq!(now, text, "the main checkout's env file changed");
    assert_eq!(
        modified(path),
        when,
        "the main checkout's env file was written"
    );
}

#[tokio::test]
async fn the_worktrees_env_file_gets_the_sessions_values_and_keeps_its_other_lines() {
    let host = TestHost::start().await;
    let repo = project(
        &host,
        "rewrite",
        &[".env"],
        "[copy]\nfiles = [\".env\"]\n\n[env.set]\nAPP_URL = \"{{url}}\"\n\
         SESSION_DOMAIN = \"{{domain}}\"\nAPP_NAME = \"{{session}} on {{branch}}\"\n",
    )
    .await;
    let main_text = "# Shop\nAPP_NAME=shop\nAPP_URL=http://localhost\nSESSION_DOMAIN=null\n\
                     APP_DEBUG=true\n";
    let main_env = repo.join(".env");
    let modified = write_main_env(&main_env, main_text);
    fs::set_permissions(&main_env, fs::Permissions::from_mode(0o640)).unwrap();

    let session = host
        .core()
        .create_session("rewrite", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let env = session.worktree.as_deref().unwrap().join(".env");
    assert_eq!(
        fs::read_to_string(&env).unwrap(),
        format!(
            "# Shop\nAPP_NAME='feat-x on feat-x'\nAPP_URL={}\n\
             SESSION_DOMAIN=feat-x.rewrite.localhost\nAPP_DEBUG=true\n",
            session_url(&host, "rewrite")
        )
    );
    let mode = fs::metadata(&env).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o640, "the rewrite changed the file's permissions");
    assert_untouched(&main_env, main_text, modified);
}

#[tokio::test]
async fn a_linked_env_file_becomes_a_rewritten_copy_and_the_main_checkouts_is_never_written() {
    let host = TestHost::start().await;
    let repo = project(
        &host,
        "linked",
        &[".env"],
        "[copy]\nlink = [\".env\"]\n\n[env.set]\nAPP_URL = \"{{url}}\"\n",
    )
    .await;
    let main_text = "APP_NAME=shop\nAPP_URL=http://localhost\n";
    let main_env = repo.join(".env");
    let modified = write_main_env(&main_env, main_text);

    let session = host
        .core()
        .create_session("linked", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_untouched(&main_env, main_text, modified);
    let env = session.worktree.as_deref().unwrap().join(".env");
    assert!(!is_symlink(&env), "{} is still a symlink", env.display());
    assert_eq!(
        fs::read_to_string(&env).unwrap(),
        format!("APP_NAME=shop\nAPP_URL={}\n", session_url(&host, "linked"))
    );
}

#[tokio::test]
async fn a_value_with_no_value_for_its_placeholder_fails_setup_and_leaves_the_env_file_as_it_was() {
    let host = TestHost::start().await;
    // The session has no `web` process, so no port for it.
    let repo = project(
        &host,
        "no-web",
        &[".env"],
        "[copy]\nfiles = [\".env\"]\n\n[env.set]\nAPP_URL = \"{{url}}\"\n\
         WEB_PORT = \"{{ports.web}}\"\n\n[processes]\nworker = \"exec sleep 60\"\n",
    )
    .await;
    write(
        &repo.join(".env"),
        "APP_URL=http://localhost\nWEB_PORT=8000\n",
    );

    let error = host
        .core()
        .create_session("no-web", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(error.message.contains("WEB_PORT"), "{error}");
    assert!(error.message.contains("{{ports.web}}"), "{error}");
    let worktree = host.home().join("worktrees/no-web/feat-x");
    assert_eq!(
        fs::read_to_string(worktree.join(".env")).unwrap(),
        "APP_URL=http://localhost\nWEB_PORT=8000\n"
    );
}

#[tokio::test]
async fn a_value_naming_the_session_database_without_a_database_mode_fails_setup_before_copying() {
    let host = TestHost::start().await;
    let repo = project(
        &host,
        "no-database",
        &[".env"],
        "[copy]\nfiles = [\".env\"]\n\n[env.set]\nDB_DATABASE = \"{{database}}\"\n",
    )
    .await;
    write(&repo.join(".env"), "DB_DATABASE=shop\n");

    let error = host
        .core()
        .create_session("no-database", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(error.message.contains("DB_DATABASE"), "{error}");
    assert!(error.message.contains("no [database] mode"), "{error}");
    let worktree = host.home().join("worktrees/no-database/feat-x");
    assert!(!worktree.join(".env").exists(), "setup copied .env first");
}

#[tokio::test]
async fn an_env_file_whose_folder_leads_out_of_the_worktree_is_refused_and_left_alone() {
    let host = TestHost::start().await;
    let outside = host.dir.path().join("outside");
    let outside_text = "APP_URL=http://localhost\n";
    write(&outside.join(".env"), outside_text);
    let repo = host.repo("escape");
    std::os::unix::fs::symlink(&outside, repo.join("config")).unwrap();
    support::commit_config(
        &repo,
        "[env]\nfile = \"config/.env\"\n\n[env.set]\nAPP_URL = \"{{url}}\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let error = host
        .core()
        .create_session("escape", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(error.message.contains("config/.env"), "{error}");
    assert!(
        error.message.contains("leads out of the worktree"),
        "{error}"
    );
    assert_eq!(
        fs::read_to_string(outside.join(".env")).unwrap(),
        outside_text
    );
    assert_eq!(
        fs::read_dir(&outside).unwrap().count(),
        1,
        "a file was left outside"
    );
}

#[tokio::test]
async fn a_worktree_without_an_env_file_gets_one_with_the_values() {
    let host = TestHost::start().await;
    project(
        &host,
        "no-env",
        &[],
        "[env]\nfile = \"config/app.env\"\n\n[env.set]\nAPP_URL = \"{{url}}\"\n",
    )
    .await;

    let session = host
        .core()
        .create_session("no-env", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(
        fs::read_to_string(session.worktree.as_deref().unwrap().join("config/app.env")).unwrap(),
        format!("APP_URL={}\n", session_url(&host, "no-env"))
    );
}

#[tokio::test]
async fn without_env_values_no_env_file_is_made() {
    let host = TestHost::start().await;
    project(&host, "nothing-set", &[], "").await;

    let session = host
        .core()
        .create_session("nothing-set", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert!(!session.worktree.as_deref().unwrap().join(".env").exists());
}

#[tokio::test]
async fn every_process_gets_the_sessions_url_slug_and_every_processs_port() {
    let host = TestHost::start().await;
    // The listing can take several writes (a CI runner has many variables), and the test
    // reads the file as soon as it isn't empty, so it is renamed into place once whole.
    project(
        &host,
        "variables",
        &[],
        "[processes]\nqueue-high = \"env > variables.tmp && mv variables.tmp variables.txt; \
         exec sleep 60\"\nworker = \"exec sleep 60\"\n",
    )
    .await;

    let session = host
        .core()
        .create_session("variables", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let text =
        support::wait_for_file(&session.worktree.as_deref().unwrap().join("variables.txt")).await;
    let variables: BTreeMap<&str, &str> = text
        .lines()
        .filter_map(|line| line.split_once('='))
        .collect();
    let port = |name: &str| {
        let process = session
            .processes
            .iter()
            .find(|process| process.name == name);
        process.unwrap().port.to_string()
    };
    let url = session_url(&host, "variables");
    for (key, value) in [
        ("DAILIES_URL", url.as_str()),
        ("DAILIES_SESSION", "feat-x"),
        ("DAILIES_PORT_QUEUE_HIGH", &port("queue-high")),
        ("DAILIES_PORT_WORKER", &port("worker")),
    ] {
        assert_eq!(variables.get(key), Some(&value), "{key} in:\n{text}");
    }
    assert_eq!(
        variables.get("DAILIES_DATABASE"),
        None,
        "the session has no database yet"
    );
}
