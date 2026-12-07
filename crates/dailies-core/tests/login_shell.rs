//! The host run with the user's login-shell environment (#64): the macOS app,
//! opened from Finder, gets launchd's minimal `PATH`, so it reads the variables its login
//! shell sets and starts every program with them. The shells here are stand-ins: scripts
//! that set a few variables, then run the command they are given with `/bin/sh`.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use dailies_core::api::{NewAgent, ProjectChoices, SessionChoices};
use dailies_core::view_models::{PromptArgumentView, ResumeArgumentView};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dailies_core::DailiesHome;
use dailies_core::host::{Host, HostOptions, LoginShell};
use support::{TestHost, commit_config, wait_for_file};
use tempfile::TempDir;

/// Writes an executable script `name` holding `body` to `folder`, and returns its path.
fn script(folder: &Path, name: &str, body: &str) -> PathBuf {
    fs::create_dir_all(folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// A login shell that runs its profile, `profile`, then the command it is given. It
/// refuses to run unless asked as a login shell (`-l -c <command>`).
fn login_shell(dir: &Path, profile: &str) -> PathBuf {
    script(
        dir,
        "login-shell",
        &format!(
            "[ \"$1\" = -l ] && [ \"$2\" = -c ] || exit 64\n{profile}\nshift\nexec /bin/sh \"$@\"\n"
        ),
    )
}

/// A folder holding a stand-in `claude`, so the built-in Claude Code agent is detected
/// wherever this folder is on the host's `PATH`.
fn claude_folder(dir: &Path) -> PathBuf {
    let bin = dir.join("shell-bin");
    script(&bin, "claude", "exit 0\n");
    bin.canonicalize().unwrap()
}

/// Where the host found the built-in Claude Code agent's command, if it did.
async fn claude_found(host: &Host) -> Option<PathBuf> {
    host.core()
        .agents()
        .await
        .unwrap()
        .into_iter()
        .find(|agent| agent.key == "claude-code")
        .unwrap()
        .found
}

/// How to run a host on `home`, with every port picked free, and `login_shell`.
fn options(home: Option<DailiesHome>, login_shell: Option<LoginShell>) -> HostOptions {
    HostOptions {
        home,
        proxy_port: Some(0),
        http_port: 0,
        login_shell,
        clean_urls: dailies_core::clean_urls::CleanUrlsOptions {
            https_port: 0,
            resolver_port: Some(0),
            home_pointer: std::env::temp_dir().join("dailies-test-clean-urls-home"),
            ..dailies_core::clean_urls::CleanUrlsOptions::system()
        },
    }
}

#[tokio::test]
async fn the_host_uses_the_path_and_dailies_home_its_login_shell_sets() {
    let dir = TempDir::new().unwrap();
    let bin = claude_folder(dir.path());
    let home = dir.path().join("shell-home");
    let shell = login_shell(
        dir.path(),
        &format!(
            "echo 'welcome back'\nexport PATH='{}':\"$PATH\"\nexport DAILIES_HOME='{}'",
            bin.display(),
            home.display()
        ),
    );

    let host = Host::start(options(None, Some(LoginShell::new(shell))))
        .await
        .unwrap();

    assert_eq!(host.home().root(), home.canonicalize().unwrap());
    assert!(home.join("host.lock").exists());
    assert_eq!(claude_found(&host).await, Some(bin.join("claude")));
    host.shutdown().await;
}

/// Where the variables the tests run with, which the host inherits, have `claude`, if
/// they do: on their `PATH`, or in the folders agent installers use under their `HOME`.
fn inherited_claude() -> Option<PathBuf> {
    let fallback = std::env::var_os("HOME")
        .map(|home| dailies_agents::detect::installer_folders(Path::new(&home)))
        .unwrap_or_default();
    dailies_agents::detect::find_agent(
        "claude",
        &std::env::var_os("PATH").unwrap_or_default(),
        &fallback,
    )
}

/// Starts a host on a home of its own with a login shell whose profile puts the stand-in
/// `claude` on its `PATH`, then runs `fails`. Returns where the host found `claude`, where
/// the shell's `PATH` has it, and how long the host took to start.
async fn start_with_failing_shell(
    fails: &str,
    timeout: Duration,
) -> (Option<PathBuf>, PathBuf, Duration) {
    let dir = TempDir::new().unwrap();
    let bin = claude_folder(dir.path());
    let shell = login_shell(
        dir.path(),
        &format!("export PATH='{}':\"$PATH\"\n{fails}", bin.display()),
    );
    let home = DailiesHome::new(dir.path().join("home"));
    let shell = LoginShell::new(shell).with_timeout(timeout);
    let started = Instant::now();

    let host = Host::start(options(Some(home), Some(shell))).await.unwrap();

    let took = started.elapsed();
    let found = claude_found(&host).await;
    host.shutdown().await;
    (found, bin.join("claude"), took)
}

#[tokio::test]
async fn a_failing_login_shell_leaves_the_host_its_inherited_environment() {
    let (found, shell_claude, _) = start_with_failing_shell("exit 3", Duration::from_secs(5)).await;

    assert_ne!(found, Some(shell_claude));
    assert_eq!(found, inherited_claude());
}

#[tokio::test]
async fn a_login_shell_that_does_not_answer_in_time_leaves_the_inherited_environment() {
    let (found, shell_claude, took) =
        start_with_failing_shell("sleep 30", Duration::from_millis(500)).await;

    assert_ne!(found, Some(shell_claude));
    assert_eq!(found, inherited_claude());
    assert!(
        took < Duration::from_secs(10),
        "the host took {took:?} to start"
    );
}

#[tokio::test]
async fn environment_processes_run_with_the_login_shells_variables() {
    let dir = TempDir::new().unwrap();
    let bin = claude_folder(dir.path());
    let shell = login_shell(
        dir.path(),
        &format!(
            "echo 'welcome back'\nexport PATH='{}':\"$PATH\"\nexport NOTE='first line\nsecond line'",
            bin.display()
        ),
    );
    let home = DailiesHome::new(dir.path().join("home"));
    let host = Host::start(options(Some(home), Some(LoginShell::new(shell))))
        .await
        .unwrap();
    let host = TestHost { host, dir };
    let repo = host.repo("shop");
    commit_config(
        &repo,
        "[processes]\nworker = \"printf '%s' \\\"$PATH\\\" > path.txt; printf '%s' \\\"$NOTE\\\" > note.txt; exec sleep 60\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let path = wait_for_file(&session.worktree.as_deref().unwrap().join("path.txt")).await;
    assert!(
        path.starts_with(&format!("{}:", bin.display())),
        "the process's PATH is {path}"
    );
    let note = wait_for_file(&session.worktree.as_deref().unwrap().join("note.txt")).await;
    assert_eq!(note, "first line\nsecond line");
    host.host.shutdown().await;
}

/// A host whose login shell sets `HOME` to `<dir>/user-home` and a `PATH` that has none of
/// the folders agent installers use, the way an app opened from the desktop sees them when
/// the installer added its folder to `PATH` only in a startup file the shell doesn't read.
async fn host_with_home(dir: TempDir) -> (TestHost, PathBuf) {
    let user_home = dir.path().join("user-home");
    fs::create_dir_all(&user_home).unwrap();
    let user_home = user_home.canonicalize().unwrap();
    let shell = login_shell(
        dir.path(),
        &format!(
            "export HOME='{}'\nexport PATH=/usr/bin:/bin",
            user_home.display()
        ),
    );
    let home = DailiesHome::new(dir.path().join("home"));
    let host = Host::start(options(Some(home), Some(LoginShell::new(shell))))
        .await
        .unwrap();
    (TestHost { host, dir }, user_home)
}

#[tokio::test]
async fn an_agent_in_its_installers_folder_off_path_is_detected_and_runs_from_there() {
    let (host, user_home) = host_with_home(TempDir::new().unwrap()).await;
    let opencode = script(
        &user_home.join(".opencode/bin"),
        "opencode",
        "printf '%s' \"$0\" > ran-as.txt\nexec sleep 60\n",
    );
    let repo = host.repo("shop");
    commit_config(&repo, "[processes]\nworker = \"exec sleep 60\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let found = host
        .core()
        .agents()
        .await
        .unwrap()
        .into_iter()
        .find(|agent| agent.key == "opencode")
        .unwrap()
        .found;
    let session = host
        .core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("opencode", None),
        )
        .await
        .unwrap();

    assert_eq!(found, Some(opencode.clone()));
    let ran_as = wait_for_file(&session.worktree.as_deref().unwrap().join("ran-as.txt")).await;
    assert_eq!(ran_as, opencode.display().to_string());
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_custom_agent_with_a_bare_name_in_an_installers_folder_is_detected() {
    let (host, user_home) = host_with_home(TempDir::new().unwrap()).await;
    let aider = script(&user_home.join(".local/bin"), "aider", "exit 0\n");

    let added = host
        .core()
        .add_agent(NewAgent {
            name: "Aider".to_owned(),
            command: "aider".to_owned(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::Positional,
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();

    assert_eq!(added.found, Some(aider));
    host.host.shutdown().await;
}
