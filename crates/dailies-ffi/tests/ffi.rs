//! The exports, called as Swift calls them: a host started on a temporary `DAILIES_HOME`,
//! its core, and a listener.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use dailies_core::DailiesHome;
use dailies_core::api::NewAgent;
use dailies_core::client::ControlClient;
use dailies_core::view_models::{PromptArgumentView, ResumeArgumentView};
use dailies_ffi::{
    AgentStateView, BeforeDelete, BranchOutcome, ChangesKind, ColourFamily, CommitListingView,
    DailiesHost, ErrorKind, EventListener, EventView, FileListingView, HostError, KeepChoices,
    KeepOutcomeView, LogLineView, LogListener, LogSource, LossView, MergePlace, OfferedOutcome,
    ProjectChoices, SessionChoices, SessionOutcome, SessionStatus, SourcedStateView, StagingState,
    StateSourceView, TerminalKind, TerminalListener,
};
use tempfile::TempDir;

/// Starts a host on `home` with every port picked free.
async fn start(home: &Path) -> Result<Arc<DailiesHost>, HostError> {
    DailiesHost::start(Some(home.display().to_string()), Some(0), Some(0), false).await
}

#[tokio::test]
async fn a_second_host_fails_while_the_first_runs_and_starts_once_it_shut_down() {
    let dir = TempDir::new().unwrap();
    let home = dir.path().join("home");
    let first = start(&home).await.unwrap();

    let second = start(&home).await;
    assert!(
        matches!(second, Err(HostError::AlreadyRunning { pid: Some(pid), .. }) if pid == std::process::id()),
        "{second:?}"
    );

    assert_eq!(first.core().sessions().await.unwrap(), []);
    first.shutdown().await.unwrap();
    first.shutdown().await.unwrap();
    let third = start(&home).await.unwrap();
    third.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_core_fails_once_the_host_shut_down() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    host.shutdown().await.unwrap();
    assert!(core.sessions().await.is_err());
}

#[tokio::test]
async fn the_core_lists_what_quitting_stops() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    let repo = repo(&dir.path().join("worker"));
    core.add_project(repo.display().to_string(), ProjectChoices::default())
        .await
        .unwrap();
    core.create_session(
        "worker".to_owned(),
        "feat-x".to_owned(),
        SessionChoices::default(),
    )
    .await
    .unwrap();

    let stops = core.quit_stops().await.unwrap();

    let listed: Vec<_> = stops
        .sessions
        .iter()
        .map(|session| (session.project.as_str(), session.slug.as_str()))
        .collect();
    assert_eq!(listed, [("worker", "feat-x")]);
    assert_eq!(stops.sessions[0].processes[0].name, "worker");
    host.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_core_reads_a_sessions_changes_and_a_listener_hears_when_they_change() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    let repo = repo(&dir.path().join("worker"));
    core.add_project(repo.display().to_string(), ProjectChoices::default())
        .await
        .unwrap();
    let session = core
        .create_session(
            "worker".to_owned(),
            "feat-x".to_owned(),
            SessionChoices::default(),
        )
        .await
        .unwrap();
    let worktree = Path::new(session.worktree.as_deref().unwrap()).to_owned();
    let (sender, events) = mpsc::channel();
    let _subscription = core.subscribe(Arc::new(Forward(sender))).await.unwrap();

    fs::write(worktree.join("notes.txt"), "a\nb\n").unwrap();

    let update = tokio::task::spawn_blocking(move || {
        loop {
            if let EventView::ChangesUpdated {
                session,
                uncommitted,
                branch,
            } = events.recv_timeout(Duration::from_secs(10))?
            {
                return Ok::<_, mpsc::RecvTimeoutError>((session, uncommitted, branch));
            }
        }
    })
    .await
    .unwrap()
    .expect("no changes-updated event within ten seconds");
    assert_eq!(update, ("worker/feat-x".to_owned(), 1, Some(1)));
    let changes = core
        .changes("worker/feat-x".to_owned(), ChangesKind::Uncommitted)
        .await
        .unwrap();
    let files: Vec<(&str, &str, Option<u32>, Option<StagingState>)> = changes
        .files
        .iter()
        .map(|file| {
            (
                file.path.as_str(),
                file.letter.as_str(),
                file.added,
                file.staging,
            )
        })
        .collect();
    assert_eq!(
        files,
        [("notes.txt", "U", Some(2), Some(StagingState::Unstaged))]
    );
    assert!(changes.live);
    let diff = core
        .file_diff(
            "worker/feat-x".to_owned(),
            ChangesKind::Uncommitted,
            "notes.txt".to_owned(),
        )
        .await
        .unwrap();
    assert_eq!(diff.hunks[0].lines.len(), 2);
    host.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_core_reads_a_keep_check_and_keeps_a_session() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    let repo = repo(&dir.path().join("worker"));
    git(&repo, &["config", "user.name", "Dailies Tests"]);
    git(&repo, &["config", "user.email", "tests@dailies.invalid"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    core.add_project(repo.display().to_string(), ProjectChoices::default())
        .await
        .unwrap();
    let session = core
        .create_session(
            "worker".to_owned(),
            "feat-x".to_owned(),
            SessionChoices::default(),
        )
        .await
        .unwrap();
    let worktree = Path::new(session.worktree.as_deref().unwrap()).to_owned();
    fs::write(worktree.join("notes.txt"), "a\n").unwrap();

    let check = core.keep_check("worker/feat-x".to_owned()).await.unwrap();

    assert_eq!(check.place, Some(MergePlace::MainCheckout));
    assert_eq!(check.uncommitted, ["notes.txt"]);
    assert!(check.can_keep);
    let kinds: Vec<&str> = check
        .cleanup
        .iter()
        .map(|item| item.kind.as_str())
        .collect();
    assert_eq!(kinds[0], "processes");

    let outcome = core
        .keep_session(
            "worker/feat-x".to_owned(),
            KeepChoices {
                commit_message: Some("Add notes".to_owned()),
                ..KeepChoices::default()
            },
        )
        .await
        .unwrap();

    let KeepOutcomeView::Kept { kept } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(kept.strategy, "squash");
    assert!(kept.commit.is_some());
    assert!(repo.join("notes.txt").exists());
    assert_eq!(core.sessions().await.unwrap(), []);
    host.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_core_stops_starts_and_cuts_a_session_after_listing_what_the_cut_loses() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    // A worker that keeps running: `echo` may exit, as a crash, before the start returns.
    let repo = repo_with_worker(&dir.path().join("worker"), "sleep 30");
    core.add_project(repo.display().to_string(), ProjectChoices::default())
        .await
        .unwrap();
    let session = core
        .create_session(
            "worker".to_owned(),
            "feat-x".to_owned(),
            SessionChoices::default(),
        )
        .await
        .unwrap();
    let worktree = Path::new(session.worktree.as_deref().unwrap()).to_owned();
    fs::write(worktree.join("notes.txt"), "a\n").unwrap();
    let reference = "worker/feat-x".to_owned();

    let stopped = core.stop_session(reference.clone()).await.unwrap();
    let started = core.start_session(reference.clone()).await.unwrap();
    let losses = core.cut_losses(reference.clone()).await.unwrap();
    let cut = core
        .cut_session(reference.clone(), BeforeDelete::Run)
        .await
        .unwrap();

    let offers = |outcomes: &[OfferedOutcome]| -> Vec<SessionOutcome> {
        outcomes.iter().map(|offered| offered.outcome).collect()
    };
    assert_eq!(stopped.status, Some(SessionStatus::Stopped));
    assert_eq!(
        offers(&stopped.outcomes),
        [
            SessionOutcome::Keep,
            SessionOutcome::Start,
            SessionOutcome::Cut
        ]
    );
    assert_eq!(started.status, Some(SessionStatus::Running));
    assert_eq!(
        offers(&started.outcomes),
        [
            SessionOutcome::Keep,
            SessionOutcome::Stop,
            SessionOutcome::Cut
        ]
    );
    assert_eq!(losses.session, reference);
    // Its only process isn't served at a session URL, so it has no route to lose.
    let [
        LossView::Worktree {
            path, uncommitted, ..
        },
        LossView::Branch { name, lost, .. },
    ] = losses.losses.as_slice()
    else {
        panic!("{:?}", losses.losses);
    };
    assert_eq!(Path::new(path), worktree);
    assert_eq!(
        uncommitted,
        &FileListingView::Listed {
            items: vec!["notes.txt".to_owned()]
        }
    );
    assert_eq!(name, "feat-x");
    assert_eq!(lost, &CommitListingView::Listed { items: vec![] });
    assert_eq!(cut.session, reference);
    assert_eq!(cut.removed.len(), 2, "{:?}", cut.removed);
    assert_eq!(cut.left, []);
    assert_eq!(core.sessions().await.unwrap(), []);
    host.shutdown().await.unwrap();
}

/// Sends what it receives down a channel.
struct Forward(mpsc::Sender<EventView>);

impl EventListener for Forward {
    fn on_event(&self, event: EventView) {
        let _ = self.0.send(event);
    }
}

#[tokio::test]
async fn a_listener_receives_the_events_of_a_session_whose_process_prints_and_exits() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    let repo = repo(&dir.path().join("worker"));
    core.add_project(repo.display().to_string(), ProjectChoices::default())
        .await
        .unwrap();
    let (sender, events) = mpsc::channel();
    let subscription = core.subscribe(Arc::new(Forward(sender))).await.unwrap();

    core.create_session(
        "worker".to_owned(),
        "feat-x".to_owned(),
        SessionChoices::default(),
    )
    .await
    .unwrap();

    let event = tokio::task::spawn_blocking(move || {
        loop {
            let event = events.recv_timeout(Duration::from_secs(10))?;
            if matches!(
                event,
                EventView::ProcessStarted { .. } | EventView::ProcessCrashed { .. }
            ) {
                return Ok::<_, mpsc::RecvTimeoutError>(event);
            }
        }
    })
    .await
    .unwrap()
    .expect("no process event within ten seconds");
    let (EventView::ProcessStarted {
        session, process, ..
    }
    | EventView::ProcessCrashed {
        session, process, ..
    }) = event
    else {
        panic!("unexpected first event {event:?}");
    };
    assert_eq!(
        (session.as_str(), process.as_str()),
        ("worker/feat-x", "worker")
    );
    subscription.cancel();
    host.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_overview_shows_a_session_a_listener_heard_created() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    // Still running when the overview is read: a worker that exits at once can read as
    // crashing by then.
    let repo = repo_with_worker(&dir.path().join("worker"), "sleep 30");
    core.add_project(
        repo.display().to_string(),
        ProjectChoices {
            url: Some("http://localhost:3000".to_owned()),
            ..ProjectChoices::default()
        },
    )
    .await
    .unwrap();
    let (sender, events) = mpsc::channel();
    let subscription = core.subscribe(Arc::new(Forward(sender))).await.unwrap();

    core.create_session(
        "worker".to_owned(),
        "feat-x".to_owned(),
        SessionChoices::default(),
    )
    .await
    .unwrap();

    let created = tokio::task::spawn_blocking(move || {
        loop {
            let event = events.recv_timeout(Duration::from_secs(10))?;
            if let EventView::SessionCreated { session } = event {
                return Ok::<_, mpsc::RecvTimeoutError>(session);
            }
        }
    })
    .await
    .unwrap()
    .expect("no session-created event within ten seconds");
    assert_eq!(created, "worker/feat-x");
    let overview = core.overview().await.unwrap();
    let project = &overview.projects[0];
    assert_eq!(project.name, "worker");
    assert_eq!(project.main_checkout.label, "localhost:3000");
    assert_eq!(project.main_checkout.branch.as_deref(), Some("main"));
    let row = &project.sessions[0];
    assert_eq!(row.session, "worker/feat-x");
    assert_eq!(
        (row.state.label.as_str(), row.state.colour),
        ("Running", ColourFamily::Green)
    );
    subscription.cancel();
    host.shutdown().await.unwrap();
}

/// What a terminal listener received.
#[derive(Debug, PartialEq, Eq)]
enum Received {
    Output(Vec<u8>),
    Exit(Option<i32>),
}

/// Sends what it receives down a channel.
struct ForwardTerminal(mpsc::Sender<Received>);

impl TerminalListener for ForwardTerminal {
    fn on_output(&self, bytes: Vec<u8>) {
        let _ = self.0.send(Received::Output(bytes));
    }

    fn on_exit(&self, code: Option<i32>) {
        let _ = self.0.send(Received::Exit(code));
    }
}

/// Reads from `received` until `done` says so, for up to ten seconds, and returns the
/// output so far and the exit, if one came.
async fn receive_until(
    received: mpsc::Receiver<Received>,
    done: impl Fn(&str, Option<Option<i32>>) -> bool + Send + 'static,
) -> (mpsc::Receiver<Received>, String, Option<Option<i32>>) {
    tokio::task::spawn_blocking(move || {
        let (mut output, mut exit) = (Vec::new(), None);
        while !done(&String::from_utf8_lossy(&output), exit) {
            match received.recv_timeout(Duration::from_secs(10)) {
                Ok(Received::Output(bytes)) => output.extend(bytes),
                Ok(Received::Exit(code)) => exit = Some(code),
                Err(error) => panic!(
                    "nothing more within ten seconds ({error}); got {:?}",
                    String::from_utf8_lossy(&output)
                ),
            }
        }
        (
            received,
            String::from_utf8_lossy(&output).into_owned(),
            exit,
        )
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn a_terminal_listener_receives_the_agents_output_and_its_exit_and_its_state_changes() {
    let dir = TempDir::new().unwrap();
    let home = dir.path().join("home");
    let host = start(&home).await.unwrap();
    let core = host.core();
    let repo = repo(&dir.path().join("worker"));
    core.add_project(repo.display().to_string(), ProjectChoices::default())
        .await
        .unwrap();
    let agent = dir.path().join("fake-agent");
    fs::write(
        &agent,
        "#!/bin/sh\nprintf 'hello from %s\\n' \"$1\"\nread line\nexit 7\n",
    )
    .unwrap();
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
    let new_agent = NewAgent {
        name: "Fake".to_owned(),
        command: agent.display().to_string(),
        arguments: Vec::new(),
        prompt: PromptArgumentView::Positional,
        resume: ResumeArgumentView::None,
    };
    tokio::task::spawn_blocking(move || {
        ControlClient::connect(&DailiesHome::new(home))
            .unwrap()
            .add_agent(&new_agent)
            .unwrap()
    })
    .await
    .unwrap();
    let (event_sender, events) = mpsc::channel();
    let subscription = core
        .subscribe(Arc::new(Forward(event_sender)))
        .await
        .unwrap();
    core.create_session(
        "worker".to_owned(),
        "feat-x".to_owned(),
        SessionChoices {
            agent: Some("fake".to_owned()),
            first_prompt: Some("the prompt".to_owned()),
            ..SessionChoices::default()
        },
    )
    .await
    .unwrap();
    let (sender, received) = mpsc::channel();

    let terminal = core
        .attach_terminal(
            "worker/feat-x".to_owned(),
            TerminalKind::Agent,
            Arc::new(ForwardTerminal(sender)),
        )
        .await
        .unwrap();

    let (received, output, _) = receive_until(received, |output, _| {
        output.contains("hello from the prompt")
    })
    .await;
    assert!(output.contains("hello from the prompt"), "{output}");
    terminal.resize(100, 30).unwrap();
    terminal.write(b"bye\r".to_vec()).await.unwrap();
    let (_, _, exit) = receive_until(received, |_, exit| exit.is_some()).await;
    assert_eq!(exit, Some(Some(7)));
    let error = SourcedStateView {
        state: AgentStateView::Error,
        source: StateSourceView::Guess,
    };
    let is_error = move |event: &EventView| matches!(event, EventView::AgentStateChanged { state: Some(state), .. } if *state == error);
    let changed = tokio::task::spawn_blocking(move || {
        std::iter::from_fn(|| events.recv_timeout(Duration::from_secs(10)).ok()).find(is_error)
    })
    .await
    .unwrap();
    assert!(changed.is_some(), "no agent-state-changed event to error");
    let sessions = core.sessions().await.unwrap();
    assert_eq!(sessions[0].agent.as_ref().unwrap().state, Some(error));
    subscription.cancel();
    terminal.detach();
    host.shutdown().await.unwrap();
}

/// A git repository at `path` whose only process, `worker`, prints a line and exits.
/// Sends each batch of log lines it receives down a channel.
struct ForwardLines(mpsc::Sender<Vec<LogLineView>>);

impl LogListener for ForwardLines {
    fn on_lines(&self, lines: Vec<LogLineView>) {
        let _ = self.0.send(lines);
    }

    fn on_end(&self) {}
}

#[tokio::test]
async fn a_log_listener_receives_a_batch_of_lines_and_an_event_listener_a_setup_step() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    let repo = repo(&dir.path().join("worker"));
    core.add_project(repo.display().to_string(), ProjectChoices::default())
        .await
        .unwrap();
    let (sender, events) = mpsc::channel();
    let subscription = core.subscribe(Arc::new(Forward(sender))).await.unwrap();
    core.create_session(
        "worker".to_owned(),
        "feat-x".to_owned(),
        SessionChoices::default(),
    )
    .await
    .unwrap();
    let (line_sender, batches) = mpsc::channel();

    let stream = core
        .attach_logs(
            "worker/feat-x".to_owned(),
            Some("worker".to_owned()),
            Arc::new(ForwardLines(line_sender)),
        )
        .await
        .unwrap();

    let hello = tokio::task::spawn_blocking(move || {
        loop {
            let batch = batches.recv_timeout(Duration::from_secs(10))?;
            if let Some(line) = batch
                .into_iter()
                .find(|line| line.source == LogSource::Process)
            {
                return Ok::<_, mpsc::RecvTimeoutError>(line);
            }
        }
    })
    .await
    .unwrap()
    .expect("no log line within ten seconds");
    assert_eq!(
        (hello.process.as_str(), hello.text.as_str()),
        ("worker", "hello")
    );
    let step = tokio::task::spawn_blocking(move || {
        loop {
            if let EventView::SetupStepFinished { label, .. } =
                events.recv_timeout(Duration::from_secs(10))?
            {
                return Ok::<_, mpsc::RecvTimeoutError>(label);
            }
        }
    })
    .await
    .unwrap()
    .expect("no setup step event within ten seconds");
    assert_eq!(step, "Created worktree and branch");
    stream.detach();
    subscription.cancel();
    host.shutdown().await.unwrap();
}

/// A git repository at `path` whose one process, `worker`, prints a line and exits.
fn repo(path: &Path) -> std::path::PathBuf {
    repo_with_worker(path, "echo hello")
}

/// A git repository at `path` whose one process, `worker`, runs `command`.
fn repo_with_worker(path: &Path, command: &str) -> std::path::PathBuf {
    fs::create_dir_all(path).unwrap();
    fs::write(
        path.join(".dailies.toml"),
        format!("[processes]\nworker = \"{command}\"\n"),
    )
    .unwrap();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "initial commit"]);
    path.canonicalize().unwrap()
}

/// Runs git in `repo` without the user's or system's config.
fn git(repo: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Dailies Tests",
            "-c",
            "user.email=tests@dailies.invalid",
        ])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed");
}

#[tokio::test]
async fn a_folder_can_be_previewed_then_added_with_a_name_and_preset() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    let repo = repo(&dir.path().join("worker"));
    // The helper's repository has its own config; this one starts without.
    fs::remove_file(repo.join(".dailies.toml")).unwrap();
    let choices = ProjectChoices {
        name: Some("jobs".to_owned()),
        stack: Some("laravel".to_owned()),
        ..ProjectChoices::default()
    };

    let preview = core
        .preview_project(repo.display().to_string(), choices.clone())
        .await
        .unwrap();
    assert_eq!(preview.suggested_name.as_deref(), Some("worker"));
    assert_eq!(preview.name_problem, None);
    let file = preview.config_file.unwrap();
    assert_eq!(file.text, "stack = \"laravel\"\n");
    assert!(file.is_written);

    let added = core
        .add_project(repo.display().to_string(), choices)
        .await
        .unwrap();
    assert_eq!(added.project.name, "jobs");
    assert!(added.written_file.is_some());
    host.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_core_previews_a_session_and_creates_one_on_an_existing_branch() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    let repo = repo(&dir.path().join("worker"));
    git(&repo, &["branch", "teammate"]);
    core.add_project(repo.display().to_string(), ProjectChoices::default())
        .await
        .unwrap();

    let preview = core
        .preview_session(
            "worker".to_owned(),
            None,
            "teammate".to_owned(),
            SessionChoices::default(),
        )
        .await
        .unwrap();
    let created = core
        .create_session_without_waiting(
            "worker".to_owned(),
            "teammate".to_owned(),
            SessionChoices::default(),
        )
        .await
        .unwrap();

    let check = preview.branch.unwrap();
    assert_eq!(check.outcome, BranchOutcome::Local);
    assert!(preview.can_create);
    assert_eq!(created.branch, "teammate");
    assert_eq!(created.status, Some(SessionStatus::Creating));
    host.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_core_lists_the_built_in_agents_with_where_each_command_was_found() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();

    let agents = host.core().agents().await.unwrap();

    let listed: Vec<_> = agents
        .iter()
        .map(|agent| (agent.key.as_str(), agent.name.as_str(), agent.built_in))
        .collect();
    assert_eq!(
        listed,
        [
            ("claude-code", "Claude Code", true),
            ("codex", "Codex", true),
            ("gemini-cli", "Gemini CLI", true),
            ("opencode", "OpenCode", true),
        ]
    );
    assert_eq!(agents[2].command, "gemini");
    assert_eq!(
        agents[2].prompt,
        dailies_ffi::PromptArgumentView::Flag {
            flag: "-i".to_owned()
        }
    );
    for agent in &agents {
        if let Some(found) = &agent.found {
            assert!(Path::new(found).ends_with(&agent.command), "{found}");
        }
    }
    host.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_core_adds_edits_and_removes_a_custom_agent() {
    use dailies_ffi::{AgentEdit, ErrorKind, NewAgent, PromptArgumentView, ResumeArgumentView};

    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    let command = dir.path().join("aider");
    fs::write(&command, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&command, fs::Permissions::from_mode(0o755)).unwrap();

    let added = core
        .add_agent(NewAgent {
            name: "Aider".to_owned(),
            command: command.display().to_string(),
            arguments: vec!["--model".to_owned(), "sonnet".to_owned()],
            prompt: PromptArgumentView::Flag {
                flag: "--message".to_owned(),
            },
            resume: ResumeArgumentView::Latest {
                arguments: vec!["--restore-chat-history".to_owned()],
            },
        })
        .await
        .unwrap();
    assert_eq!(added.key, "aider");
    assert!(!added.built_in);
    assert_eq!(
        added.resume,
        ResumeArgumentView::Latest {
            arguments: vec!["--restore-chat-history".to_owned()]
        }
    );
    assert_eq!(added.found, Some(command.display().to_string()));
    let keys: Vec<_> = core
        .agents()
        .await
        .unwrap()
        .into_iter()
        .map(|agent| agent.key)
        .collect();
    assert_eq!(keys.last().map(String::as_str), Some("aider"));

    let edited = core
        .edit_agent(
            "aider".to_owned(),
            AgentEdit {
                name: Some("Aider Chat".to_owned()),
                command: Some("/nowhere/aider".to_owned()),
                arguments: Some(vec!["--no-git".to_owned()]),
                prompt: Some(PromptArgumentView::None),
                resume: Some(ResumeArgumentView::None),
            },
        )
        .await
        .unwrap();
    assert_eq!(edited.key, "aider");
    assert_eq!(edited.resume, ResumeArgumentView::None);
    assert_eq!(edited.name, "Aider Chat");
    assert_eq!(edited.arguments, ["--no-git"]);
    assert_eq!(edited.prompt, PromptArgumentView::None);
    assert_eq!(edited.found, None);

    let duplicate = core
        .add_agent(NewAgent {
            name: "claude code".to_owned(),
            command: "claude".to_owned(),
            arguments: Vec::new(),
            prompt: PromptArgumentView::Positional,
            resume: ResumeArgumentView::None,
        })
        .await;
    assert!(
        matches!(&duplicate, Err(dailies_ffi::CoreError::Api { kind: ErrorKind::Conflict, message }) if message.contains("Claude Code")),
        "{duplicate:?}"
    );

    let removed = core.remove_agent("aider".to_owned()).await.unwrap();
    assert_eq!(removed.name, "Aider Chat");
    assert_eq!(core.agents().await.unwrap().len(), 4);
    host.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_session_url_port_and_clean_urls_read_and_change_through_the_exports() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();

    let defaults = core.settings().await.unwrap();
    let changed = core.set_session_url_port(port).await.unwrap();
    let clean_urls = core.clean_urls().await.unwrap();

    assert_eq!(defaults.session_url_port, 7443);
    assert_eq!(defaults.resolver_port, 7053);
    assert!(!defaults.clean_urls);
    assert_eq!(changed.session_url_port, port);
    assert_eq!(
        changed.proxy_port, defaults.proxy_port,
        "until the host starts again"
    );
    assert_eq!(core.settings().await.unwrap().session_url_port, port);
    assert!(!clean_urls.on);
    assert_eq!(clean_urls.problem, None);
    assert_eq!(
        clean_urls.url_pattern,
        format!(
            "https://<session>.<project>.localhost:{}",
            defaults.proxy_port
        )
    );
    assert_eq!(clean_urls.example_url, "https://feature-x.shop.localhost");
    host.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_browser_and_editor_list_set_and_read_back_through_the_exports() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();

    let browsers = core.browsers().await.unwrap();
    let editors = core.editors().await.unwrap();
    let browser = core.set_browser(Some("firefox".to_owned())).await.unwrap();
    let editor = core.set_editor(Some("zed".to_owned())).await.unwrap();
    let unknown = core.set_browser(Some("netscape".to_owned())).await;

    let keys = |keys: Vec<&str>| keys.into_iter().map(str::to_owned).collect::<Vec<_>>();
    // Each platform lists the known browsers it has: Safari and Arc only on macOS.
    let known_browsers = if cfg!(target_os = "macos") {
        vec!["chrome", "firefox", "safari", "arc", "brave", "edge"]
    } else {
        vec!["chrome", "firefox", "brave", "edge"]
    };
    assert_eq!(
        browsers.iter().map(|b| b.key.clone()).collect::<Vec<_>>(),
        keys(known_browsers)
    );
    assert!(browsers.iter().all(|browser| !browser.chosen));
    #[cfg(target_os = "macos")]
    {
        let safari = browsers.iter().find(|b| b.key == "safari").unwrap();
        assert!(safari.needs_clean_urls, "{safari:?}");
    }
    assert_eq!(
        editors.iter().map(|e| e.key.clone()).collect::<Vec<_>>(),
        keys(vec!["vscode", "cursor", "phpstorm", "zed", "sublime"])
    );
    assert_eq!(
        browser.browser.map(|app| app.name),
        Some("Firefox".to_owned())
    );
    assert_eq!(editor.editor.map(|app| app.name), Some("Zed".to_owned()));
    let read = core.settings().await.unwrap();
    assert_eq!(read.browser.map(|app| app.key), Some("firefox".to_owned()));
    assert_eq!(read.editor.map(|app| app.key), Some("zed".to_owned()));
    assert!(
        core.browsers()
            .await
            .unwrap()
            .iter()
            .any(|browser| browser.key == "firefox" && browser.chosen)
    );
    assert!(
        matches!(&unknown, Err(dailies_ffi::CoreError::Api { kind: ErrorKind::Invalid, message }) if message.contains("netscape")),
        "{unknown:?}"
    );
    let back = core.set_browser(None).await.unwrap();
    assert_eq!(back.browser, None);
    host.shutdown().await.unwrap();
}

#[tokio::test]
async fn opening_in_the_browser_or_editor_gets_the_cores_refusal() {
    let dir = TempDir::new().unwrap();
    let host = start(&dir.path().join("home")).await.unwrap();
    let core = host.core();
    let repo = repo(&dir.path().join("worker"));
    core.add_project(repo.display().to_string(), ProjectChoices::default())
        .await
        .unwrap();

    let refused = core.open_main_checkout("worker".to_owned()).await;
    let missing = core
        .open_in_editor("worker".to_owned(), Some("no/such/file.txt".to_owned()))
        .await;

    assert!(
        matches!(&refused, Err(dailies_ffi::CoreError::Api { kind: ErrorKind::Invalid, message }) if message.contains("worker has no main checkout URL")),
        "{refused:?}"
    );
    assert!(
        matches!(&missing, Err(dailies_ffi::CoreError::Api { message, .. }) if message.contains("no/such/file.txt")),
        "{missing:?}"
    );
    host.shutdown().await.unwrap();
}
