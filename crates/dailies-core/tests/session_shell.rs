//! A session's session shell (TN-1): the user's `$SHELL` as a login shell in the session's
//! checkout, with a worktree session's `DAILIES_*` variables, in a terminal like the
//! agent's. Only its own calls start it; Stop, Cut, End and the host's shutdown end it.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dailies_core::DailiesHome;
use dailies_core::api::{
    BeforeDelete, ErrorKind, Events, NewAgent, ProjectChoices, SessionChoices, Terminal,
    TerminalKind,
};
use dailies_core::client::ControlClient;
use dailies_core::host::{Host, LoginShell};
use dailies_core::view_models::{
    EventView, PromptArgumentView, ResumeArgumentView, SessionStatus, TerminalOutputView,
    TerminalRunView,
};
use support::{TestHost, commit_config, project, write};

/// The fake shell: prints its arguments, its folder and its variables, then answers each
/// line of input: `size` prints the terminal's size, `child` starts a `sleep` in the
/// background and prints its id, `job` starts one as a `nohup` job of an interactive shell
/// would run, in a process group of its own and ignoring SIGHUP, `exit N` exits with code
/// N, and anything else is echoed.
const FAKE_SHELL: &str = r#"#!/bin/sh
printf 'args:'
for arg in "$@"; do printf ' [%s]' "$arg"; done
printf '\n'
printf 'pwd: %s\n' "$(pwd -P)"
env | sed 's/^/env: /'
printf 'ready\n'
while IFS= read -r line; do
  case "$line" in
    size) printf 'size: %s\n' "$(stty size)" ;;
    child) sleep 60 & printf 'child: %s started\n' "$!" ;;
    job) perl -e 'setpgrp(0, 0); $SIG{HUP} = "IGNORE"; print "job: $$ started\n"; sleep 60' & ;;
    exit\ *) exit "${line#exit }" ;;
    *) printf 'echo: %s\n' "$line" ;;
  esac
done
"#;

fn script(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A host whose login shell sets `$SHELL` to `shell`, a script holding `body`, and also a
/// `PORT`, a `SERVER_PORT` and another session's `DAILIES_URL`, as a host started from a
/// process's terminal might inherit; the session shell may get none of them.
async fn host_with_shell(body: &str) -> TestHost {
    let dir = tempfile::tempdir().unwrap();
    let shell = dir.path().join("bin/fake-shell");
    script(&shell, body);
    let login = dir.path().join("login-shell");
    script(
        &login,
        &format!(
            "#!/bin/sh\n[ \"$1\" = -l ] && [ \"$2\" = -c ] || exit 64\n\
             export SHELL='{}' PORT=8000 SERVER_PORT=8000 \
             DAILIES_URL=https://other.shop.localhost\nshift\nexec /bin/sh \"$@\"\n",
            shell.display()
        ),
    );
    let mut options = support::options(&dir.path().join("home"));
    options.login_shell = Some(LoginShell::new(login));
    TestHost {
        host: Host::start(options).await.unwrap(),
        dir,
    }
}

/// A host with the fake shell and the project `shop`, on SQLite with an empty session
/// database, whose one process, `worker`, runs until it is stopped.
async fn host_with_project() -> TestHost {
    let host = host_with_shell(FAKE_SHELL).await;
    let repo = project(
        &host,
        "shop",
        &[".env", "/database/*.sqlite"],
        "[copy]\nfiles = [\".env\"]\n\n[env.set]\nDB_DATABASE = \"{{database}}\"\n\n\
         [database]\nmode = \"empty\"\n\n[database.connection]\nkeys = \"DB_*\"\n\n\
         [processes]\nworker = \"exec sleep 60\"\n",
    )
    .await;
    write(&repo.join(".env"), "DB_CONNECTION=sqlite\n");
    fs::create_dir_all(repo.join("database")).unwrap();
    host
}

/// [`host_with_project`] with the worktree session `shop/feat-x`, without an agent.
async fn host_with_session() -> TestHost {
    let host = host_with_project().await;
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    host
}

fn worktree(host: &TestHost) -> PathBuf {
    host.home().join("worktrees/shop/feat-x")
}

/// What a viewer has read of a session shell so far.
struct Viewer {
    terminal: Terminal,
    read: Vec<u8>,
    exit: Option<Exit>,
}

/// How the shell exited, as a viewer read it.
#[derive(Debug, Clone, Copy)]
struct Exit {
    code: Option<i32>,
}

impl Viewer {
    async fn attach(host: &TestHost, session: &str) -> Self {
        Self {
            terminal: host
                .core()
                .attach_terminal(session, TerminalKind::Shell)
                .await
                .unwrap(),
            read: Vec::new(),
            exit: None,
        }
    }

    /// Starts the shell of `session` and attaches to it once it printed `ready`.
    async fn open(host: &TestHost, session: &str) -> Self {
        host.core().start_shell(session).await.unwrap();
        let mut viewer = Self::attach(host, session).await;
        viewer.read_until("ready").await;
        viewer
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.read).into_owned()
    }

    /// Reads until the output holds `wanted`, for up to ten seconds.
    async fn read_until(&mut self, wanted: &str) -> String {
        let read = tokio::time::timeout(Duration::from_secs(10), async {
            while !self.text().contains(wanted) {
                match self.terminal.next().await {
                    Some(TerminalOutputView::Bytes(bytes)) => self.read.extend_from_slice(&bytes),
                    Some(TerminalOutputView::Exited { code, .. }) => {
                        self.exit = Some(Exit { code });
                        return self.text().contains(wanted);
                    }
                    None => return false,
                }
            }
            true
        })
        .await;
        let text = self.text();
        assert!(
            read == Ok(true),
            "the shell never showed {wanted:?}; it showed {text:?}"
        );
        text
    }

    /// Reads until the shell exits, for up to ten seconds, and returns its code.
    async fn read_until_exit(&mut self) -> Option<i32> {
        tokio::time::timeout(Duration::from_secs(10), async {
            while self.exit.is_none() {
                match self.terminal.next().await {
                    Some(TerminalOutputView::Bytes(bytes)) => self.read.extend_from_slice(&bytes),
                    Some(TerminalOutputView::Exited { code, .. }) => {
                        self.exit = Some(Exit { code });
                    }
                    None => panic!("the terminal ended without an exit"),
                }
            }
        })
        .await
        .expect("the shell never exited");
        self.exit.unwrap().code
    }

    async fn type_line(&self, line: &str) {
        self.terminal
            .input()
            .write(format!("{line}\r").as_bytes())
            .await
            .unwrap();
    }

    /// The variables the shell printed.
    fn variables(&self) -> BTreeMap<String, String> {
        self.text()
            .lines()
            .filter_map(|line| line.strip_prefix("env: "))
            .filter_map(|line| line.trim_end_matches('\r').split_once('='))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }

    /// The shell's id and the id of the `sleep` it started in the background.
    async fn shell_and_child(&mut self, host: &TestHost, session: &str) -> (i32, i32) {
        self.type_line("child").await;
        let text = self.read_until(" started").await;
        let child = text
            .split("child: ")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap()
            .parse()
            .unwrap();
        (shell_pid(host, session).await, child)
    }
}

/// The session's view of its shell.
async fn shell_run(host: &TestHost, session: &str) -> TerminalRunView {
    host.core().session(session).await.unwrap().shell
}

/// The id of the session's running shell.
async fn shell_pid(host: &TestHost, session: &str) -> i32 {
    match shell_run(host, session).await {
        TerminalRunView::Running { pid } => i32::try_from(pid).unwrap(),
        other => panic!("the shell isn't running: {other:?}"),
    }
}

/// Waits up to ten seconds for the process `pid` to be gone.
async fn assert_gone(pid: i32) {
    for _ in 0..200 {
        if !support::process_exists(pid) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("process {pid} is still running");
}

/// The next event that `matches`, within ten seconds.
async fn next_event(events: &mut Events, matches: impl Fn(&EventView) -> bool) -> EventView {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let event = events.next().await.unwrap();
            if matches(&event) {
                return event;
            }
        }
    })
    .await
    .expect("no such event within ten seconds")
}

#[tokio::test]
async fn a_worktree_sessions_shell_is_a_login_shell_in_the_worktree_with_its_variables() {
    let host = host_with_session().await;
    let session = host.core().session("shop/feat-x").await.unwrap();
    assert_eq!(session.shell, TerminalRunView::NotStarted);

    let viewer = Viewer::open(&host, "shop/feat-x").await;

    let text = viewer.text();
    assert!(text.contains("args: [-l]\r\n"), "{text}");
    assert!(
        text.contains(&format!("pwd: {}\r\n", worktree(&host).display())),
        "{text}"
    );
    let variables = viewer.variables();
    let url = format!(
        "https://feat-x.shop.localhost:{}",
        host.host.proxy_addr().port()
    );
    let worker = session.processes[0].port.to_string();
    let database = session
        .worktree
        .as_deref()
        .unwrap()
        .join("database/database.sqlite");
    for (name, value) in [
        ("DAILIES_URL", url.as_str()),
        ("DAILIES_SESSION", "feat-x"),
        ("DAILIES_DATABASE", &database.display().to_string()),
        ("DAILIES_PORT_WORKER", &worker),
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
    ] {
        assert_eq!(
            variables.get(name).map(String::as_str),
            Some(value),
            "{name} in {variables:?}"
        );
    }
    assert_eq!(variables.get("PORT"), None, "{variables:?}");
    assert_eq!(variables.get("SERVER_PORT"), None, "{variables:?}");
}

#[tokio::test]
async fn a_single_sessions_shell_runs_in_the_main_checkout_without_session_variables() {
    let host = host_with_project().await;
    let agent = host.dir.path().join("bin/fake-shell");
    host.core()
        .add_agent(NewAgent {
            name: "Fake".to_owned(),
            command: agent.display().to_string(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::Positional,
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();
    let session = host
        .core()
        .create_single_session("shop", "fake", None, false)
        .await
        .unwrap();
    let reference = session.reference();

    let viewer = Viewer::open(&host, &reference).await;

    let main_checkout = host.dir.path().join("repos/shop").canonicalize().unwrap();
    let text = viewer.text();
    assert!(
        text.contains(&format!("pwd: {}\r\n", main_checkout.display())),
        "{text}"
    );
    let session_variables: Vec<String> = viewer
        .variables()
        .into_keys()
        .filter(|name| name.starts_with("DAILIES_") && name != "DAILIES_HOME")
        .collect();
    assert_eq!(session_variables, Vec::<String>::new());
}

#[tokio::test]
async fn a_viewer_attached_later_gets_the_output_so_far_then_live_and_its_input_and_size_reach_the_shell()
 {
    let host = host_with_session().await;
    let mut first = Viewer::open(&host, "shop/feat-x").await;
    first.type_line("hello").await;
    first.read_until("echo: hello").await;

    let mut second = Viewer::attach(&host, "shop/feat-x").await;
    second.read_until("echo: hello").await;
    second.type_line("world").await;
    let first_text = first.read_until("echo: world").await;
    let second_text = second.read_until("echo: world").await;

    assert_eq!(second_text, first_text);
    assert_eq!(second_text.matches("echo: hello").count(), 1);
    second.type_line("size").await;
    second.read_until("size: 40 120").await;
    second.terminal.input().resize(100, 30).unwrap();
    second.type_line("size").await;
    second.read_until("size: 30 100").await;
}

#[tokio::test]
async fn a_shell_that_exits_keeps_its_output_and_starting_it_again_gives_a_fresh_one() {
    let host = host_with_session().await;
    let mut viewer = Viewer::open(&host, "shop/feat-x").await;
    let mut events = host.core().subscribe();
    viewer.type_line("before").await;
    viewer.read_until("echo: before").await;

    viewer.type_line("exit 3").await;

    assert_eq!(viewer.read_until_exit().await, Some(3));
    let exited = next_event(&mut events, |event| {
        matches!(event, EventView::ShellExited { .. })
    })
    .await;
    assert!(
        matches!(&exited, EventView::ShellExited { session, code: Some(3), .. } if session == "shop/feat-x"),
        "{exited:?}"
    );
    assert!(matches!(
        shell_run(&host, "shop/feat-x").await,
        TerminalRunView::Exited { code: Some(3), .. }
    ));
    let mut later = Viewer::attach(&host, "shop/feat-x").await;
    assert_eq!(later.read_until_exit().await, Some(3));
    assert!(later.text().contains("echo: before"), "{}", later.text());

    host.core().start_shell("shop/feat-x").await.unwrap();

    next_event(&mut events, |event| {
        matches!(event, EventView::ShellStarted { session, .. } if session == "shop/feat-x")
    })
    .await;
    let mut fresh = Viewer::attach(&host, "shop/feat-x").await;
    let text = fresh.read_until("ready").await;
    assert!(!text.contains("echo: before"), "{text}");
}

#[tokio::test]
async fn new_shell_ends_the_running_one_while_starting_it_again_changes_nothing() {
    let host = host_with_session().await;
    let mut viewer = Viewer::open(&host, "shop/feat-x").await;
    let (shell, child) = viewer.shell_and_child(&host, "shop/feat-x").await;

    host.core().start_shell("shop/feat-x").await.unwrap();

    assert_eq!(shell_pid(&host, "shop/feat-x").await, shell);
    viewer.type_line("still here").await;
    viewer.read_until("echo: still here").await;

    host.core().new_shell("shop/feat-x").await.unwrap();

    assert_gone(shell).await;
    assert_gone(child).await;
    assert_ne!(shell_pid(&host, "shop/feat-x").await, shell);
    let mut fresh = Viewer::attach(&host, "shop/feat-x").await;
    let text = fresh.read_until("ready").await;
    assert!(!text.contains("still here"), "{text}");
}

#[tokio::test]
async fn new_shell_leaves_no_nohup_job_of_the_old_shell_running() {
    let host = host_with_session().await;
    let mut viewer = Viewer::open(&host, "shop/feat-x").await;
    viewer.type_line("job").await;
    let text = viewer.read_until(" started").await;
    let job: i32 = text
        .split("job: ")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap()
        .parse()
        .unwrap();
    assert!(support::process_exists(job), "the job didn't start");

    host.core().new_shell("shop/feat-x").await.unwrap();

    assert_gone(job).await;
}

#[tokio::test]
async fn ending_the_shell_ends_it_and_ending_it_again_changes_nothing() {
    let host = host_with_session().await;
    let mut viewer = Viewer::open(&host, "shop/feat-x").await;
    let (shell, child) = viewer.shell_and_child(&host, "shop/feat-x").await;

    host.core().end_shell("shop/feat-x").await.unwrap();

    assert_gone(shell).await;
    assert_gone(child).await;
    assert!(viewer.read_until_exit().await.is_none(), "SIGHUP kills it");
    let again = host.core().end_shell("shop/feat-x").await.unwrap();
    assert!(matches!(again.shell, TerminalRunView::Exited { .. }));
}

#[tokio::test]
async fn the_shell_starts_when_the_session_is_stopped_or_running() {
    let host = host_with_session().await;
    let running = host.core().start_shell("shop/feat-x").await.unwrap();
    assert_eq!(running.status, Some(SessionStatus::Running));
    assert!(running.shell.is_running(), "{:?}", running.shell);
    host.core().stop_session("shop/feat-x").await.unwrap();

    let stopped = host.core().start_shell("shop/feat-x").await.unwrap();

    assert_eq!(stopped.status, Some(SessionStatus::Stopped));
    assert!(stopped.shell.is_running(), "{:?}", stopped.shell);
}

#[tokio::test]
async fn the_shell_of_a_broken_session_or_one_whose_checkout_is_missing_is_refused() {
    let host = host_with_session().await;
    fs::remove_dir_all(worktree(&host)).unwrap();

    let missing = host.core().start_shell("shop/feat-x").await.unwrap_err();
    host.core().stop_session("shop/feat-x").await.unwrap();
    host.core().start_session("shop/feat-x").await.unwrap_err();
    let broken = host.core().start_shell("shop/feat-x").await.unwrap_err();

    assert_eq!(missing.kind, ErrorKind::Conflict, "{missing:?}");
    assert!(missing.message.contains("is missing"), "{missing:?}");
    assert_eq!(broken.kind, ErrorKind::Conflict, "{broken:?}");
    assert!(broken.message.contains("broken"), "{broken:?}");
    assert_eq!(
        shell_run(&host, "shop/feat-x").await,
        TerminalRunView::NotStarted
    );
}

#[tokio::test]
async fn the_shell_of_a_session_being_set_up_is_refused() {
    let host = host_with_shell(FAKE_SHELL).await;
    let repo = host.repo("shop");
    // The setup waits for web, which never listens.
    commit_config(
        &repo,
        "[processes]\nweb = \"exec sleep 60\"\nworker = \"echo $$ > worker.pid; exec sleep 60\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let home = DailiesHome::new(host.home());
    let _create = tokio::task::spawn_blocking(move || {
        ControlClient::connect(&home).unwrap().create_session(
            "shop",
            "feat-x",
            &SessionChoices::default(),
        )
    });
    support::wait_for_file(&worktree(&host).join("worker.pid")).await;

    let creating = host.core().start_shell("shop/feat-x").await.unwrap_err();

    assert_eq!(creating.kind, ErrorKind::Conflict, "{creating:?}");
    assert!(creating.message.contains("being set up"), "{creating:?}");
    host.host.shutdown().await;
}

#[tokio::test]
async fn stopping_the_session_ends_its_shell_and_starting_it_again_does_not_start_the_shell() {
    let host = host_with_session().await;
    let mut viewer = Viewer::open(&host, "shop/feat-x").await;
    let (shell, child) = viewer.shell_and_child(&host, "shop/feat-x").await;

    host.core().stop_session("shop/feat-x").await.unwrap();

    assert_gone(shell).await;
    assert_gone(child).await;
    host.core().start_session("shop/feat-x").await.unwrap();
    assert!(matches!(
        shell_run(&host, "shop/feat-x").await,
        TerminalRunView::Exited { .. }
    ));
}

#[tokio::test]
async fn cutting_the_session_ends_its_shell() {
    let host = host_with_session().await;
    let mut viewer = Viewer::open(&host, "shop/feat-x").await;
    let (shell, child) = viewer.shell_and_child(&host, "shop/feat-x").await;

    host.core()
        .cut_session("shop/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert_gone(shell).await;
    assert_gone(child).await;
}

#[tokio::test]
async fn ending_a_single_session_ends_its_shell() {
    let host = host_with_project().await;
    host.core()
        .add_agent(NewAgent {
            name: "Fake".to_owned(),
            command: host.dir.path().join("bin/fake-shell").display().to_string(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::Positional,
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();
    let reference = host
        .core()
        .create_single_session("shop", "fake", None, false)
        .await
        .unwrap()
        .reference();
    let mut viewer = Viewer::open(&host, &reference).await;
    let (shell, child) = viewer.shell_and_child(&host, &reference).await;

    host.core().end_session(&reference).await.unwrap();

    assert_gone(shell).await;
    assert_gone(child).await;
}

#[tokio::test]
async fn stopping_the_host_ends_every_shell_and_the_next_host_does_not_start_them() {
    let host = host_with_session().await;
    let mut viewer = Viewer::open(&host, "shop/feat-x").await;
    let (shell, child) = viewer.shell_and_child(&host, "shop/feat-x").await;

    let mut host = host.restart().await;

    assert_gone(shell).await;
    assert_gone(child).await;
    host.host.restored().await;
    let session = host.core().session("shop/feat-x").await.unwrap();
    assert_eq!(session.status, Some(SessionStatus::Running));
    assert_eq!(session.shell, TerminalRunView::NotStarted);
}

#[tokio::test]
async fn stopping_the_agent_or_the_environment_leaves_the_shell_running() {
    let host = host_with_project().await;
    host.core()
        .add_agent(NewAgent {
            name: "Fake".to_owned(),
            command: host.dir.path().join("bin/fake-shell").display().to_string(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::Positional,
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::with_agent("fake", None))
        .await
        .unwrap();
    let mut viewer = Viewer::open(&host, "shop/feat-x").await;
    let shell = shell_pid(&host, "shop/feat-x").await;

    host.core().stop_agent("shop/feat-x").await.unwrap();
    host.core()
        .stop_environment("shop/feat-x", None)
        .await
        .unwrap();

    assert!(support::process_exists(shell), "the shell was ended");
    viewer.type_line("still here").await;
    viewer.read_until("echo: still here").await;
}

#[tokio::test]
async fn a_shell_that_ignores_sighup_is_killed_after_the_grace_period() {
    let host = host_with_shell(&FAKE_SHELL.replacen('\n', "\ntrap '' HUP\n", 1)).await;
    let repo = host.repo("shop");
    commit_config(&repo, "[processes]\nworker = \"exec sleep 60\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let mut viewer = Viewer::open(&host, "shop/feat-x").await;
    let shell = shell_pid(&host, "shop/feat-x").await;

    host.core().end_shell("shop/feat-x").await.unwrap();

    assert_eq!(viewer.read_until_exit().await, None);
    assert_gone(shell).await;
    let TerminalRunView::Exited { status, .. } = shell_run(&host, "shop/feat-x").await else {
        panic!("the shell didn't exit");
    };
    assert!(status.contains("Killed"), "{status}");
}
