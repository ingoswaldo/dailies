//! A worktree session's environment from the Environment tab (EN-9): stopping and starting
//! one process or the whole environment, leaving its agent alone, and each process's state.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::time::Duration;

use dailies_core::api::{ErrorKind, Events, ProjectChoices, SessionChoices};
use dailies_core::view_models::{
    DatabaseEngine, DatabaseModeView, EnvironmentView, EventView, LogLineView, ProcessStateView,
    ProcessView, SessionStatus, SessionView, SetupStepOutcome,
};
use support::{TestHost, commit_config, pid_of, project, write};

/// A project `name` whose processes are `worker` and `queue`, each of which writes its pid and
/// port to `<process>.txt` each time it starts, then sleeps.
async fn two_process_project(host: &TestHost, name: &str) {
    let repo = host.repo(name);
    commit_config(
        &repo,
        "[processes]\n\
         worker = \"echo $$ $PORT >> worker.txt; exec sleep 60\"\n\
         queue = \"echo $$ $PORT >> queue.txt; exec sleep 60\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
}

/// A host with `shop/feat-x`, whose `worker` and `queue` processes run.
async fn running_session() -> (TestHost, SessionView) {
    let host = TestHost::start().await;
    two_process_project(&host, "shop").await;
    let session = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    (host, session)
}

fn process<'a>(session: &'a SessionView, name: &str) -> &'a ProcessView {
    session
        .processes
        .iter()
        .find(|process| process.name == name)
        .unwrap_or_else(|| panic!("no process {name}: {:?}", session.processes))
}

/// The next event `pick` picks, within ten seconds.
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

/// Whether `pick` picks an event within `within`.
async fn any_event(
    events: &mut Events,
    within: Duration,
    pick: impl Fn(&EventView) -> bool,
) -> bool {
    let wait = async {
        loop {
            let event = events.next().await.expect("the event stream ended");
            if pick(&event) {
                return;
            }
        }
    };
    tokio::time::timeout(within, wait).await.is_ok()
}

/// The lines of `<process>.txt` in `session`'s worktree once it has `count` of them: one
/// `<pid> <port>` per start of the process.
async fn runs(session: &SessionView, process: &str, count: usize) -> Vec<String> {
    let file = session
        .worktree
        .as_deref()
        .unwrap()
        .join(format!("{process}.txt"));
    for _ in 0..200 {
        let runs: Vec<String> = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        if runs.len() >= count {
            return runs;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!(
        "{process} never ran {count} times: {:?}",
        std::fs::read_to_string(&file)
    );
}

#[tokio::test]
async fn stopping_one_process_leaves_the_other_running_and_it_stays_down() {
    let (host, session) = running_session().await;
    let worker = pid_of(&session, "worker");
    let mut events = host.core().subscribe();

    let stopped = host
        .core()
        .stop_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    assert_eq!(process(&stopped, "queue").state, ProcessStateView::Stopped);
    assert!(process(&stopped, "worker").is_running());
    assert_eq!(pid_of(&stopped, "worker"), worker);
    let process_name = next_event(&mut events, |event| match event {
        EventView::ProcessStopped { process, .. } => Some(process),
        _ => None,
    })
    .await;
    assert_eq!(process_name, "queue");
    let started_again = any_event(&mut events, Duration::from_secs(2), |event| {
        matches!(event, EventView::ProcessStarted { .. })
    })
    .await;
    assert!(
        !started_again,
        "the stopped process started again on its own"
    );
    let later = host.core().session("shop/feat-x").await.unwrap();
    assert_eq!(later.status, Some(SessionStatus::Running));
    assert_eq!(later.problem, None);
    assert_eq!(process(&later, "queue").state, ProcessStateView::Stopped);
}

#[tokio::test]
async fn starting_a_stopped_process_runs_it_on_the_same_port() {
    let (host, session) = running_session().await;
    let port = process(&session, "queue").port;
    runs(&session, "queue", 1).await;
    host.core()
        .stop_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    let started = host
        .core()
        .start_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    assert!(process(&started, "queue").is_running());
    let runs = runs(&started, "queue", 2).await;
    assert!(runs[1].ends_with(&format!(" {port}")), "{runs:?}");
}

#[tokio::test]
async fn starting_a_running_process_changes_nothing() {
    let (host, session) = running_session().await;
    let pid = pid_of(&session, "worker");

    let after = host
        .core()
        .start_environment("shop/feat-x", Some("worker"))
        .await
        .unwrap();

    assert_eq!(pid_of(&after, "worker"), pid);
    assert_eq!(runs(&after, "worker", 1).await.len(), 1);
}

#[tokio::test]
async fn restart_all_brings_back_a_process_stopped_by_hand() {
    let (host, _) = running_session().await;
    host.core()
        .stop_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    let restarted = host.core().restart("shop/feat-x", None).await.unwrap();

    assert!(
        restarted.processes.iter().all(ProcessView::is_running),
        "{restarted:?}"
    );
}

#[tokio::test]
async fn stopping_and_starting_the_environment_brings_every_process_back() {
    let (host, _) = running_session().await;
    host.core()
        .stop_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    let stopped = host
        .core()
        .stop_environment("shop/feat-x", None)
        .await
        .unwrap();
    assert_eq!(stopped.status, Some(SessionStatus::Stopped));
    assert!(
        stopped
            .processes
            .iter()
            .all(|process| !process.is_running())
    );

    let started = host
        .core()
        .start_environment("shop/feat-x", None)
        .await
        .unwrap();
    assert_eq!(started.status, Some(SessionStatus::Running));
    assert!(
        started.processes.iter().all(ProcessView::is_running),
        "{started:?}"
    );
}

#[tokio::test]
async fn processes_are_listed_with_their_commands_as_run() {
    let (_host, session) = running_session().await;

    let worker = process(&session, "worker");

    assert_eq!(
        worker.command.as_deref(),
        Some("echo $$ $PORT >> worker.txt; exec sleep 60")
    );
}

#[tokio::test]
async fn an_unknown_process_is_refused() {
    let (host, _) = running_session().await;

    let error = host
        .core()
        .stop_environment("shop/feat-x", Some("mailer"))
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::NotFound, "{error:?}");
    assert_eq!(error.message, "shop/feat-x has no process mailer");
}

#[tokio::test]
async fn a_stopped_environment_stays_stopped_after_a_host_restart() {
    let (host, _) = running_session().await;
    host.core()
        .stop_environment("shop/feat-x", None)
        .await
        .unwrap();

    let mut host = host.restart().await;
    host.host.restored().await;

    let session = host.core().session("shop/feat-x").await.unwrap();
    assert_eq!(session.status, Some(SessionStatus::Stopped));
}

#[tokio::test]
async fn a_process_stopped_by_hand_comes_back_after_a_host_restart() {
    let (host, _) = running_session().await;
    host.core()
        .stop_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    let mut host = host.restart().await;
    host.host.restored().await;

    let session = host.core().session("shop/feat-x").await.unwrap();
    assert!(
        session.processes.iter().all(ProcessView::is_running),
        "{session:?}"
    );
}

#[tokio::test]
async fn a_process_that_exits_non_zero_is_crashed_with_its_crash_count_and_last_line() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    commit_config(
        &repo,
        "[processes]\nworker = \"echo 'boom: no queue'; exit 3\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let mut events = host.core().subscribe();
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    next_event(&mut events, |event| {
        matches!(event, EventView::ProcessCrashed { .. }).then_some(())
    })
    .await;

    let session = host.core().session("shop/feat-x").await.unwrap();

    match &process(&session, "worker").state {
        ProcessStateView::Crashed {
            status,
            crashes,
            last_line,
            ..
        } => {
            assert_eq!(status, "exit status: 3");
            assert!(*crashes >= 1);
            assert_eq!(last_line.as_deref(), Some("boom: no queue"));
        }
        // It may be up again for a moment between crashes.
        ProcessStateView::Running => {}
        other => panic!("not crashed: {other:?}"),
    }
}

#[tokio::test]
async fn a_process_whose_command_is_not_found_gave_up() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    commit_config(&repo, "[processes]\nworker = \"no-such-command-here\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let mut events = host.core().subscribe();
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    next_event(&mut events, |event| {
        matches!(event, EventView::ProcessGaveUp { .. }).then_some(())
    })
    .await;

    let session = host.core().session("shop/feat-x").await.unwrap();

    match &process(&session, "worker").state {
        ProcessStateView::GaveUp { status, last_line } => {
            assert_eq!(status, "exit status: 127");
            assert!(
                last_line
                    .as_deref()
                    .is_some_and(|line| line.contains("not found")),
                "{last_line:?}"
            );
        }
        other => panic!("not given up on: {other:?}"),
    }
    assert_eq!(session.status, Some(SessionStatus::Crashing));
}

/// The `.dailies.toml` of a SQLite project in database `mode`, which copies `.env`, sets
/// `APP_URL` and `DB_DATABASE`, runs `after` once the database is made, runs `echo created`
/// after it is created and runs a `worker` process.
fn sqlite_config(mode: &str, after: &str) -> String {
    format!(
        "[copy]\nfiles = [\".env\"]\n\n\
         [env.set]\nAPP_URL = \"{{{{url}}}}\"\nDB_DATABASE = \"{{{{database}}}}\"\n\n\
         [database]\nmode = \"{mode}\"\n{after}\n\
         [database.connection]\nkeys = \"DB_*\"\n\n\
         [hooks]\nafter_create = [\"echo created\"]\n\n\
         [processes]\nworker = \"exec sleep 60\"\n"
    )
}

/// The password the main checkout's `.env` holds, which no setup step may show.
const PASSWORD: &str = "s3cret-Pa55";

/// A SQLite project `name` in `mode`, whose main checkout's `.env` names its URL, a
/// password and no database file, and has Laravel's `database/database.sqlite`.
async fn sqlite_project(
    host: &TestHost,
    name: &str,
    mode: &str,
    after: &str,
) -> std::path::PathBuf {
    let repo = project(
        host,
        name,
        &[".env", "/database/*.sqlite"],
        &sqlite_config(mode, after),
    )
    .await;
    write(
        &repo.join(".env"),
        &format!("APP_URL=https://{name}.test\nDB_CONNECTION=sqlite\nDB_PASSWORD={PASSWORD}\n"),
    );
    std::fs::create_dir_all(repo.join("database")).unwrap();
    rusqlite::Connection::open(repo.join("database/database.sqlite"))
        .and_then(|db| db.execute_batch("CREATE TABLE products (id INTEGER PRIMARY KEY);"))
        .unwrap();
    repo
}

async fn environment(host: &TestHost, session: &str) -> EnvironmentView {
    host.core().environment(session).await.unwrap()
}

fn labels(view: &EnvironmentView) -> Vec<&str> {
    view.setup_steps
        .iter()
        .map(|step| step.label.as_str())
        .collect()
}

#[tokio::test]
async fn a_successful_setup_records_its_steps_in_order_and_ready_in_is_their_span() {
    let host = TestHost::start().await;
    sqlite_project(&host, "shop", "clone", "after = \"echo migrated\"").await;
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let view = environment(&host, "shop/feat-x").await;

    assert_eq!(
        labels(&view),
        [
            "Created worktree and branch",
            "Copied and linked files",
            "Cloned database",
            "Rewrote .env",
            "Ran [database] after",
            "Ran after_create hooks",
            "Started 1 process",
        ]
    );
    assert!(
        view.setup_steps
            .iter()
            .all(|step| step.outcome == SetupStepOutcome::Done && step.duration_ms.is_some())
    );
    assert!(
        view.setup_steps[0].detail.ends_with("from main"),
        "{:?}",
        view.setup_steps[0]
    );
    assert_eq!(view.setup_steps[1].detail, ".env copied");
    assert_eq!(view.setup_steps[3].detail, "2 keys for this session");
    assert_eq!(view.setup_steps[4].detail, "echo migrated");
    assert_eq!(view.setup_steps[5].detail, "echo created");
    assert_eq!(view.setup_steps[6].detail, "worker");
    let durations: u64 = view
        .setup_steps
        .iter()
        .filter_map(|step| step.duration_ms)
        .sum();
    let ready_in = view
        .ready_in_ms
        .expect("a finished setup is ready in some time");
    assert!(ready_in >= durations, "{ready_in} < {durations}");
}

#[tokio::test]
async fn a_setup_that_fails_at_the_database_records_the_steps_before_as_done_and_nothing_after() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "shop", "clone", "").await;
    // No `{{database}}` in [env.set]: the database step refuses to clone.
    commit_config(
        &repo,
        &sqlite_config("clone", "").replace("DB_DATABASE = \"{{database}}\"\n", ""),
    );

    let failed = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await;
    assert!(failed.is_err());

    let view = environment(&host, "shop/feat-x").await;
    assert_eq!(view.status, SessionStatus::Failed);
    assert_eq!(
        labels(&view),
        [
            "Created worktree and branch",
            "Copied and linked files",
            "Cloning the database"
        ]
    );
    assert_eq!(view.setup_steps[0].outcome, SetupStepOutcome::Done);
    assert_eq!(view.setup_steps[1].outcome, SetupStepOutcome::Done);
    match &view.setup_steps[2].outcome {
        SetupStepOutcome::Failed { error } => {
            assert!(error.contains("{{database}}"), "{error}");
        }
        other => panic!("the database step didn't fail: {other:?}"),
    }
    assert_eq!(view.ready_in_ms, None);
}

#[tokio::test]
async fn a_subscriber_gets_each_setup_step_as_it_starts_and_finishes_while_creating() {
    let host = TestHost::start().await;
    sqlite_project(&host, "shop", "empty", "").await;
    let mut events = host.core().subscribe();

    host.core()
        .create_session_without_waiting("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let mut seen = Vec::new();
    loop {
        let event = next_event(&mut events, Some).await;
        match event {
            EventView::SetupStepStarted { position, .. } => seen.push(format!("start {position}")),
            EventView::SetupStepFinished {
                position, label, ..
            } => {
                seen.push(format!("done {position} {label}"));
            }
            EventView::SessionStatusChanged { status, .. } if status != SessionStatus::Creating => {
                break;
            }
            _ => {}
        }
    }
    assert_eq!(
        seen,
        [
            "start 0",
            "done 0 Created worktree and branch",
            "start 1",
            "done 1 Copied and linked files",
            "start 2",
            "done 2 Created empty database",
            "start 3",
            "done 3 Rewrote .env",
            "start 4",
            "done 4 Ran after_create hooks",
            "start 5",
            "done 5 Started 1 process",
        ]
    );
}

#[tokio::test]
async fn no_setup_step_shows_the_database_password() {
    let host = TestHost::start().await;
    sqlite_project(&host, "shop", "clone", "after = \"echo migrated\"").await;
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let view = environment(&host, "shop/feat-x").await;

    for step in &view.setup_steps {
        assert!(!step.label.contains(PASSWORD), "{step:?}");
        assert!(!step.detail.contains(PASSWORD), "{step:?}");
    }
}

#[tokio::test]
async fn the_database_of_a_clone_names_its_source_and_after_command() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "shop", "clone", "after = \"echo migrated\"").await;
    let session = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let database = environment(&host, "shop/feat-x").await.database.unwrap();

    let file = session
        .worktree
        .unwrap()
        .join("database/database.sqlite")
        .display()
        .to_string();
    assert_eq!(database.engine, Some(DatabaseEngine::Sqlite));
    assert_eq!(database.mode, Some(DatabaseModeView::Clone));
    assert_eq!(database.name.as_deref(), Some(file.as_str()));
    assert_eq!(database.server.as_deref(), Some(file.as_str()));
    let main_file = repo.join("database/database.sqlite").display().to_string();
    assert_eq!(database.source.as_deref(), Some(main_file.as_str()));
    assert_eq!(database.after.as_deref(), Some("echo migrated"));
    assert!(database.is_owned);
    assert!(database.has_connection_url);
}

#[tokio::test]
async fn the_database_of_an_empty_session_has_no_source() {
    let host = TestHost::start().await;
    sqlite_project(&host, "shop", "empty", "").await;
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let database = environment(&host, "shop/feat-x").await.database.unwrap();

    assert_eq!(database.mode, Some(DatabaseModeView::Empty));
    assert_eq!(database.source, None);
    assert_eq!(database.after, None);
    assert!(database.is_owned);
}

#[tokio::test]
async fn a_shared_session_names_the_main_checkouts_database_and_owns_none() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "shop", "shared", "after = \"echo migrated\"").await;
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let view = environment(&host, "shop/feat-x").await;

    let database = view.database.clone().unwrap();
    let main_file = repo.join("database/database.sqlite").display().to_string();
    assert_eq!(database.mode, Some(DatabaseModeView::Shared));
    assert_eq!(database.name.as_deref(), Some(main_file.as_str()));
    assert_eq!(database.after, None);
    assert!(!database.is_owned);
    assert!(!database.has_connection_url);
    assert!(
        labels(&view).contains(&"Shared the main checkout's database"),
        "{:?}",
        labels(&view)
    );
}

#[tokio::test]
async fn a_session_without_a_database_config_has_no_database() {
    let (host, _) = running_session().await;

    let view = environment(&host, "shop/feat-x").await;

    assert_eq!(view.database, None);
    assert_eq!(view.env, None);
    assert_eq!(view.process_source.as_deref(), Some("[processes]"));
    assert_eq!(view.preset, None);
    assert_eq!(view.config_files, [".dailies.toml"]);
}

#[tokio::test]
async fn env_values_list_the_keys_written_with_the_worktrees_value_now_and_the_main_checkouts() {
    let host = TestHost::start().await;
    sqlite_project(&host, "shop", "empty", "").await;
    let session = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let env_file = session.worktree.unwrap().join(".env");
    let text = std::fs::read_to_string(&env_file).unwrap();
    std::fs::write(
        &env_file,
        text.replace("APP_URL=https://", "APP_URL=https://edited."),
    )
    .unwrap();

    let env = environment(&host, "shop/feat-x").await.env.unwrap();

    assert_eq!(env.file, ".env");
    let keys: Vec<&str> = env.values.iter().map(|value| value.key.as_str()).collect();
    assert_eq!(keys, ["APP_URL", "DB_DATABASE"]);
    let app_url = &env.values[0];
    assert!(
        app_url
            .session
            .as_deref()
            .is_some_and(|url| url.starts_with("https://edited.feat-x.shop.localhost")),
        "{app_url:?}"
    );
    assert_eq!(app_url.main_checkout.as_deref(), Some("https://shop.test"));
    assert_eq!(env.values[1].main_checkout, None);
}

#[tokio::test]
async fn a_session_made_before_setup_steps_were_recorded_still_has_an_environment_view() {
    let (host, _) = running_session().await;
    let store = rusqlite::Connection::open(host.home().join("dailies.db")).unwrap();
    store
        .execute_batch(
            "DELETE FROM setup_steps;
             UPDATE sessions SET process_source = NULL, env_file = NULL, env_keys = NULL;",
        )
        .unwrap();

    let view = environment(&host, "shop/feat-x").await;

    assert_eq!(view.setup_steps, []);
    assert_eq!(view.ready_in_ms, None);
    assert_eq!(view.process_source, None);
    assert_eq!(view.processes.len(), 2);
}

#[tokio::test]
async fn a_sqlite_session_databases_connection_url_is_its_absolute_path() {
    let host = TestHost::start().await;
    sqlite_project(&host, "shop", "clone", "").await;
    let session = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let url = host.core().database_url("shop/feat-x").await.unwrap();

    let file = session.worktree.unwrap().join("database/database.sqlite");
    assert_eq!(url, file.display().to_string());
}

#[tokio::test]
async fn a_shared_session_has_no_connection_url() {
    let host = TestHost::start().await;
    sqlite_project(&host, "shop", "shared", "").await;
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let error = host.core().database_url("shop/feat-x").await.unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid, "{error:?}");
    assert!(
        error
            .message
            .contains("shares the main checkout's database"),
        "{error:?}"
    );
}

/// A host with `shop/feat-x`, whose one process, `talker`, writes `line-0` to `line-<n>`,
/// running `pause` after each, then sleeps.
async fn talking_session(lines: u32, pause: &str) -> TestHost {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    commit_config(
        &repo,
        &format!(
            "[processes]\ntalker = \"i=0; while [ $i -le {lines} ]; do echo line-$i; i=$((i+1)); \
             {pause}; done; exec sleep 60\"\n"
        ),
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    host
}

fn process_texts(lines: &[LogLineView]) -> Vec<String> {
    lines
        .iter()
        .filter(|line| line.source == dailies_core::view_models::LogSource::Process)
        .map(|line| line.text.clone())
        .collect()
}

#[tokio::test]
async fn a_log_stream_gets_every_line_once_in_order_across_the_kept_and_live_ones() {
    let host = talking_session(300, "sleep 0.005").await;
    // Attach while it writes, so some lines are kept and the rest come live.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut stream = host
        .core()
        .attach_logs("shop/feat-x", Some("talker"))
        .await
        .unwrap();

    let mut read = Vec::new();
    let mut batches = 0;
    while !read.iter().any(|line: &String| line == "line-300") {
        let batch = tokio::time::timeout(Duration::from_secs(10), stream.next())
            .await
            .expect("no lines within ten seconds")
            .expect("the stream ended");
        batches += 1;
        read.extend(process_texts(&batch));
    }

    let expected: Vec<String> = (0..=300).map(|number| format!("line-{number}")).collect();
    assert_eq!(read, expected);
    assert!(
        batches > 1,
        "every line came in one batch, so none came live"
    );
}

#[tokio::test]
async fn a_log_viewer_that_never_reads_holds_up_no_process() {
    let host = talking_session(2_000, ":").await;
    let _stream = host.core().attach_logs("shop/feat-x", None).await.unwrap();

    for _ in 0..400 {
        let logs = host.core().logs("shop/feat-x", None, None).await.unwrap();
        if process_texts(&logs.lines)
            .iter()
            .any(|line| line == "line-2000")
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the process never wrote its last line");
}

#[tokio::test]
async fn a_log_stream_ends_once_the_environment_stops() {
    let (host, _) = running_session().await;
    let mut stream = host.core().attach_logs("shop/feat-x", None).await.unwrap();
    host.core()
        .stop_environment("shop/feat-x", None)
        .await
        .unwrap();

    let ended = tokio::time::timeout(Duration::from_secs(10), async {
        while stream.next().await.is_some() {}
    })
    .await;

    assert!(ended.is_ok(), "the stream outlived the environment");
}

#[tokio::test]
async fn a_setup_that_fails_between_steps_records_a_failed_step_and_is_not_ready() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    // In the main checkout only, so the worktree's branch has none: setup refuses it right
    // after the worktree step.
    write(
        &repo.join(".dailies.toml"),
        "[processes]\nworker = \"exec sleep 60\"\n",
    );

    let failed = host
        .core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await;
    assert!(failed.is_err());

    let view = environment(&host, "shop/feat-x").await;
    assert_eq!(view.ready_in_ms, None);
    assert_eq!(view.setup_steps.len(), 2, "{:?}", view.setup_steps);
    assert_eq!(view.setup_steps[0].outcome, SetupStepOutcome::Done);
    match &view.setup_steps[1].outcome {
        SetupStepOutcome::Failed { error } => assert!(error.contains("isn't committed"), "{error}"),
        other => panic!("no failed step: {other:?}"),
    }
}

#[tokio::test]
async fn env_values_come_in_the_order_the_config_sets_them() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "shop", "empty", "").await;
    commit_config(
        &repo,
        &sqlite_config("empty", "").replace(
            "[env.set]\n",
            "[env.set]\nSESSION_DOMAIN = \"{{domain}}\"\n",
        ),
    );
    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let env = environment(&host, "shop/feat-x").await.env.unwrap();

    let keys: Vec<&str> = env.values.iter().map(|value| value.key.as_str()).collect();
    assert_eq!(keys, ["SESSION_DOMAIN", "APP_URL", "DB_DATABASE"]);
}

#[tokio::test]
async fn the_view_says_what_the_environment_can_do_and_how_many_processes_run() {
    let (host, _) = running_session().await;
    host.core()
        .stop_environment("shop/feat-x", Some("queue"))
        .await
        .unwrap();

    let up = environment(&host, "shop/feat-x").await;
    assert_eq!(
        (up.can_stop, up.can_start, up.running_processes),
        (true, false, 1)
    );

    host.core()
        .stop_environment("shop/feat-x", None)
        .await
        .unwrap();
    let down = environment(&host, "shop/feat-x").await;
    assert_eq!(
        (down.can_stop, down.can_start, down.running_processes),
        (false, true, 0)
    );
}
