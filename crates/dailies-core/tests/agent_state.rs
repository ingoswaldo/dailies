//! A session's agent state (AG-5): reported by the built-in Claude Code's and Codex's hooks
//! through the control endpoint, with a hook token for each launch, or guessed from every
//! other agent's output, and from Codex's until its hooks report.
//!
//! The Claude Code here is a stand-in `claude` on the PATH of the host's login shell. Like
//! the real one, it takes the hooks from `--settings`; each line typed into it is a hook
//! event's JSON, which it POSTs to the hook URL with `$DAILIES_HOOK_TOKEN`. The stand-in
//! `codex` runs the command of the hook its `-c` arguments gave it, as Codex does.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use dailies_agents::heuristics;
use dailies_core::api::{Events, NewAgent, ProjectChoices, SessionChoices, Terminal, TerminalKind};
use dailies_core::host::{Host, LoginShell};
use dailies_core::view_models::{
    AgentStateView, EventView, PromptArgumentView, ResumeArgumentView, SessionView,
    SourcedStateView, StateSourceView, TerminalOutputView,
};
use support::{TestHost, commit_config};

/// The stand-in Claude Code: prints its hook token and hook URL, then POSTs each line it
/// reads to the hook URL and prints the status, until `exit N`. When `claude.first` sits
/// next to it, it first POSTs that file's event the moment it starts, as Claude Code's
/// `SessionStart` hook does, writes the status to `claude.first-status` and its hook token
/// to `claude.first-token`, and removes it.
const FAKE_CLAUDE: &str = r#"#!/bin/sh
url=''
previous=''
for arg in "$@"; do
  if [ "$previous" = --settings ]; then
    url=$(printf '%s' "$arg" | sed -n 's/.*"url":"\([^"]*\)".*/\1/p')
  fi
  previous="$arg"
done
first="$(dirname "$0")/claude.first"
if [ -f "$first" ]; then
  code=$(curl -s -o /dev/null -w '%{http_code}' -X POST \
    -H "Authorization: Bearer $DAILIES_HOOK_TOKEN" -H 'Content-Type: application/json' \
    --data "@$first" "$url")
  rm -f "$first"
  printf '%s' "$DAILIES_HOOK_TOKEN" > "$first-token"
  printf '%s' "$code" > "$first-status"
fi
printf 'token: [%s]\n' "$DAILIES_HOOK_TOKEN"
printf 'url: [%s]\n' "$url"
printf 'ready\n'
while IFS= read -r line; do
  case "$line" in
    exit\ *) exit "${line#exit }" ;;
    *)
      code=$(curl -s -o /dev/null -w '%{http_code}' -X POST \
        -H "Authorization: Bearer $DAILIES_HOOK_TOKEN" -H 'Content-Type: application/json' \
        --data "$line" "$url")
      printf 'posted %s\n' "$code"
      ;;
  esac
done
"#;

/// The stand-in Codex: prints `ready`, then runs the command of the `SessionStart` hook its
/// `-c` arguments gave it, unescaped from its TOML string, with each line it reads as the
/// hook's input, as Codex runs every hook it trusts, and prints `posted`, until `exit N`.
/// Every Codex hook has the same command.
const FAKE_CODEX: &str = r#"#!/bin/sh
hook=''
for arg in "$@"; do
  case "$arg" in
    hooks.SessionStart=*)
      hook=$(printf '%s' "$arg" | sed -n 's/.*command="\(.*\)",timeout=.*/\1/p' |
        sed 's/\\"/"/g; s/\\\\/\\/g')
      ;;
  esac
done
printf 'ready\n'
while IFS= read -r line; do
  case "$line" in
    exit\ *) exit "${line#exit }" ;;
    *)
      printf '%s' "$line" | sh -c "$hook"
      printf 'posted 200\n'
      ;;
  esac
done
"#;

/// An agent without hooks: prints `ready`, then answers each line it reads with `echo:`
/// and the line, until `exit N`.
const FAKE_AGENT: &str = r#"#!/bin/sh
printf 'token: [%s]\n' "$DAILIES_HOOK_TOKEN"
printf 'ready\n'
while IFS= read -r line; do
  case "$line" in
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

/// A host whose login shell puts the stand-in `claude` first on the `PATH`, with the custom
/// agent `fake` (no hooks) and the project `shop`, whose one process runs until stopped.
/// The shell also sets a `DAILIES_HOOK_TOKEN` of its own, as a host started from a Dailies
/// agent terminal would inherit; no agent may get it.
async fn host() -> TestHost {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    script(&bin.join("claude"), FAKE_CLAUDE);
    script(&bin.join("codex"), FAKE_CODEX);
    script(&bin.join("fake-agent"), FAKE_AGENT);
    let shell = dir.path().join("login-shell");
    script(
        &shell,
        &format!(
            "#!/bin/sh\n[ \"$1\" = -l ] && [ \"$2\" = -c ] || exit 64\nexport PATH='{}':\"$PATH\"\nexport DAILIES_HOOK_TOKEN=inherited\nshift\nexec /bin/sh \"$@\"\n",
            bin.canonicalize().unwrap().display()
        ),
    );
    let mut options = support::options(&dir.path().join("home"));
    options.login_shell = Some(LoginShell::new(shell));
    let host = TestHost {
        host: Host::start(options).await.unwrap(),
        dir,
    };
    host.core()
        .add_agent(NewAgent {
            name: "Fake".to_owned(),
            command: bin.join("fake-agent").display().to_string(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::Positional,
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();
    let repo = host.repo("shop");
    commit_config(&repo, "[processes]\nworker = \"exec sleep 60\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    host
}

fn hooks(state: AgentStateView) -> SourcedStateView {
    SourcedStateView {
        state,
        source: StateSourceView::Hooks,
    }
}

fn guess(state: AgentStateView) -> SourcedStateView {
    SourcedStateView {
        state,
        source: StateSourceView::Guess,
    }
}

/// The agent state of `session`, as the core shows it now.
async fn state_of(host: &TestHost, session: &str) -> Option<SourcedStateView> {
    agent_state(&host.core().session(session).await.unwrap())
}

fn agent_state(session: &SessionView) -> Option<SourcedStateView> {
    session.agent.as_ref().unwrap().state.clone()
}

/// Waits up to `within` for the agent state of `session` to be `wanted`.
async fn wait_for_state(
    host: &TestHost,
    session: &str,
    wanted: Option<SourcedStateView>,
    within: Duration,
) {
    let reached = tokio::time::timeout(within, async {
        while state_of(host, session).await != wanted {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(
        reached.is_ok(),
        "{session} never reached {wanted:?}; it is {:?}",
        state_of(host, session).await
    );
}

/// The agent states of the agent-state-changed events of `session` that come within
/// `within`.
async fn state_changes(
    events: &mut Events,
    session: &str,
    within: Duration,
) -> Vec<Option<SourcedStateView>> {
    let mut changes = Vec::new();
    let _ = tokio::time::timeout(within, async {
        while let Some(event) = events.next().await {
            if let EventView::AgentStateChanged {
                session: changed,
                state,
            } = event
                && changed == session
            {
                changes.push(state);
            }
        }
    })
    .await;
    changes
}

/// What a viewer has read of an agent terminal so far.
struct Viewer {
    terminal: Terminal,
    read: String,
}

impl Viewer {
    async fn attach(host: &TestHost, session: &str) -> Self {
        Self {
            terminal: host
                .core()
                .attach_terminal(session, TerminalKind::Agent)
                .await
                .unwrap(),
            read: String::new(),
        }
    }

    /// Reads until the output after `from` holds `wanted`, for up to ten seconds, and
    /// returns where it ends.
    async fn read_until(&mut self, from: usize, wanted: &str) -> usize {
        let found = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(at) = self.read[from..].find(wanted) {
                    return Some(from + at + wanted.len());
                }
                match self.terminal.next().await {
                    Some(TerminalOutputView::Bytes(bytes)) => {
                        self.read.push_str(&String::from_utf8_lossy(&bytes));
                    }
                    Some(TerminalOutputView::Exited { .. }) | None => return None,
                }
            }
        })
        .await;
        match found {
            Ok(Some(end)) => end,
            _ => panic!(
                "the terminal never showed {wanted:?}; it showed {:?}",
                self.read
            ),
        }
    }

    /// The text between `[` and `]` after `label: `.
    async fn bracketed(&mut self, label: &str) -> String {
        let start = self.read_until(0, &format!("{label}: [")).await;
        let end = self.read_until(start, "]").await;
        self.read[start..end - 1].to_owned()
    }

    /// Types `line` and waits for the stand-in Claude Code to say it posted it.
    async fn post(&mut self, line: &str) -> String {
        let from = self.read.len();
        self.type_line(line).await;
        let end = self.read_until(from, "posted ").await;
        self.read[end..end + 3].to_owned()
    }

    async fn type_line(&self, line: &str) {
        self.terminal
            .input()
            .write(format!("{line}\r").as_bytes())
            .await
            .unwrap();
    }
}

/// A hook route request for `session` with `authorization`, holding `body`.
fn hook_request(session: &str, authorization: &str, body: &str) -> String {
    format!(
        "POST /v1/sessions/{session}/agent/hook HTTP/1.1\r\nhost: 127.0.0.1\r\n\
         authorization: {authorization}\r\ncontent-type: application/json\r\n\
         content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

async fn post_hook(host: &TestHost, session: &str, token: &str, body: &str) -> String {
    let request = hook_request(session, &format!("Bearer {token}"), body);
    support::send_raw(host.host.control_addr(), &request).await
}

fn status_line(response: &str) -> &str {
    response.lines().next().unwrap_or_default()
}

/// The body of an HTTP/1.1 response.
fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").map_or("", |(_, body)| body)
}

fn install_token(host: &TestHost) -> String {
    fs::read_to_string(host.home().join("token"))
        .unwrap()
        .trim()
        .to_owned()
}

#[tokio::test]
async fn claude_codes_hooks_report_its_state_one_event_per_change() {
    let host = host().await;
    let mut events = host.core().subscribe();

    let session = host
        .core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("claude-code", Some("fix the cart")),
        )
        .await
        .unwrap();
    assert_eq!(agent_state(&session), Some(hooks(AgentStateView::Working)));
    let mut viewer = Viewer::attach(&host, "shop/feat-x").await;
    viewer.read_until(0, "ready").await;

    let steps = [
        (
            r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash"}"#,
            AgentStateView::NeedsInput,
        ),
        (
            r#"{"hook_event_name":"PostToolUse","tool_name":"Bash"}"#,
            AgentStateView::Working,
        ),
        (
            r#"{"hook_event_name":"PostToolUse","tool_name":"Read"}"#,
            AgentStateView::Working,
        ),
        (
            r#"{"hook_event_name":"Stop","agent_id":"sub-1"}"#,
            AgentStateView::Working,
        ),
        (r#"{"hook_event_name":"Stop"}"#, AgentStateView::Done),
    ];
    for (hook, expected) in steps {
        assert_eq!(viewer.post(hook).await, "200", "{hook}");
        assert_eq!(
            state_of(&host, "shop/feat-x").await,
            Some(hooks(expected)),
            "{hook}"
        );
    }

    assert_eq!(
        state_changes(&mut events, "shop/feat-x", Duration::from_millis(500)).await,
        [
            Some(hooks(AgentStateView::Working)),
            Some(hooks(AgentStateView::NeedsInput)),
            Some(hooks(AgentStateView::Working)),
            Some(hooks(AgentStateView::Done)),
        ]
    );
}

#[tokio::test]
async fn the_hook_route_takes_only_the_current_hook_token_of_its_own_session() {
    let host = host().await;
    for branch in ["feat-x", "feat-y"] {
        host.core()
            .create_session(
                "shop",
                branch,
                &SessionChoices::with_agent("claude-code", None),
            )
            .await
            .unwrap();
    }
    let token = Viewer::attach(&host, "shop/feat-x")
        .await
        .bracketed("token")
        .await;
    let other = Viewer::attach(&host, "shop/feat-y")
        .await
        .bracketed("token")
        .await;
    assert_ne!(token, other);
    let working = r#"{"hook_event_name":"UserPromptSubmit"}"#;

    for refused in [install_token(&host), other.clone(), "0".repeat(64)] {
        let response = post_hook(&host, "shop/feat-x", &refused, working).await;
        assert!(status_line(&response).contains(" 401 "), "{response}");
    }
    assert_eq!(
        state_of(&host, "shop/feat-x").await,
        Some(hooks(AgentStateView::NeedsInput))
    );

    let response = post_hook(&host, "shop/feat-x", &token, working).await;
    assert!(status_line(&response).contains(" 200 "), "{response}");
    assert_eq!(body(&response), "", "a hook reply never decides anything");
    assert_eq!(
        state_of(&host, "shop/feat-x").await,
        Some(hooks(AgentStateView::Working))
    );
}

#[tokio::test]
async fn a_hook_token_is_refused_on_every_other_route() {
    let host = host().await;
    host.core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("claude-code", None),
        )
        .await
        .unwrap();
    let token = Viewer::attach(&host, "shop/feat-x")
        .await
        .bracketed("token")
        .await;

    for request in [
        "GET /v1/sessions HTTP/1.1".to_owned(),
        "GET /v1/sessions/shop/feat-x HTTP/1.1".to_owned(),
        "POST /v1/sessions/shop/feat-x/agent/stop HTTP/1.1".to_owned(),
        "GET /v1/agents HTTP/1.1".to_owned(),
    ] {
        let response = support::send_raw(
            host.host.control_addr(),
            &format!(
                "{request}\r\nhost: 127.0.0.1\r\nauthorization: Bearer {token}\r\n\
                 content-length: 0\r\nconnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(
            status_line(&response).contains(" 401 "),
            "{request}: {response}"
        );
    }
}

#[tokio::test]
async fn the_hook_route_takes_large_bodies_and_shrugs_off_bad_ones() {
    let host = host().await;
    host.core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("claude-code", None),
        )
        .await
        .unwrap();
    let token = Viewer::attach(&host, "shop/feat-x")
        .await
        .bracketed("token")
        .await;

    for bad in [
        "not json",
        r#"{"hook_event_name":"SomethingNew"}"#,
        r#"{"no_event":true}"#,
        "",
    ] {
        let response = post_hook(&host, "shop/feat-x", &token, bad).await;
        assert!(
            status_line(&response).contains(" 200 "),
            "{bad}: {response}"
        );
        assert_eq!(
            state_of(&host, "shop/feat-x").await,
            Some(hooks(AgentStateView::NeedsInput)),
            "{bad}"
        );
    }

    let output = "x".repeat(256 * 1024);
    let large = format!(
        r#"{{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_response":{{"stdout":"{output}"}}}}"#
    );
    let response = post_hook(&host, "shop/feat-x", &token, &large).await;
    assert!(status_line(&response).contains(" 200 "), "{response}");
    assert_eq!(
        state_of(&host, "shop/feat-x").await,
        Some(hooks(AgentStateView::Working))
    );
}

#[tokio::test]
async fn an_agent_that_exits_on_its_own_keeps_done_or_error_and_its_token_is_refused() {
    let host = host().await;
    host.core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("claude-code", Some("go")),
        )
        .await
        .unwrap();
    let mut viewer = Viewer::attach(&host, "shop/feat-x").await;
    let token = viewer.bracketed("token").await;
    let mut events = host.core().subscribe();

    viewer.type_line("exit 0").await;
    // By the time the exit is announced, the state says so and the token is refused.
    tokio::time::timeout(Duration::from_secs(10), async {
        while !matches!(events.next().await, Some(EventView::AgentExited { .. })) {}
    })
    .await
    .unwrap();
    assert_eq!(
        state_of(&host, "shop/feat-x").await,
        Some(hooks(AgentStateView::Done))
    );

    let response = post_hook(
        &host,
        "shop/feat-x",
        &token,
        r#"{"hook_event_name":"UserPromptSubmit"}"#,
    )
    .await;
    assert!(status_line(&response).contains(" 401 "), "{response}");
    assert_eq!(
        state_of(&host, "shop/feat-x").await,
        Some(hooks(AgentStateView::Done))
    );
}

#[tokio::test]
async fn stopping_the_agent_clears_its_state_and_a_new_launch_gets_a_new_token() {
    let host = host().await;
    host.core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("claude-code", Some("go")),
        )
        .await
        .unwrap();
    let first = Viewer::attach(&host, "shop/feat-x")
        .await
        .bracketed("token")
        .await;
    let mut events = host.core().subscribe();

    let stopped = host.core().stop_agent("shop/feat-x").await.unwrap();
    assert_eq!(agent_state(&stopped), None);
    let response = post_hook(
        &host,
        "shop/feat-x",
        &first,
        r#"{"hook_event_name":"UserPromptSubmit"}"#,
    )
    .await;
    assert!(status_line(&response).contains(" 401 "), "{response}");

    let started = host.core().start_agent("shop/feat-x").await.unwrap();
    // Only the first launch gets the first prompt.
    assert_eq!(
        agent_state(&started),
        Some(hooks(AgentStateView::NeedsInput))
    );
    let mut viewer = Viewer::attach(&host, "shop/feat-x").await;
    let second = viewer.bracketed("token").await;
    assert_ne!(first, second);
    assert_eq!(
        post_hook(
            &host,
            "shop/feat-x",
            &first,
            r#"{"hook_event_name":"Stop"}"#
        )
        .await
        .lines()
        .next()
        .map(|line| line.contains(" 401 ")),
        Some(true)
    );
    assert_eq!(
        viewer
            .post(r#"{"hook_event_name":"UserPromptSubmit"}"#)
            .await,
        "200"
    );
    assert_eq!(
        state_changes(&mut events, "shop/feat-x", Duration::from_millis(500)).await,
        [
            None,
            Some(hooks(AgentStateView::NeedsInput)),
            Some(hooks(AgentStateView::Working)),
        ]
    );
}

#[tokio::test]
async fn a_hook_event_posted_the_moment_the_agent_starts_is_taken() {
    let host = host().await;
    host.core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("claude-code", Some("go")),
        )
        .await
        .unwrap();
    Viewer::attach(&host, "shop/feat-x")
        .await
        .read_until(0, "ready")
        .await;
    host.core().stop_agent("shop/feat-x").await.unwrap();
    let first = host.dir.path().join("bin/claude.first");
    fs::write(&first, r#"{"hook_event_name":"UserPromptSubmit"}"#).unwrap();
    let mut events = host.core().subscribe();

    // A new conversation's launch writes the store, which waits here while the agent runs.
    let held = support::HeldStore::hold(&host);
    let (started, status) =
        tokio::join!(host.core().start_new_conversation("shop/feat-x"), async {
            let status = support::wait_for_file(&first.with_extension("first-status")).await;
            drop(held);
            status
        });

    assert_eq!(status, "200");
    assert_eq!(
        agent_state(&started.unwrap()),
        Some(hooks(AgentStateView::Working))
    );
    let mut changes = Vec::new();
    let _ = tokio::time::timeout(Duration::from_millis(500), async {
        while let Some(event) = events.next().await {
            match event {
                EventView::AgentStarted { session, .. } if session == "shop/feat-x" => {
                    changes.push("started".to_owned());
                }
                EventView::AgentStateChanged { session, state } if session == "shop/feat-x" => {
                    changes.push(format!("{state:?}"));
                }
                _ => {}
            }
        }
    })
    .await;
    assert_eq!(
        changes,
        [
            "started".to_owned(),
            format!("{:?}", Some(hooks(AgentStateView::Working)))
        ]
    );
}

#[tokio::test]
async fn a_launch_whose_store_write_fails_leaves_the_earlier_launch_as_it_was() {
    let host = host().await;
    host.core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("claude-code", Some("go")),
        )
        .await
        .unwrap();
    let viewer = Viewer::attach(&host, "shop/feat-x").await;
    viewer.type_line("exit 0").await;
    let done = Some(hooks(AgentStateView::Done));
    wait_for_state(&host, "shop/feat-x", done.clone(), Duration::from_secs(10)).await;
    let first = host.dir.path().join("bin/claude.first");
    fs::write(&first, r#"{"hook_event_name":"UserPromptSubmit"}"#).unwrap();
    // The write that records a new conversation's launch fails, once the agent has run.
    rusqlite::Connection::open(host.home().join("dailies.db"))
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse_launch BEFORE UPDATE OF agent_launched ON sessions \
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
        )
        .unwrap();
    let mut events = host.core().subscribe();

    let held = support::HeldStore::hold(&host);
    let (started, ()) = tokio::join!(host.core().start_new_conversation("shop/feat-x"), async {
        support::wait_for_file(&first.with_extension("first-status")).await;
        drop(held);
    });

    assert!(started.is_err());
    assert_eq!(state_of(&host, "shop/feat-x").await, done);
    assert_eq!(
        state_changes(&mut events, "shop/feat-x", Duration::from_millis(500)).await,
        []
    );
    let token = fs::read_to_string(first.with_extension("first-token")).unwrap();
    let response = post_hook(
        &host,
        "shop/feat-x",
        &token,
        r#"{"hook_event_name":"UserPromptSubmit"}"#,
    )
    .await;
    assert!(status_line(&response).contains(" 401 "), "{response}");
}

#[tokio::test]
async fn stopping_the_session_clears_its_agent_state() {
    let host = host().await;
    host.core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("fake", Some("go")),
        )
        .await
        .unwrap();

    let stopped = host.core().stop_session("shop/feat-x").await.unwrap();

    assert_eq!(agent_state(&stopped), None);
}

#[tokio::test]
async fn an_agent_without_hooks_gets_a_guessed_state_and_no_hook_token() {
    let host = host().await;
    let mut events = host.core().subscribe();

    let session = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::with_agent("fake", None))
        .await
        .unwrap();
    assert_eq!(
        agent_state(&session),
        Some(guess(AgentStateView::NeedsInput))
    );
    let mut viewer = Viewer::attach(&host, "shop/feat-x").await;
    assert_eq!(viewer.bracketed("token").await, "");

    // Its first output makes it working, then it goes quiet.
    wait_for_state(
        &host,
        "shop/feat-x",
        Some(guess(AgentStateView::NeedsInput)),
        Duration::from_secs(10),
    )
    .await;
    assert_eq!(
        state_changes(&mut events, "shop/feat-x", Duration::from_millis(100)).await,
        [
            Some(guess(AgentStateView::NeedsInput)),
            Some(guess(AgentStateView::Working)),
            Some(guess(AgentStateView::NeedsInput)),
        ]
    );

    viewer.type_line("exit 0").await;
    wait_for_state(
        &host,
        "shop/feat-x",
        Some(guess(AgentStateView::Done)),
        Duration::from_secs(10),
    )
    .await;
}

#[tokio::test]
async fn an_agent_without_hooks_that_exits_with_an_error_code_is_in_error() {
    let host = host().await;
    host.core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("fake", Some("go")),
        )
        .await
        .unwrap();
    let viewer = Viewer::attach(&host, "shop/feat-x").await;

    viewer.type_line("exit 3").await;

    wait_for_state(
        &host,
        "shop/feat-x",
        Some(guess(AgentStateView::Error)),
        Duration::from_secs(10),
    )
    .await;
}

#[tokio::test]
async fn a_session_without_an_agent_has_no_agent_state() {
    let host = host().await;

    let session = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert!(session.agent.is_none());
}

/// The sessions the overview lists as needing input, in its order.
async fn needing_input(host: &TestHost) -> Vec<(String, String)> {
    host.core()
        .overview()
        .await
        .unwrap()
        .needing_input
        .into_iter()
        .map(|entry| (entry.session, entry.message))
        .collect()
}

#[tokio::test]
async fn sessions_that_need_input_are_listed_oldest_first_until_they_work_again() {
    let host = host().await;
    let mut viewers = Vec::new();
    for branch in ["feat-a", "feat-b"] {
        host.core()
            .create_session(
                "shop",
                branch,
                &SessionChoices::with_agent("claude-code", Some("go")),
            )
            .await
            .unwrap();
        let mut viewer = Viewer::attach(&host, &format!("shop/{branch}")).await;
        viewer.read_until(0, "ready").await;
        viewers.push(viewer);
    }
    let permission = r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash"}"#;
    let working = r#"{"hook_event_name":"PostToolUse","tool_name":"Bash"}"#;
    assert_eq!(needing_input(&host).await, []);

    assert_eq!(viewers[1].post(permission).await, "200");
    assert_eq!(viewers[0].post(permission).await, "200");

    assert_eq!(
        needing_input(&host).await,
        [
            (
                "shop/feat-b".to_owned(),
                "shop / feat-b — Claude Code needs your input".to_owned()
            ),
            (
                "shop/feat-a".to_owned(),
                "shop / feat-a — Claude Code needs your input".to_owned()
            ),
        ]
    );
    let overview = host.core().overview().await.unwrap();
    let row = &overview.projects[0].sessions[0];
    assert_eq!(
        (row.agent.as_str(), row.state.label.as_str()),
        ("Claude Code", "Needs input")
    );

    assert_eq!(viewers[1].post(working).await, "200");

    let left: Vec<String> = needing_input(&host)
        .await
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    assert_eq!(left, ["shop/feat-a"]);
}

#[tokio::test]
async fn a_guessed_need_for_input_says_the_agent_may_need_it() {
    let host = host().await;
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::with_agent("fake", None))
        .await
        .unwrap();
    let mut viewer = Viewer::attach(&host, "shop/feat-x").await;
    viewer.read_until(0, "ready").await;

    // It goes quiet after its output, so it is guessed to need input again.
    let entry = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let overview = host.core().overview().await.unwrap();
            if let Some(entry) = overview.needing_input.into_iter().next() {
                return entry;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the session was never listed as needing input");
    assert!(entry.guess);
    assert_eq!(entry.message, "shop / feat-x — Fake may need your input");
}

#[tokio::test]
async fn codex_is_guessed_until_its_hooks_report_then_its_hooks_own_its_state() {
    let host = host().await;
    let session = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::with_agent("codex", None))
        .await
        .unwrap();
    assert_eq!(
        agent_state(&session),
        Some(guess(AgentStateView::NeedsInput))
    );
    let mut viewer = Viewer::attach(&host, "shop/feat-x").await;
    viewer.read_until(0, "ready").await;

    // Its conversation alone says nothing of its state: the user may trust that hook only.
    viewer
        .post(r#"{"hook_event_name":"SessionStart","session_id":"01a22cce-ff15-7c43-954b-ee43cdfd828d","source":"startup"}"#)
        .await;
    wait_for_state(
        &host,
        "shop/feat-x",
        Some(guess(AgentStateView::NeedsInput)),
        Duration::from_secs(10),
    )
    .await;

    viewer
        .post(r#"{"hook_event_name":"UserPromptSubmit","turn_id":"t1","prompt":"go"}"#)
        .await;
    assert_eq!(
        state_of(&host, "shop/feat-x").await,
        Some(hooks(AgentStateView::Working))
    );

    // The heuristics stopped: going quiet no longer makes it guessed to need input.
    tokio::time::sleep(heuristics::QUIET + Duration::from_secs(1)).await;
    assert_eq!(
        state_of(&host, "shop/feat-x").await,
        Some(hooks(AgentStateView::Working))
    );

    let steps = [
        (
            r#"{"hook_event_name":"PermissionRequest","turn_id":"t1","tool_name":"Bash"}"#,
            AgentStateView::NeedsInput,
        ),
        (
            r#"{"hook_event_name":"PostToolUse","turn_id":"t1","tool_name":"Bash"}"#,
            AgentStateView::Working,
        ),
        (
            r#"{"hook_event_name":"SubagentStop","turn_id":"t1","agent_id":"a1"}"#,
            AgentStateView::Working,
        ),
        (
            r#"{"hook_event_name":"Stop","turn_id":"t1"}"#,
            AgentStateView::Done,
        ),
    ];
    for (hook, expected) in steps {
        viewer.post(hook).await;
        assert_eq!(
            state_of(&host, "shop/feat-x").await,
            Some(hooks(expected)),
            "{hook}"
        );
    }

    viewer.type_line("exit 0").await;
    wait_for_state(
        &host,
        "shop/feat-x",
        Some(hooks(AgentStateView::Done)),
        Duration::from_secs(10),
    )
    .await;
}

#[tokio::test]
async fn codex_whose_hooks_never_report_is_guessed_until_it_exits() {
    let host = host().await;
    host.core()
        .create_session(
            "shop",
            "feat-x",
            &SessionChoices::with_agent("codex", Some("fix the cart")),
        )
        .await
        .unwrap();
    let viewer = Viewer::attach(&host, "shop/feat-x").await;

    // It goes quiet after its first output, so it is guessed to need input.
    wait_for_state(
        &host,
        "shop/feat-x",
        Some(guess(AgentStateView::NeedsInput)),
        Duration::from_secs(10),
    )
    .await;

    viewer.type_line("exit 0").await;
    wait_for_state(
        &host,
        "shop/feat-x",
        Some(guess(AgentStateView::Done)),
        Duration::from_secs(10),
    )
    .await;
}
