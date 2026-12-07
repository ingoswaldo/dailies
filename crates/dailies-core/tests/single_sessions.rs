//! Single sessions (SE-1, SE-5, SE-8): an agent working in the main checkout, on its
//! current branch, which Dailies creates and ends without changing anything there.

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

use dailies_core::api::{
    BeforeDelete, ErrorKind, Events, NewAgent, ProjectChoices, SessionChoices, Terminal,
    TerminalKind,
};
use dailies_core::view_models::{
    ColourFamily, EventView, OfferedOutcomeView, PromptArgumentView, ResumeArgumentView,
    SessionModeView, SessionOutcomeView, SessionView, TerminalOutputView, TerminalRunView,
};
use support::{TestHost, git};

/// The fake agent: prints its arguments and its folder, then echoes what it reads. It
/// changes nothing on disk.
const FAKE_AGENT: &str = r#"#!/bin/sh
printf 'args:'
for arg in "$@"; do printf ' [%s]' "$arg"; done
printf '\n'
printf 'pwd: %s\n' "$(pwd -P)"
printf 'ready\n'
while IFS= read -r line; do printf 'echo: %s\n' "$line"; done
"#;

/// A host with the fake agent, as the custom agent `fake` named `Fake`, whose first
/// prompt goes after `--prompt`, and the project `shop` on `main`. Returns the main
/// checkout.
async fn host_with_project() -> (TestHost, PathBuf) {
    let host = TestHost::start().await;
    add_agent(&host, "Fake", &write_fake_agent(&host)).await;
    let repo = host.repo("shop");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    (host, repo)
}

fn write_fake_agent(host: &TestHost) -> String {
    let file = host.dir.path().join("bin/fake-agent");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, FAKE_AGENT).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    file.display().to_string()
}

async fn add_agent(host: &TestHost, name: &str, command: &str) {
    host.core()
        .add_agent(NewAgent {
            name: name.to_owned(),
            command: command.to_owned(),
            arguments: vec!["--verbose".to_owned()],
            prompt: PromptArgumentView::Flag {
                flag: "--prompt".to_owned(),
            },
            resume: ResumeArgumentView::None,
        })
        .await
        .unwrap();
}

/// Creates a single session of `shop` with the fake agent and `prompt`.
async fn create(host: &TestHost, prompt: Option<&str>, acknowledge: bool) -> SessionView {
    host.core()
        .create_single_session("shop", "fake", prompt, acknowledge)
        .await
        .unwrap()
}

/// Everything about a main checkout a single session must leave as it is: every file
/// outside `.git` with its bytes, the branch, `git status` and `git stash list`.
#[derive(Debug, PartialEq, Eq)]
struct Checkout {
    files: BTreeMap<PathBuf, Vec<u8>>,
    branch: String,
    status: String,
    stashes: String,
    branches: Vec<String>,
}

impl Checkout {
    fn of(repo: &Path) -> Self {
        let mut files = BTreeMap::new();
        read_files(repo, repo, &mut files);
        Self {
            files,
            branch: git(repo, &["branch", "--show-current"]),
            status: support::status(repo),
            stashes: git(repo, &["stash", "list"]),
            branches: support::branches(repo),
        }
    }
}

fn read_files(root: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().is_some_and(|name| name == ".git") {
            continue;
        }
        if path.is_dir() {
            read_files(root, &path, files);
        } else {
            let relative = path.strip_prefix(root).unwrap().to_owned();
            files.insert(relative, fs::read(&path).unwrap());
        }
    }
}

/// Gives `repo` a stash entry, a staged change and an untracked file, so there is work in
/// progress a single session must not touch.
fn work_in_progress(repo: &Path) {
    fs::write(repo.join("README.md"), "# stashed\n").unwrap();
    git(repo, &["stash", "push", "--quiet"]);
    fs::write(repo.join("README.md"), "# staged\n").unwrap();
    git(repo, &["add", "README.md"]);
    fs::write(repo.join("notes.txt"), "untracked\n").unwrap();
}

/// What the agent terminal of `session` shows once the agent printed `ready`.
async fn agent_output(host: &TestHost, session: &str) -> String {
    let mut terminal: Terminal = host
        .core()
        .attach_terminal(session, TerminalKind::Agent)
        .await
        .unwrap();
    let mut read = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !String::from_utf8_lossy(&read).contains("ready") {
            match terminal.next().await {
                Some(TerminalOutputView::Bytes(bytes)) => read.extend_from_slice(&bytes),
                other => panic!("the agent ended before it was ready: {other:?}"),
            }
        }
    })
    .await
    .expect("the agent never printed `ready`");
    String::from_utf8_lossy(&read).into_owned()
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

fn pid(view: &SessionView) -> i32 {
    match view.agent.as_ref().map(|agent| &agent.run) {
        Some(TerminalRunView::Running { pid }) => i32::try_from(*pid).unwrap(),
        other => panic!("the agent isn't running: {other:?}"),
    }
}

#[tokio::test]
async fn creating_a_single_session_starts_its_agent_in_the_main_checkout_and_changes_nothing_there()
{
    let (host, repo) = host_with_project().await;
    work_in_progress(&repo);
    let before = Checkout::of(&repo);
    let mut events = host.core().subscribe();

    let session = create(&host, Some("fix the bug"), false).await;

    assert_eq!(session.reference(), "shop/fake-on-main");
    assert_eq!(session.name, "Fake on main");
    assert_eq!(session.mode, SessionModeView::Single);
    assert_eq!(session.branch, "main");
    assert_eq!(session.main_checkout.as_deref(), Some(repo.as_path()));
    assert_eq!(
        (
            &session.worktree,
            &session.base_branch,
            &session.status,
            &session.url
        ),
        (&None, &None, &None, &None)
    );
    assert!(session.processes.is_empty() && session.owned.is_empty());
    next_event(&mut events, |event| {
        matches!(event, EventView::SessionCreated { session } if session == "shop/fake-on-main")
    })
    .await;
    let output = agent_output(&host, "shop/fake-on-main").await;
    assert!(
        output.contains("args: [--verbose] [--prompt] [fix the bug]"),
        "{output}"
    );
    assert!(
        output.contains(&format!("pwd: {}", repo.display())),
        "{output}"
    );
    assert_eq!(Checkout::of(&repo), before);
    assert_eq!(support::worktrees(&repo), [repo.as_path()]);
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_single_session_on_a_detached_main_checkout_is_named_after_the_short_commit() {
    let (host, repo) = host_with_project().await;
    git(&repo, &["checkout", "--quiet", "--detach"]);
    let short = git(&repo, &["rev-parse", "--short", "HEAD"])
        .trim()
        .to_owned();

    let session = create(&host, None, false).await;

    assert_eq!(session.name, format!("Fake on {short}"));
    assert_eq!(session.branch, short);
    assert_eq!(session.slug, format!("fake-on-{short}"));
    host.host.shutdown().await;
}

#[tokio::test]
async fn an_unknown_or_undetected_agent_is_refused_and_nothing_is_created() {
    let (host, _repo) = host_with_project().await;
    add_agent(&host, "Gone", "/nonexistent/gone-agent").await;

    let unknown = host
        .core()
        .create_single_session("shop", "nobody", None, false)
        .await
        .unwrap_err();
    let undetected = host
        .core()
        .create_single_session("shop", "gone", None, false)
        .await
        .unwrap_err();

    assert_eq!(unknown.kind, ErrorKind::NotFound, "{unknown:?}");
    assert!(
        undetected.message.contains("isn't detected"),
        "{undetected:?}"
    );
    assert_eq!(host.core().sessions().await.unwrap(), []);
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_missing_or_non_git_main_checkout_is_refused_and_nothing_is_created() {
    let (host, repo) = host_with_project().await;
    let moved = repo.with_file_name("moved");
    fs::rename(&repo, &moved).unwrap();

    let missing = host
        .core()
        .create_single_session("shop", "fake", None, false)
        .await
        .unwrap_err();
    fs::rename(&moved, &repo).unwrap();
    fs::remove_dir_all(repo.join(".git")).unwrap();
    let not_git = host
        .core()
        .create_single_session("shop", "fake", None, false)
        .await
        .unwrap_err();

    assert_eq!(missing.kind, ErrorKind::Invalid, "{missing:?}");
    assert!(missing.message.contains("is missing"), "{missing:?}");
    assert_eq!(not_git.kind, ErrorKind::Invalid, "{not_git:?}");
    assert!(
        not_git.message.contains("no longer a git work tree"),
        "{not_git:?}"
    );
    assert_eq!(host.core().sessions().await.unwrap(), []);
    host.host.shutdown().await;
}

#[tokio::test]
async fn another_single_session_needs_the_active_one_acknowledged() {
    let (host, _repo) = host_with_project().await;
    let first = create(&host, None, false).await;
    host.core().stop_agent(&first.reference()).await.unwrap();

    let refused = host
        .core()
        .create_single_session("shop", "fake", None, false)
        .await
        .unwrap_err();
    let active = host.core().active_single_sessions("shop").await.unwrap();
    let second = create(&host, None, true).await;

    assert_eq!(refused.kind, ErrorKind::SingleSessionActive, "{refused:?}");
    assert!(refused.message.contains("shop/fake-on-main"), "{refused:?}");
    assert_eq!(host.core().sessions().await.unwrap().len(), 2);
    assert_eq!(active.len(), 1);
    assert_eq!(
        (
            active[0].session.as_str(),
            active[0].name.as_str(),
            active[0].agent.as_str()
        ),
        ("shop/fake-on-main", "Fake on main", "Fake")
    );
    assert!(
        !active[0].is_agent_running,
        "a stopped agent's session is still active"
    );
    assert_eq!(second.name, "Fake on main");
    assert!(
        second.slug.starts_with("fake-on-main-") && second.slug != first.slug,
        "{}",
        second.slug
    );
    host.host.shutdown().await;
}

#[tokio::test]
async fn worktree_sessions_are_never_active_single_sessions() {
    let (host, _repo) = host_with_project().await;
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(
        host.core().active_single_sessions("shop").await.unwrap(),
        []
    );
    create(&host, None, false).await;
    host.host.shutdown().await;
}

#[tokio::test]
async fn a_single_session_offers_only_end() {
    let (host, _repo) = host_with_project().await;

    let session = create(&host, None, false).await;

    let expected = [OfferedOutcomeView {
        outcome: SessionOutcomeView::End,
        disabled: None,
    }];
    assert_eq!(session.outcomes, expected);
    assert_eq!(host.core().sessions().await.unwrap()[0].outcomes, expected);
    host.host.shutdown().await;
}

#[tokio::test]
async fn ending_a_single_session_stops_its_agent_and_removes_it_leaving_the_main_checkout() {
    let (host, repo) = host_with_project().await;
    work_in_progress(&repo);
    let session = create(&host, Some("fix the bug"), false).await;
    agent_output(&host, "shop/fake-on-main").await;
    let before = Checkout::of(&repo);
    let agent = pid(&session);
    let mut events = host.core().subscribe();

    let ended = host.core().end_session("shop/fake-on-main").await.unwrap();

    assert_eq!(ended.session, "shop/fake-on-main");
    assert_eq!(ended.name, "Fake on main");
    assert!(!support::process_exists(agent), "the agent still runs");
    assert_eq!(host.core().sessions().await.unwrap(), []);
    next_event(&mut events, |event| {
        matches!(event, EventView::SessionEnded { session } if session == "shop/fake-on-main")
    })
    .await;
    assert_eq!(Checkout::of(&repo), before);
    host.host.shutdown().await;
}

#[tokio::test]
async fn end_refuses_a_worktree_session_and_stop_and_cut_refuse_a_single_one() {
    let (host, _repo) = host_with_project().await;
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    create(&host, None, false).await;

    let end = host.core().end_session("shop/feat-x").await.unwrap_err();
    let stop = host
        .core()
        .stop_session("shop/fake-on-main")
        .await
        .unwrap_err();
    let cut = host
        .core()
        .cut_session("shop/fake-on-main", BeforeDelete::Run)
        .await
        .unwrap_err();

    assert_eq!(end.kind, ErrorKind::Invalid, "{end:?}");
    assert!(
        end.message.contains("stop it") && end.message.contains("cut it"),
        "{end:?}"
    );
    for refused in [&stop, &cut] {
        assert_eq!(refused.kind, ErrorKind::Invalid, "{refused:?}");
        assert!(refused.message.contains("end"), "{refused:?}");
    }
    assert_eq!(host.core().sessions().await.unwrap().len(), 2);
    host.host.shutdown().await;
}

#[tokio::test]
async fn the_environment_calls_refuse_a_single_session_and_change_nothing() {
    let (host, repo) = host_with_project().await;
    let session = create(&host, None, false).await;
    let reference = session.reference();
    let before = Checkout::of(&repo);
    let core = host.core();

    let refusals = [
        ("start", core.start_session(&reference).await.map(drop)),
        ("stop", core.stop_session(&reference).await.map(drop)),
        ("restart", core.restart(&reference, None).await.map(drop)),
        ("logs", core.logs(&reference, None, None).await.map(drop)),
        (
            "cut",
            core.cut_session(&reference, BeforeDelete::Skip)
                .await
                .map(drop),
        ),
        ("cut losses", core.cut_losses(&reference).await.map(drop)),
    ];

    for (call, result) in refusals {
        let refused = result.expect_err(call);
        assert_eq!(refused.kind, ErrorKind::Invalid, "{call}: {refused:?}");
        assert!(
            refused.message.contains(
                "is a single session: it works in the main checkout, with no environment of its own"
            ),
            "{call}: {refused:?}"
        );
    }
    let after = core.session(&reference).await.unwrap();
    assert_eq!(pid(&after), pid(&session), "the agent was touched");
    assert_eq!(Checkout::of(&repo), before);
    host.host.shutdown().await;
}

#[tokio::test]
async fn after_a_host_restart_a_single_session_waits_for_its_agent_to_be_started_without_the_prompt()
 {
    let (host, _repo) = host_with_project().await;
    create(&host, Some("fix the bug"), false).await;
    agent_output(&host, "shop/fake-on-main").await;

    let host = host.restart().await;
    let restored = host.core().session("shop/fake-on-main").await.unwrap();
    let started = host.core().start_agent("shop/fake-on-main").await.unwrap();

    assert_eq!(
        restored.agent.as_ref().map(|agent| &agent.run),
        Some(&TerminalRunView::NotStarted)
    );
    pid(&started);
    let output = agent_output(&host, "shop/fake-on-main").await;
    assert!(output.contains("args: [--verbose]"), "{output}");
    assert!(
        !output.contains("--prompt"),
        "the first prompt was sent again: {output}"
    );
    host.host.shutdown().await;
}

#[tokio::test]
async fn the_overview_shows_a_single_session_in_the_main_checkout_without_a_url() {
    let (host, _repo) = host_with_project().await;
    create(&host, None, false).await;
    host.core().stop_agent("shop/fake-on-main").await.unwrap();

    let overview = host.core().overview().await.unwrap();

    let row = &overview.projects[0].sessions[0];
    assert_eq!(row.session, "shop/fake-on-main");
    assert_eq!(row.name, "Fake on main");
    assert_eq!(row.mode, "single");
    assert_eq!(row.detail, "Fake · in the main checkout");
    assert_eq!(row.url, None);
    assert_eq!(
        (row.state.label.as_str(), row.state.colour),
        ("Agent exited", ColourFamily::Grey)
    );
    host.host.shutdown().await;
}

#[tokio::test]
async fn quitting_lists_a_single_session_whose_agent_runs() {
    let (host, _repo) = host_with_project().await;
    create(&host, None, false).await;

    let running = host.core().quit_stops().await.unwrap();
    host.core().stop_agent("shop/fake-on-main").await.unwrap();
    let stopped = host.core().quit_stops().await.unwrap();

    let listed: Vec<String> = running
        .sessions
        .iter()
        .map(SessionView::reference)
        .collect();
    assert_eq!(listed, ["shop/fake-on-main"]);
    assert_eq!(stopped.sessions, []);
    host.host.shutdown().await;
}
