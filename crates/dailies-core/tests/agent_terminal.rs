//! A session's agent in its agent terminal (SE-10, AG-2): started once the environment is
//! ready, its output kept and streamed to viewers, stopped with the session.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use dailies_core::DailiesHome;
use dailies_core::api::{
    BeforeDelete, ErrorKind, Events, NewAgent, ProjectChoices, SessionChoices, Terminal,
    TerminalKind,
};
use dailies_core::client::ControlClient;
use dailies_core::view_models::{
    EventView, PromptArgumentView, ResumeArgumentView, SessionStatus, TerminalOutputView,
    TerminalRunView,
};
use support::{TestHost, commit_config};

/// The fake agent: prints its arguments, its folder and its terminal, then answers each
/// line of input: `size` prints the terminal's size, `flood` prints 5 MB of `x` then
/// `flooded`, `child` starts a `sleep` in the background and prints its id, `exit N` exits
/// with code N, and anything else is echoed back.
const FAKE_AGENT: &str = r#"#!/bin/sh
printf 'args:'
for arg in "$@"; do printf ' [%s]' "$arg"; done
printf '\n'
printf 'pwd: %s\n' "$(pwd -P)"
printf 'term: %s %s\n' "$TERM" "$COLORTERM"
printf 'dailies: [%s]\n' "$DAILIES_SESSION"
printf 'ready\n'
while IFS= read -r line; do
  case "$line" in
    size) printf 'size: %s\n' "$(stty size)" ;;
    flood) head -c 5000000 /dev/zero | tr '\0' 'x'; printf 'flooded\n' ;;
    child) sleep 60 & printf 'child: %s started\n' "$!" ;;
    exit\ *) exit "${line#exit }" ;;
    *) printf 'echo: %s\n' "$line" ;;
  esac
done
"#;

/// Adds the fake agent, as the custom agent `fake` (key `fake`), whose first prompt goes
/// after `--prompt`. `script` is the agent's program.
async fn add_fake_agent(host: &TestHost, script: &str) {
    let file = host.dir.path().join("bin/fake-agent");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, script).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    host.core()
        .add_agent(NewAgent {
            name: "Fake".to_owned(),
            command: file.display().to_string(),
            arguments: vec!["--verbose".to_owned()],
            prompt: PromptArgumentView::Flag {
                flag: "--prompt".to_owned(),
            },
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();
}

/// A project `shop` whose one process, `worker`, runs until it is stopped.
async fn worker_project(host: &TestHost) {
    let repo = host.repo("shop");
    commit_config(&repo, "[processes]\nworker = \"exec sleep 60\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
}

/// A host with the fake agent and the `shop` project.
async fn host_with_fake_agent() -> TestHost {
    let host = TestHost::start().await;
    add_fake_agent(&host, FAKE_AGENT).await;
    worker_project(&host).await;
    host
}

/// What a viewer has read of an agent terminal so far.
struct Viewer {
    terminal: Terminal,
    read: Vec<u8>,
    exit: Option<Exit>,
}

/// How the agent exited, as a viewer read it.
#[derive(Debug, Clone, Copy)]
struct Exit {
    code: Option<i32>,
}

impl Viewer {
    async fn attach(host: &TestHost, session: &str) -> Self {
        Self {
            terminal: host
                .core()
                .attach_terminal(session, TerminalKind::Agent)
                .await
                .unwrap(),
            read: Vec::new(),
            exit: None,
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.read).into_owned()
    }

    /// Reads until the output holds `wanted` after what was read before, for up to ten
    /// seconds. Only the new output is searched, so a flood stays quick to read.
    async fn read_until(&mut self, wanted: &str) -> String {
        let mut from = self.read.len();
        let read = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if contains(&self.read[from..], wanted.as_bytes()) {
                    return true;
                }
                from = from.max(self.read.len().saturating_sub(wanted.len()));
                match self.terminal.next().await {
                    Some(TerminalOutputView::Bytes(bytes)) => self.read.extend_from_slice(&bytes),
                    Some(TerminalOutputView::Exited { code, .. }) => {
                        self.exit = Some(Exit { code });
                        return contains(&self.read[from..], wanted.as_bytes());
                    }
                    None => return false,
                }
            }
        })
        .await;
        let text = self.text();
        assert!(
            read == Ok(true),
            "the terminal never showed {wanted:?}; it showed {:?}",
            tail(&text)
        );
        text
    }

    /// Reads until the agent exits, for up to ten seconds, and returns its code.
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
        .expect("the agent never exited");
        self.exit.unwrap().code
    }

    async fn type_line(&self, line: &str) {
        self.terminal
            .input()
            .write(format!("{line}\r").as_bytes())
            .await
            .unwrap();
    }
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

fn worktree(host: &TestHost) -> std::path::PathBuf {
    host.home().join("worktrees/shop/feat-x")
}

#[tokio::test]
async fn the_agent_starts_once_the_environment_is_ready_in_the_worktree_with_the_first_prompt() {
    let host = host_with_fake_agent().await;
    let mut events = host.core().subscribe();

    let session = host
        .core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("fake", Some("fix the cart")),
        )
        .await
        .unwrap();

    let agent = session.agent.unwrap();
    assert_eq!((agent.key.as_str(), agent.name.as_str()), ("fake", "Fake"));
    assert!(
        matches!(agent.run, TerminalRunView::Running { .. }),
        "{agent:?}"
    );
    let first = next_event(&mut events, |event| {
        matches!(
            event,
            EventView::ProcessStarted { .. } | EventView::AgentStarted { .. }
        )
    })
    .await;
    assert!(
        matches!(first, EventView::ProcessStarted { .. }),
        "the agent started before the environment: {first:?}"
    );
    next_event(&mut events, |event| {
        matches!(event, EventView::AgentStarted { session, .. } if session == "shop/feat-x")
    })
    .await;
    let mut viewer = Viewer::attach(&host, "shop/feat-x").await;
    let text = viewer.read_until("ready").await;
    assert!(
        text.contains("args: [--verbose] [--prompt] [fix the cart]"),
        "{text}"
    );
    assert!(
        text.contains(&format!("pwd: {}", worktree(&host).display())),
        "{text}"
    );
    assert!(text.contains("term: xterm-256color truecolor"), "{text}");
    assert!(text.contains("dailies: []"), "{text}");
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// The end of `text`, short enough for an assertion message.
fn tail(text: &str) -> &str {
    let start = text.len().saturating_sub(2_000);
    let start = (start..text.len())
        .find(|&index| text.is_char_boundary(index))
        .unwrap_or(text.len());
    &text[start..]
}

/// A session `shop/feat-x` with the fake agent, which has printed `ready`, and a viewer
/// attached since it started.
async fn session_with_agent(host: &TestHost) -> Viewer {
    host.core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("fake", Some("fix the cart")),
        )
        .await
        .unwrap();
    let mut viewer = Viewer::attach(host, "shop/feat-x").await;
    viewer.read_until("ready").await;
    viewer
}

#[tokio::test]
async fn a_viewer_attached_later_gets_the_output_so_far_then_the_live_output_with_no_gap() {
    let host = host_with_fake_agent().await;
    let mut first = session_with_agent(&host).await;
    first.type_line("hello").await;
    first.read_until("echo: hello").await;

    let mut second = Viewer::attach(&host, "shop/feat-x").await;
    second.read_until("echo: hello").await;
    first.type_line("world").await;
    let first_text = first.read_until("echo: world").await;
    let second_text = second.read_until("echo: world").await;

    assert_eq!(second_text, first_text);
    assert_eq!(
        second_text.matches("echo: hello").count(),
        1,
        "{second_text}"
    );
}

#[tokio::test]
async fn resizing_the_terminal_changes_the_size_the_agent_sees() {
    let host = host_with_fake_agent().await;
    let mut viewer = session_with_agent(&host).await;
    viewer.type_line("size").await;
    viewer.read_until("size: 40 120").await;

    viewer.terminal.input().resize(100, 30).unwrap();
    viewer.type_line("size").await;

    viewer.read_until("size: 30 100").await;
}

#[tokio::test]
async fn output_beyond_4_mib_drops_the_oldest_bytes_first() {
    let host = host_with_fake_agent().await;
    let mut viewer = session_with_agent(&host).await;
    viewer.type_line("flood").await;
    viewer.read_until("flooded").await;

    let mut later = Viewer::attach(&host, "shop/feat-x").await;
    let Some(TerminalOutputView::Bytes(kept)) = later.terminal.next().await else {
        panic!("no output kept");
    };

    assert_eq!(kept.len(), 4 * 1024 * 1024);
    assert!(
        kept.ends_with(b"flooded\r\n"),
        "{:?}",
        tail(&String::from_utf8_lossy(&kept))
    );
    assert!(!contains(&kept, b"args:"), "the oldest output was kept");
}

#[tokio::test]
async fn an_agent_that_exits_keeps_its_output_and_starts_again_without_the_first_prompt() {
    let host = host_with_fake_agent().await;
    let mut viewer = session_with_agent(&host).await;
    let mut events = host.core().subscribe();

    viewer.type_line("exit 3").await;

    assert_eq!(viewer.read_until_exit().await, Some(3));
    let exited = next_event(&mut events, |event| {
        matches!(event, EventView::AgentExited { .. })
    })
    .await;
    assert!(
        matches!(&exited, EventView::AgentExited { session, code: Some(3), .. } if session == "shop/feat-x"),
        "{exited:?}"
    );
    let mut later = Viewer::attach(&host, "shop/feat-x").await;
    assert_eq!(later.read_until_exit().await, Some(3));
    assert!(later.text().contains("[fix the cart]"), "{}", later.text());
    let session = host.core().session("shop/feat-x").await.unwrap();
    assert_eq!(session.status, Some(SessionStatus::Running));
    assert!(session.processes[0].is_running());
    assert!(matches!(
        session.agent.unwrap().run,
        TerminalRunView::Exited { code: Some(3), .. }
    ));

    host.core().start_agent("shop/feat-x").await.unwrap();

    let mut relaunched = Viewer::attach(&host, "shop/feat-x").await;
    let text = relaunched.read_until("ready").await;
    assert!(text.contains("args: [--verbose]\r\n"), "{text}");
}

/// The session's view of its agent.
async fn agent_run(host: &TestHost) -> TerminalRunView {
    let session = host.core().session("shop/feat-x").await.unwrap();
    session.agent.unwrap().run
}

/// The id of the session's running agent.
async fn agent_pid(host: &TestHost) -> i32 {
    match agent_run(host).await {
        TerminalRunView::Running { pid } => i32::try_from(pid).unwrap(),
        other => panic!("the agent isn't running: {other:?}"),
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

/// The agent's id and the id of the `sleep` it started in the background.
async fn agent_and_child(host: &TestHost, viewer: &mut Viewer) -> (i32, i32) {
    viewer.type_line("child").await;
    let text = viewer.read_until(" started").await;
    let child = text
        .split("child: ")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap()
        .parse()
        .unwrap();
    (agent_pid(host).await, child)
}

#[tokio::test]
async fn an_unknown_or_undetected_agent_is_refused_before_anything_is_created() {
    let host = host_with_fake_agent().await;
    host.core()
        .add_agent(NewAgent {
            name: "Missing".to_owned(),
            command: "/nowhere/missing-agent".to_owned(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::Positional,
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();

    let unknown = host
        .core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("nobody", None),
        )
        .await
        .unwrap_err();
    let undetected = host
        .core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("missing", None),
        )
        .await
        .unwrap_err();
    let prompt_alone = host
        .core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices {
                first_prompt: Some("fix the cart".to_owned()),
                ..SessionChoices::default()
            },
        )
        .await
        .unwrap_err();

    assert_eq!(unknown.kind, ErrorKind::NotFound, "{unknown:?}");
    assert_eq!(undetected.kind, ErrorKind::Conflict, "{undetected:?}");
    assert!(
        undetected.message.contains("/nowhere/missing-agent"),
        "{undetected:?}"
    );
    assert_eq!(prompt_alone.kind, ErrorKind::Invalid, "{prompt_alone:?}");
    assert_eq!(host.core().sessions().await.unwrap(), []);
    assert_eq!(
        support::branches(&host.dir.path().join("repos/shop")),
        ["main"]
    );
    assert!(!worktree(&host).exists());
}

#[tokio::test]
async fn starting_an_agent_that_runs_or_a_session_without_one_is_refused() {
    let host = host_with_fake_agent().await;
    session_with_agent(&host).await;
    host.core()
        .create_session("shop", "feat-y", &SessionChoices::default())
        .await
        .unwrap();

    let running = host.core().start_agent("shop/feat-x").await.unwrap_err();
    let none = host.core().start_agent("shop/feat-y").await.unwrap_err();

    assert_eq!(running.kind, ErrorKind::Conflict, "{running:?}");
    assert!(running.message.contains("already running"), "{running:?}");
    assert_eq!(none.kind, ErrorKind::Conflict, "{none:?}");
    assert!(none.message.contains("has no agent"), "{none:?}");
    let session = host.core().session("shop/feat-y").await.unwrap();
    assert_eq!(session.agent, None);
}

#[tokio::test]
async fn starting_the_agent_of_a_stopped_or_broken_session_is_refused() {
    let host = host_with_fake_agent().await;
    session_with_agent(&host).await;
    host.core().stop_session("shop/feat-x").await.unwrap();

    let stopped = host.core().start_agent("shop/feat-x").await.unwrap_err();
    fs::remove_dir_all(worktree(&host)).unwrap();
    host.core().start_session("shop/feat-x").await.unwrap_err();
    let broken = host.core().start_agent("shop/feat-x").await.unwrap_err();

    assert_eq!(stopped.kind, ErrorKind::Conflict, "{stopped:?}");
    assert!(stopped.message.contains("is stopped"), "{stopped:?}");
    assert_eq!(broken.kind, ErrorKind::Conflict, "{broken:?}");
    assert!(broken.message.contains("broken"), "{broken:?}");
}

#[tokio::test]
async fn starting_the_agent_while_the_session_is_being_set_up_is_refused() {
    let host = TestHost::start().await;
    add_fake_agent(&host, FAKE_AGENT).await;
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
            &SessionChoices::with_agent("fake", None),
        )
    });
    support::wait_for_file(&worktree(&host).join("worker.pid")).await;

    let creating = host.core().start_agent("shop/feat-x").await.unwrap_err();

    assert_eq!(creating.kind, ErrorKind::Conflict, "{creating:?}");
    assert!(creating.message.contains("being set up"), "{creating:?}");
    host.host.shutdown().await;
}

#[tokio::test]
async fn starting_an_agent_whose_definition_was_removed_is_refused() {
    let host = host_with_fake_agent().await;
    session_with_agent(&host).await;
    host.core().stop_agent("shop/feat-x").await.unwrap();
    host.core().remove_agent("fake").await.unwrap();

    let removed = host.core().start_agent("shop/feat-x").await.unwrap_err();

    assert_eq!(removed.kind, ErrorKind::NotFound, "{removed:?}");
    assert!(removed.message.contains("fake"), "{removed:?}");
}

#[tokio::test]
async fn the_agent_of_a_session_whose_setup_failed_starts_anyway_with_the_first_prompt() {
    let host = TestHost::start().await;
    add_fake_agent(&host, FAKE_AGENT).await;
    let repo = host.repo("shop");
    // web exits at once, so the setup fails.
    commit_config(&repo, "[processes]\nweb = \"exit 1\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("fake", Some("fix the cart")),
        )
        .await
        .unwrap_err();
    let failed = host.core().session("shop/feat-x").await.unwrap();
    assert_eq!(failed.status, Some(SessionStatus::Failed));
    assert_eq!(failed.agent.unwrap().run, TerminalRunView::NotStarted);

    host.core().start_agent("shop/feat-x").await.unwrap();

    let mut viewer = Viewer::attach(&host, "shop/feat-x").await;
    let text = viewer.read_until("ready").await;
    assert!(text.contains("[--prompt] [fix the cart]"), "{text}");
}

#[tokio::test]
async fn stopping_the_agent_leaves_the_environment_running() {
    let host = host_with_fake_agent().await;
    let mut viewer = session_with_agent(&host).await;
    let pid = agent_pid(&host).await;

    host.core().stop_agent("shop/feat-x").await.unwrap();

    assert!(
        viewer.read_until_exit().await.is_none(),
        "SIGHUP should kill it"
    );
    assert_gone(pid).await;
    let session = host.core().session("shop/feat-x").await.unwrap();
    assert_eq!(session.status, Some(SessionStatus::Running));
    assert!(session.processes[0].is_running());
    assert!(matches!(
        session.agent.unwrap().run,
        TerminalRunView::Exited { .. }
    ));
    let again = host.core().stop_agent("shop/feat-x").await.unwrap_err();
    assert_eq!(again.kind, ErrorKind::Conflict, "{again:?}");
}

#[tokio::test]
async fn stopping_the_session_stops_its_agent_and_starting_it_does_not_start_the_agent() {
    let host = host_with_fake_agent().await;
    let mut viewer = session_with_agent(&host).await;
    let (agent, child) = agent_and_child(&host, &mut viewer).await;

    host.core().stop_session("shop/feat-x").await.unwrap();

    assert_gone(agent).await;
    assert_gone(child).await;
    host.core().start_session("shop/feat-x").await.unwrap();
    assert_eq!(agent_run(&host).await, TerminalRunView::NotStarted);
}

#[tokio::test]
async fn cutting_the_session_stops_its_agent() {
    let host = host_with_fake_agent().await;
    let mut viewer = session_with_agent(&host).await;
    let (agent, child) = agent_and_child(&host, &mut viewer).await;

    host.core()
        .cut_session("shop/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert_gone(agent).await;
    assert_gone(child).await;
}

#[tokio::test]
async fn stopping_the_host_stops_every_agent() {
    let host = host_with_fake_agent().await;
    let mut viewer = session_with_agent(&host).await;
    let (agent, child) = agent_and_child(&host, &mut viewer).await;

    host.host.shutdown().await;

    assert_gone(agent).await;
    assert_gone(child).await;
}

#[tokio::test]
async fn an_agent_that_ignores_sighup_is_killed_after_the_grace_period() {
    let host = TestHost::start().await;
    add_fake_agent(&host, &FAKE_AGENT.replacen('\n', "\ntrap '' HUP\n", 1)).await;
    worker_project(&host).await;
    let mut viewer = session_with_agent(&host).await;
    let pid = agent_pid(&host).await;

    host.core().stop_agent("shop/feat-x").await.unwrap();

    assert_eq!(viewer.read_until_exit().await, None);
    assert_gone(pid).await;
    let TerminalRunView::Exited { status, .. } = agent_run(&host).await else {
        panic!("the agent didn't exit");
    };
    assert!(status.contains("Killed"), "{status}");
}

#[tokio::test]
async fn typing_into_an_agent_that_exits_without_reading_its_input_fails_instead_of_hanging() {
    let host = TestHost::start().await;
    // Something in a session of its own keeps the terminal open after the agent exits, so
    // input that nobody reads stays stuck in it.
    let agent = "#!/bin/sh\n\
                 stty raw -echo\n\
                 perl -MPOSIX -e 'setsid(); sleep 8' &\n\
                 printf 'ready\\n'\n\
                 sleep 1\n\
                 exit 0\n";
    add_fake_agent(&host, agent).await;
    worker_project(&host).await;
    let viewer = session_with_agent(&host).await;
    let input = viewer.terminal.input();

    let typing = tokio::spawn(async move {
        let chunk = vec![b'x'; 4096];
        loop {
            if input.write(&chunk).await.is_err() {
                return;
            }
        }
    });

    tokio::time::timeout(Duration::from_secs(5), typing)
        .await
        .expect("typing never failed after the agent exited")
        .unwrap();
}

#[tokio::test]
async fn stopping_the_environment_leaves_the_agent_running_and_starting_it_starts_no_second_agent()
{
    let host = host_with_fake_agent().await;
    let mut viewer = session_with_agent(&host).await;
    let pid = agent_pid(&host).await;

    let stopped = host
        .core()
        .stop_environment("shop/feat-x", None)
        .await
        .unwrap();

    assert_eq!(stopped.status, Some(SessionStatus::Stopped));
    assert!(!stopped.processes[0].is_running());
    assert!(support::process_exists(pid), "the agent was stopped");
    viewer.type_line("still here").await;
    viewer.read_until("echo: still here").await;

    let started = host
        .core()
        .start_environment("shop/feat-x", None)
        .await
        .unwrap();

    assert_eq!(started.status, Some(SessionStatus::Running));
    assert!(started.processes[0].is_running());
    assert_eq!(agent_pid(&host).await, pid, "a second agent started");
    viewer.type_line("again").await;
    viewer.read_until("echo: again").await;
}
