//! Resuming a session's agent's conversation (AG-7, SE-7): every launch after the first
//! resumes the current conversation the way the agent definition's resume argument says,
//! and Start new conversation makes a new one the current one.
//!
//! The built-in agents here are stand-ins on the PATH of the host's login shell. Each
//! writes the arguments of every launch to a file, one line each, then runs until it is
//! stopped or reads `exit`. The stand-in Codex also runs the hook it was given, as Codex
//! does when it starts or resumes a conversation, when it reads `report`.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dailies_core::api::{ErrorKind, NewAgent, ProjectChoices, TerminalKind};
use dailies_core::host::{Host, HostOptions, LoginShell};
use dailies_core::view_models::{PromptArgumentView, ResumeArgumentView, TerminalRunView};
use support::TestHost;

/// A stand-in agent that appends its `CLAUDE*` variables to `<launches>/<name>.env`, then a
/// line to `<launches>/<name>`: `token` when it got a hook token, then its arguments, each in
/// brackets. Then it runs until it reads `exit`. The line comes last because `launches`
/// waits for it: once it is there, so are the variables.
fn fake_agent(launches: &Path, name: &str) -> String {
    format!(
        r#"#!/bin/sh
line="${{DAILIES_HOOK_TOKEN:+token}}"
for arg in "$@"; do line="$line [$arg]"; done
env | grep '^CLAUDE' | sort >> '{launches}.env'
printf '%s\n' "$line" >> '{launches}'
while IFS= read -r input; do
  [ "$input" = exit ] && exit 0
done
"#,
        launches = launches.join(name).display()
    )
}

/// A stand-in Codex: it writes its launch line as [`fake_agent`]'s do, then runs until it
/// reads `exit`. `report <id>` runs the command of the `SessionStart` hook its `-c`
/// argument gave it, unescaped from its TOML string, with a `SessionStart` input for the
/// conversation `id`, as Codex does, then appends `id` to `<launches>/codex.reports`. `report-to <slug> <id>` does the same
/// with the hook route of the session `shop/<slug>` instead of its own. When
/// `<launches>/codex.first` holds an id, it reports that one the moment it starts, as Codex
/// does when it starts a conversation, after writing `<launches>/codex.first-sent`, and
/// removes it.
fn fake_codex(launches: &Path) -> String {
    format!(
        r#"#!/bin/sh
line="${{DAILIES_HOOK_TOKEN:+token}}"
hook=''
for arg in "$@"; do
  case "$arg" in
    hooks.SessionStart=*)
      hook=$(printf '%s' "$arg" | sed -n 's/.*command="\(.*\)",timeout=.*/\1/p' |
        sed 's/\\"/"/g; s/\\\\/\\/g')
      ;;
  esac
  line="$line [$arg]"
done
printf '%s\n' "$line" >> '{launches}'
run_hook() {{
  printf '{{"hook_event_name":"SessionStart","session_id":"%s","source":"startup"}}' "$1" |
    sh -c "$hook"
  printf '%s\n' "$1" >> '{launches}.reports'
}}
if [ -f '{launches}.first' ]; then
  first=$(cat '{launches}.first')
  rm -f '{launches}.first'
  : > '{launches}.first-sent'
  run_hook "$first"
fi
while IFS= read -r input; do
  case "$input" in
    exit) exit 0 ;;
    report-to\ *)
      set -- ${{input#report-to }}
      DAILIES_HOOK_URL=$(printf '%s' "$DAILIES_HOOK_URL" | sed "s#/shop/[^/]*/agent/#/shop/$1/agent/#") run_hook "$2"
      ;;
    report\ *) run_hook "${{input#report }}" ;;
  esac
done
"#,
        launches = launches.join("codex").display()
    )
}

fn script(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// How to run a host on `dir` whose login shell puts the stand-in built-in agents first on
/// the `PATH`. The shell also has the variables a Claude Code session gives the commands it
/// runs, as a host started from one inherits them, plus a setting of the user's own.
fn options(dir: &Path) -> HostOptions {
    let mut options = support::options(&dir.join("home"));
    options.login_shell = Some(LoginShell::new(dir.join("login-shell")));
    options
}

/// A host with the stand-in built-in agents, the custom agent `fake` without a resume
/// argument, and the project `shop`.
async fn host() -> TestHost {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    let launches = dir.path().join("launches");
    fs::create_dir_all(&launches).unwrap();
    for command in ["claude", "gemini", "opencode", "fake-agent"] {
        script(&bin.join(command), &fake_agent(&launches, command));
    }
    script(&bin.join("codex"), &fake_codex(&launches));
    script(
        &dir.path().join("login-shell"),
        &format!(
            "#!/bin/sh\n[ \"$1\" = -l ] && [ \"$2\" = -c ] || exit 64\nexport PATH='{}':\"$PATH\"\nexport CLAUDECODE=1 CLAUDE_CODE_SESSION_ID=parent CLAUDE_CODE_CHILD_SESSION=1 CLAUDE_CODE_ENTRYPOINT=cli CLAUDE_PID=1\nexport CLAUDE_CONFIG_DIR=/claude-config\nshift\nexec /bin/sh \"$@\"\n",
            bin.canonicalize().unwrap().display()
        ),
    );
    let host = TestHost {
        host: Host::start(options(dir.path())).await.unwrap(),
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
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    host
}

/// Shuts `host` down and starts it again on the same home and login shell.
async fn restart(host: TestHost) -> TestHost {
    let TestHost { host, dir } = host;
    host.shutdown().await;
    TestHost {
        host: Host::start(options(dir.path())).await.unwrap(),
        dir,
    }
}

fn launches_file(host: &TestHost, command: &str) -> PathBuf {
    host.dir.path().join("launches").join(command)
}

/// The arguments of each launch of `command` once there have been `count`, waiting up to
/// ten seconds, without the `--settings` and `-c` that point the agents' hooks at Dailies.
async fn launches(host: &TestHost, command: &str, count: usize) -> Vec<Vec<String>> {
    let file = launches_file(host, command);
    for _ in 0..200 {
        let text = fs::read_to_string(&file).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        if lines.len() >= count {
            assert_eq!(lines.len(), count, "{text}");
            return lines.into_iter().map(arguments).collect();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!(
        "{command} never launched {count} times: {:?}",
        fs::read_to_string(&file)
    );
}

/// The arguments of a launch line, `[token] [a] [b]`, without `--settings` or `-c` and
/// their values.
fn arguments(line: &str) -> Vec<String> {
    let all: Vec<String> = line
        .trim_start_matches("token")
        .strip_prefix(" [")
        .map(|rest| {
            rest.trim_end_matches(']')
                .split("] [")
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut kept = Vec::new();
    let mut all = all.into_iter();
    while let Some(argument) = all.next() {
        if argument == "--settings" || argument == "-c" {
            all.next();
        } else {
            kept.push(argument);
        }
    }
    kept
}

/// Creates a single session of `shop` whose agent `agent` names starts with `prompt`, and
/// returns its reference.
async fn create(host: &TestHost, agent: &str, prompt: &str) -> String {
    let session = host
        .core()
        .create_single_session("shop", agent, Some(prompt), true)
        .await
        .unwrap();
    session.reference()
}

/// Stops the session's agent, waiting until it has exited.
async fn stop(host: &TestHost, session: &str) {
    host.core().stop_agent(session).await.unwrap();
    wait_for_exit(host, session).await;
}

async fn wait_for_exit(host: &TestHost, session: &str) {
    for _ in 0..200 {
        let view = host.core().session(session).await.unwrap();
        if matches!(view.agent.unwrap().run, TerminalRunView::Exited { .. }) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the agent of {session} never exited");
}

fn is_uuid(text: &str) -> bool {
    let lengths: Vec<usize> = text.split('-').map(str::len).collect();
    lengths == [8, 4, 4, 4, 12]
        && text
            .chars()
            .all(|c| c == '-' || c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// The conversation id the first launch gave Claude Code.
fn session_id(launch: &[String]) -> String {
    assert_eq!(launch[0], "--session-id", "{launch:?}");
    assert!(is_uuid(&launch[1]), "{launch:?}");
    launch[1].clone()
}

#[tokio::test]
async fn claude_code_resumes_the_conversation_its_first_launch_started_by_its_id() {
    let host = host().await;
    let session = create(&host, "claude-code", "fix the bug").await;
    let first = launches(&host, "claude", 1).await;
    let id = session_id(&first[0]);
    assert_eq!(first[0][2..], ["fix the bug"]);

    stop(&host, &session).await;
    let started = host.core().start_agent(&session).await.unwrap();

    let all = launches(&host, "claude", 2).await;
    assert_eq!(all[1], ["--resume", id.as_str()]);
    let agent = started.agent.unwrap();
    assert!(agent.resumes, "{agent:?}");
    host.host.shutdown().await;
}

#[tokio::test]
async fn after_a_host_restart_claude_code_resumes_the_same_conversation() {
    let host = host().await;
    let session = create(&host, "claude-code", "fix the bug").await;
    let id = session_id(&launches(&host, "claude", 1).await[0]);

    let host = restart(host).await;
    host.core().start_agent(&session).await.unwrap();

    let all = launches(&host, "claude", 2).await;
    assert_eq!(all[1], ["--resume", id.as_str()]);
    host.host.shutdown().await;
}

#[tokio::test]
async fn claude_code_launched_before_its_id_was_recorded_resumes_the_latest_conversation() {
    let host = host().await;
    let session = create(&host, "claude-code", "fix the bug").await;
    launches(&host, "claude", 1).await;
    // As a session launched before Dailies recorded conversation ids is stored.
    rusqlite::Connection::open(host.home().join("dailies.db"))
        .unwrap()
        .execute("UPDATE sessions SET agent_conversation = NULL", [])
        .unwrap();
    let host = restart(host).await;

    host.core().start_agent(&session).await.unwrap();

    let all = launches(&host, "claude", 2).await;
    assert_eq!(all[1], ["--continue"]);
    host.host.shutdown().await;
}

/// The slug of the session `reference` names.
fn slug(reference: &str) -> &str {
    reference.split_once('/').unwrap().1
}

/// Makes the stand-in Codex of `session` run its hook as Codex does when it starts or
/// resumes the conversation `id`, and waits until the hook has run. With `to`, the hook
/// posts to the hook route of the session `shop/<to>` instead of its own.
async fn report(host: &TestHost, session: &str, id: &str, to: Option<&str>) {
    let reports = host.dir.path().join("launches").join("codex.reports");
    let count = || {
        fs::read_to_string(&reports)
            .unwrap_or_default()
            .lines()
            .count()
    };
    let before = count();
    let terminal = host
        .core()
        .attach_terminal(session, TerminalKind::Agent)
        .await
        .unwrap();
    let line = match to {
        Some(slug) => format!("report-to {slug} {id}\r"),
        None => format!("report {id}\r"),
    };
    terminal.input().write(line.as_bytes()).await.unwrap();
    for _ in 0..200 {
        if count() > before {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the hook of {session} never ran");
}

const FIRST: &str = "01a22cce-ff15-7c43-954b-ee43cdfd828d";
const SECOND: &str = "01a22cd0-0e9b-7f61-bd86-3db7b0f7f580";
const THIRD: &str = "01a22cd8-b9f2-70b3-b97a-12407a1cb399";

#[tokio::test]
async fn codex_single_sessions_in_one_checkout_each_resume_the_conversation_they_reported() {
    let host = host().await;
    let one = create(&host, "codex", "fix the bug").await;
    launches(&host, "codex", 1).await;
    let two = create(&host, "codex", "add the feature").await;
    let first = launches(&host, "codex", 2).await;
    assert_eq!(first, [vec!["fix the bug"], vec!["add the feature"]]);
    report(&host, &one, FIRST, None).await;
    report(&host, &two, SECOND, None).await;
    stop(&host, &one).await;
    stop(&host, &two).await;

    host.core().start_agent(&one).await.unwrap();
    launches(&host, "codex", 3).await;
    host.core().start_agent(&two).await.unwrap();

    let all = launches(&host, "codex", 4).await;
    assert_eq!(all[2], ["resume", FIRST]);
    assert_eq!(all[3], ["resume", SECOND]);
    let text = fs::read_to_string(launches_file(&host, "codex")).unwrap();
    assert!(
        text.lines().all(|line| line.starts_with("token ")),
        "every launch gets a hook token: {text}"
    );

    let host = restart(host).await;
    host.core().start_agent(&two).await.unwrap();
    assert_eq!(launches(&host, "codex", 5).await[4], ["resume", SECOND]);
    host.host.shutdown().await;
}

#[tokio::test]
async fn codex_resumes_the_conversation_it_reported_last_as_after_new_inside_it() {
    let host = host().await;
    let session = create(&host, "codex", "fix the bug").await;
    launches(&host, "codex", 1).await;
    report(&host, &session, FIRST, None).await;
    report(&host, &session, SECOND, None).await;
    stop(&host, &session).await;

    host.core().start_agent(&session).await.unwrap();

    assert_eq!(launches(&host, "codex", 2).await[1], ["resume", SECOND]);
    host.host.shutdown().await;
}

#[tokio::test]
async fn codex_without_a_reported_conversation_opens_its_picker_then_resumes_the_one_picked() {
    let host = host().await;
    let session = create(&host, "codex", "fix the bug").await;
    launches(&host, "codex", 1).await;
    stop(&host, &session).await;

    host.core().start_agent(&session).await.unwrap();
    assert_eq!(launches(&host, "codex", 2).await[1], ["resume"]);
    report(&host, &session, FIRST, None).await;
    stop(&host, &session).await;
    host.core().start_agent(&session).await.unwrap();

    assert_eq!(launches(&host, "codex", 3).await[2], ["resume", FIRST]);
    host.host.shutdown().await;
}

#[tokio::test]
async fn start_new_conversation_for_codex_resumes_the_one_it_reports_next() {
    let host = host().await;
    let session = create(&host, "codex", "fix the bug").await;
    launches(&host, "codex", 1).await;
    report(&host, &session, FIRST, None).await;
    stop(&host, &session).await;

    host.core().start_new_conversation(&session).await.unwrap();
    assert_eq!(launches(&host, "codex", 2).await[1], Vec::<String>::new());
    report(&host, &session, SECOND, None).await;
    stop(&host, &session).await;
    host.core().start_agent(&session).await.unwrap();

    assert_eq!(launches(&host, "codex", 3).await[2], ["resume", SECOND]);
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_conversation_codex_reports_the_moment_it_starts_is_the_one_it_resumes() {
    let host = host().await;
    let session = create(&host, "codex", "fix the bug").await;
    launches(&host, "codex", 1).await;
    report(&host, &session, FIRST, None).await;
    stop(&host, &session).await;
    let codex = launches_file(&host, "codex");
    fs::write(codex.with_extension("first"), SECOND).unwrap();

    // A new conversation's launch writes the store, which waits here while Codex starts
    // and reports. A hook the route refuses is answered at once, which ends the wait; one
    // it takes waits behind the launch's store write, so the wait ends after a second.
    let held = support::HeldStore::hold(&host);
    let reports = codex.with_extension("reports");
    let (started, ()) = tokio::join!(host.core().start_new_conversation(&session), async {
        support::wait_for_file_until(&codex.with_extension("first-sent"), |_| true).await;
        let _ = tokio::time::timeout(Duration::from_secs(1), async {
            while fs::read_to_string(&reports)
                .unwrap_or_default()
                .lines()
                .count()
                < 2
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        drop(held);
    });
    started.unwrap();
    support::wait_for_file_until(&reports, |text| text.lines().count() == 2).await;
    stop(&host, &session).await;
    host.core().start_agent(&session).await.unwrap();

    assert_eq!(launches(&host, "codex", 3).await[2], ["resume", SECOND]);
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_codex_hook_token_reports_only_the_conversation_of_its_own_session() {
    let host = host().await;
    let one = create(&host, "codex", "fix the bug").await;
    launches(&host, "codex", 1).await;
    let two = create(&host, "codex", "add the feature").await;
    launches(&host, "codex", 2).await;
    report(&host, &one, FIRST, None).await;

    report(&host, &two, THIRD, Some(slug(&one))).await;
    stop(&host, &one).await;
    host.core().start_agent(&one).await.unwrap();

    assert_eq!(launches(&host, "codex", 3).await[2], ["resume", FIRST]);
    host.host.shutdown().await;
}

/// How a built-in agent that takes a conversation id is launched.
struct ById {
    agent: &'static str,
    command: &'static str,
    /// The arguments that send the first prompt `fix the bug`.
    first_prompt: [&'static str; 2],
    start_flag: &'static str,
    resume_flag: &'static str,
    /// What goes before the id.
    prefix: &'static str,
}

/// The built-in `gemini-cli` and `opencode`.
const BY_ID: [ById; 2] = [
    ById {
        agent: "gemini-cli",
        command: "gemini",
        first_prompt: ["-i", "fix the bug"],
        start_flag: "--session-id",
        resume_flag: "--resume",
        prefix: "",
    },
    ById {
        agent: "opencode",
        command: "opencode",
        first_prompt: ["--prompt", "fix the bug"],
        start_flag: "--session",
        resume_flag: "--session",
        prefix: "ses_",
    },
];

/// The conversation id a launch gave the agent after `start_flag`, with `prefix` before
/// it, sent with the `first_prompt` arguments. Returns the id as the agent got it.
fn started_with(
    launch: &[String],
    start_flag: &str,
    prefix: &str,
    first_prompt: [&str; 2],
) -> String {
    assert_eq!(launch.len(), 4, "{launch:?}");
    assert_eq!(launch[0], start_flag, "{launch:?}");
    let id = launch[1].strip_prefix(prefix).unwrap();
    assert!(is_uuid(id), "{launch:?}");
    assert_eq!(
        launch[2..],
        first_prompt,
        "the first prompt is sent once: {launch:?}"
    );
    launch[1].clone()
}

#[tokio::test]
async fn gemini_cli_and_opencode_single_sessions_in_one_checkout_each_resume_their_own() {
    for ById {
        agent,
        command,
        first_prompt,
        start_flag,
        resume_flag,
        prefix,
    } in BY_ID
    {
        let host = host().await;
        let one = create(&host, agent, "fix the bug").await;
        launches(&host, command, 1).await;
        let two = create(&host, agent, "fix the bug").await;
        let started = launches(&host, command, 2).await;
        let first_id = started_with(&started[0], start_flag, prefix, first_prompt);
        let second_id = started_with(&started[1], start_flag, prefix, first_prompt);
        assert_ne!(first_id, second_id, "{agent}");
        stop(&host, &one).await;
        stop(&host, &two).await;

        host.core().start_agent(&one).await.unwrap();
        launches(&host, command, 3).await;
        host.core().start_agent(&two).await.unwrap();

        let all = launches(&host, command, 4).await;
        assert_eq!(all[2], [resume_flag, first_id.as_str()], "{agent}");
        assert_eq!(all[3], [resume_flag, second_id.as_str()], "{agent}");

        let host = restart(host).await;
        host.core().start_agent(&two).await.unwrap();
        let all = launches(&host, command, 5).await;
        assert_eq!(all[4], [resume_flag, second_id.as_str()], "{agent}");
        host.host.shutdown().await;
    }
}

#[tokio::test]
async fn gemini_cli_and_opencode_launched_before_their_id_was_recorded_resume_the_latest() {
    let host = host().await;
    let cases = [
        ("gemini-cli", "gemini", vec!["--resume", "latest"]),
        ("opencode", "opencode", vec!["--continue"]),
    ];
    let mut sessions = Vec::new();
    for (agent, command, _) in &cases {
        sessions.push(create(&host, agent, "fix the bug").await);
        launches(&host, command, 1).await;
    }
    // As a session launched before Dailies recorded conversation ids is stored.
    rusqlite::Connection::open(host.home().join("dailies.db"))
        .unwrap()
        .execute("UPDATE sessions SET agent_conversation = NULL", [])
        .unwrap();
    let host = restart(host).await;

    for ((agent, command, latest), session) in cases.iter().zip(&sessions) {
        host.core().start_agent(session).await.unwrap();
        assert_eq!(launches(&host, command, 2).await[1], *latest, "{agent}");
    }
    host.host.shutdown().await;
}

#[tokio::test]
async fn an_agent_that_exited_on_its_own_resumes_when_it_starts_again() {
    let host = host().await;
    let session = create(&host, "opencode", "fix the bug").await;
    let started = launches(&host, "opencode", 1).await;
    let terminal = host
        .core()
        .attach_terminal(&session, TerminalKind::Agent)
        .await
        .unwrap();
    terminal.input().write(b"exit\r").await.unwrap();
    wait_for_exit(&host, &session).await;

    host.core().start_agent(&session).await.unwrap();

    assert_eq!(launches(&host, "opencode", 2).await[1], started[0][..2]);
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_custom_agent_without_a_resume_argument_starts_fresh_every_time() {
    let host = host().await;
    let session = create(&host, "fake", "fix the bug").await;
    launches(&host, "fake-agent", 1).await;
    stop(&host, &session).await;

    host.core().start_agent(&session).await.unwrap();

    assert_eq!(
        launches(&host, "fake-agent", 2).await,
        [vec!["fix the bug"], Vec::<&str>::new()]
    );
    let agent = host.core().session(&session).await.unwrap().agent.unwrap();
    assert!(!agent.resumes, "{agent:?}");
    host.host.shutdown().await;
}

#[tokio::test]
async fn start_new_conversation_starts_a_fresh_one_that_the_next_resume_resumes() {
    let host = host().await;
    let session = create(&host, "claude-code", "fix the bug").await;
    let first = session_id(&launches(&host, "claude", 1).await[0]);
    stop(&host, &session).await;

    host.core().start_new_conversation(&session).await.unwrap();
    let fresh = launches(&host, "claude", 2).await;
    let second = session_id(&fresh[1]);
    assert_eq!(
        fresh[1].len(),
        2,
        "the first prompt was sent again: {fresh:?}"
    );
    assert_ne!(second, first);
    stop(&host, &session).await;
    host.core().start_agent(&session).await.unwrap();

    let all = launches(&host, "claude", 3).await;
    assert_eq!(all[2], ["--resume", second.as_str()]);
    host.host.shutdown().await;
}

#[tokio::test]
async fn start_new_conversation_without_resuming_for_an_agent_that_resumes_the_latest() {
    let host = host().await;
    let fake = host.dir.path().join("bin/fake-agent");
    host.core()
        .add_agent(NewAgent {
            name: "Latest".to_owned(),
            command: fake.display().to_string(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::Positional,
            resume: ResumeArgumentView::Latest {
                arguments: vec!["--continue".to_owned()],
            },
        })
        .await
        .unwrap();
    let session = create(&host, "latest", "fix the bug").await;
    launches(&host, "fake-agent", 1).await;
    stop(&host, &session).await;
    host.core().start_agent(&session).await.unwrap();
    launches(&host, "fake-agent", 2).await;
    stop(&host, &session).await;

    host.core().start_new_conversation(&session).await.unwrap();

    let all = launches(&host, "fake-agent", 3).await;
    assert_eq!(all[1], ["--continue"]);
    assert_eq!(all[2], Vec::<String>::new());
    host.host.shutdown().await;
}

#[tokio::test]
async fn start_new_conversation_for_opencode_gives_the_new_one_its_own_id() {
    let host = host().await;
    let session = create(&host, "opencode", "fix the bug").await;
    let first = launches(&host, "opencode", 1).await[0][1].clone();
    stop(&host, &session).await;

    host.core().start_new_conversation(&session).await.unwrap();
    let fresh = launches(&host, "opencode", 2).await[1].clone();
    stop(&host, &session).await;
    host.core().start_agent(&session).await.unwrap();

    assert_eq!(fresh.len(), 2, "the first prompt was sent again: {fresh:?}");
    assert_eq!(fresh[0], "--session");
    assert!(fresh[1].starts_with("ses_"), "{fresh:?}");
    assert_ne!(fresh[1], first);
    assert_eq!(launches(&host, "opencode", 3).await[2], fresh);
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_session_offers_resume_and_a_new_conversation_once_its_agent_launched_and_stopped() {
    let host = host().await;
    let created = host
        .core()
        .create_single_session("shop", "claude-code", Some("fix the bug"), true)
        .await
        .unwrap();
    let session = created.reference();
    launches(&host, "claude", 1).await;
    let running = host.core().session(&session).await.unwrap().agent.unwrap();

    stop(&host, &session).await;

    let stopped = host.core().session(&session).await.unwrap().agent.unwrap();
    let created = created.agent.unwrap();
    assert!(
        !created.resumes,
        "the first launch resumes nothing: {created:?}"
    );
    assert!(!running.can_start_new_conversation, "{running:?}");
    assert!(stopped.resumes, "{stopped:?}");
    assert!(stopped.can_start_new_conversation, "{stopped:?}");
    host.host.shutdown().await;
}

#[tokio::test]
async fn hooks_and_the_hook_token_come_with_a_resumed_launch() {
    let host = host().await;
    let session = create(&host, "claude-code", "fix the bug").await;
    launches(&host, "claude", 1).await;
    stop(&host, &session).await;

    host.core().start_agent(&session).await.unwrap();
    launches(&host, "claude", 2).await;

    let text = fs::read_to_string(launches_file(&host, "claude")).unwrap();
    let resumed = text.lines().nth(1).unwrap();
    assert!(resumed.starts_with("token "), "{resumed}");
    assert!(resumed.contains(" [--settings] "), "{resumed}");
    host.host.shutdown().await;
}

#[tokio::test]
async fn an_agent_gets_none_of_the_claude_code_session_variables_its_host_inherited() {
    let host = host().await;
    // Claude Code launched as a child of another session saves no conversation, so it
    // could never be resumed.
    create(&host, "claude-code", "fix the bug").await;
    launches(&host, "claude", 1).await;

    let env = fs::read_to_string(host.dir.path().join("launches/claude.env")).unwrap();
    let names: Vec<&str> = env
        .lines()
        .filter_map(|line| line.split('=').next())
        .collect();

    for inherited in [
        "CLAUDECODE",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_CODE_CHILD_SESSION",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_PID",
    ] {
        assert!(
            !names.contains(&inherited),
            "{inherited} reached the agent: {env}"
        );
    }
    assert!(env.contains("CLAUDE_CONFIG_DIR=/claude-config\n"), "{env}");
    host.host.shutdown().await;
}

#[tokio::test]
async fn start_new_conversation_is_refused_while_the_agent_runs() {
    let host = host().await;
    let session = create(&host, "claude-code", "fix the bug").await;
    launches(&host, "claude", 1).await;

    let refused = host
        .core()
        .start_new_conversation(&session)
        .await
        .unwrap_err();

    assert_eq!(refused.kind, ErrorKind::Conflict, "{refused:?}");
    assert!(refused.message.contains("already running"), "{refused:?}");
    host.host.shutdown().await;
}
