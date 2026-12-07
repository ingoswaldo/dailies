//! What the Environment tab shows (EN-3, EN-4, EN-9): a worktree session's environment as
//! one view, and its session database's connection URL, given only on demand. Reads the
//! main checkout's env file and never writes it (ADR-0004); the worktree's env file is the
//! source of truth for the session's values (ADR-0005). Neither the view nor the URL is
//! ever logged.

use std::path::Path;

use dailies_domain::checkout_path::CheckoutPath;
use dailies_domain::config::{FILE, LOCAL_FILE};
use dailies_domain::database::{Connection, DatabaseMode, Engine, mysql_url};
use dailies_domain::env_file;
use dailies_domain::naming::SessionRef;
use dailies_domain::session::{ResourceKind, SetupState};
use tracing::debug;

use crate::api::{ApiError, Chain};
use crate::app::Core;
use crate::config;
use crate::env;
use crate::store::{DatabaseDetails, EnvironmentRecord, SessionRecord};
use crate::view_models::{
    DatabaseView, EnvValueView, EnvValuesView, EnvironmentView, SessionStatus, SetupStepView,
    process_views, ready_in,
};
use crate::workflows::create_worktree::{default_routed_process, load_config};
use crate::workflows::database;

/// The environment view of the worktree session `record` holds, which `reference` names.
pub(crate) async fn view(
    core: &Core,
    reference: &SessionRef,
    record: &SessionRecord,
) -> Result<EnvironmentView, ApiError> {
    let session = &record.row;
    let id = session.id;
    let recorded = core.store.run(move |store| store.environment(id)).await?;
    let config = config::load(&session.worktree, &session.project.path)
        .await
        .inspect_err(|error| {
            debug!(session = %reference, error = %Chain(error), "the environment view has no config");
        })
        .ok();
    let (processes, routed) = {
        let environments = core.environments();
        let environment = environments.get(&id);
        let routed = config
            .as_ref()
            .and_then(|config| config.proxy.process.as_ref())
            .map_or_else(default_routed_process, |process| process.value.clone());
        let processes = process_views(&record.ports, &record.order, environment);
        let routed = processes
            .iter()
            .any(|process| process.name == routed.as_str())
            .then(|| routed.to_string());
        (processes, routed)
    };
    let view = core.view(record);
    let status = core.status(record);
    let running = processes
        .iter()
        .filter(|process| process.is_running())
        .count();
    let has_database_config = config
        .as_ref()
        .is_some_and(|config| config.database.mode.is_some());
    Ok(EnvironmentView {
        session: reference.to_string(),
        status,
        problem: view.problem,
        preset: config
            .as_ref()
            .and_then(|config| config.stack.as_ref())
            .map(|stack| stack.value.to_string()),
        config_files: config_files(&session.worktree, &session.project.path).await,
        process_source: recorded.process_source.clone(),
        // Only a setup that finished is ready, whatever its steps say.
        ready_in_ms: (session.setup == SetupState::Ready)
            .then(|| ready_in(&recorded.steps))
            .flatten(),
        running_processes: u32::try_from(running).unwrap_or(u32::MAX),
        can_stop: matches!(
            status,
            SessionStatus::Running | SessionStatus::Crashing | SessionStatus::NoProcesses
        ),
        can_start: status == SessionStatus::Stopped,
        processes,
        routed_process: routed,
        database: database_view(record, &recorded, has_database_config),
        env: env_values(&session.worktree, &session.project.path, &recorded).await,
        setup_steps: recorded.steps.iter().map(SetupStepView::from).collect(),
    })
}

/// The config files the project has, of the two Dailies reads for the session.
async fn config_files(worktree: &Path, main_checkout: &Path) -> Vec<String> {
    let mut files = Vec::new();
    for (folder, file) in [(worktree, FILE), (main_checkout, LOCAL_FILE)] {
        if tokio::fs::try_exists(folder.join(file))
            .await
            .unwrap_or(false)
        {
            files.push(file.to_owned());
        }
    }
    files
}

/// The session's database, as setup recorded it. `None` when it has none and its config
/// gives it none.
fn database_view(
    record: &SessionRecord,
    recorded: &EnvironmentRecord,
    has_database_config: bool,
) -> Option<DatabaseView> {
    let name = record.row.database.clone();
    let details = recorded.database.as_ref();
    if name.is_none() && details.is_none() && !has_database_config {
        return None;
    }
    Some(DatabaseView {
        engine: details.map(|details| details.engine.into()),
        name,
        server: details.map(|details| details.server.clone()),
        mode: details.map(|details| details.mode.into()),
        source: details.and_then(|details| details.source.clone()),
        after: details.and_then(|details| details.after.clone()),
        is_owned: record
            .owned
            .iter()
            .any(|resource| resource.kind == ResourceKind::Database),
        has_connection_url: record.row.database.is_some()
            && details.is_none_or(|details| details.mode != DatabaseMode::Shared),
    })
}

/// Each env value Dailies last wrote, as the worktree's env file holds it now, next to the
/// main checkout's.
async fn env_values(
    worktree: &Path,
    main_checkout: &Path,
    recorded: &EnvironmentRecord,
) -> Option<EnvValuesView> {
    let (Some(file), Some(keys)) = (&recorded.env_file, &recorded.env_keys) else {
        return None;
    };
    let path: CheckoutPath = file.parse().ok()?;
    let session_env = env::read_env_file(worktree, &path).await.ok();
    let main_env = env::read_env_file(main_checkout, &path).await.ok();
    let value =
        |env: &Option<String>, key: &str| env.as_deref().and_then(|env| env_file::value(env, key));
    Some(EnvValuesView {
        file: file.clone(),
        values: keys
            .iter()
            .map(|key| EnvValueView {
                key: key.clone(),
                session: value(&session_env, key),
                main_checkout: value(&main_env, key),
            })
            .collect(),
    })
}

/// The connection URL of the session database of `record`, which `reference` names: a
/// MySQL URL with the app login the worktree's env file has, on the server Dailies uses,
/// or a SQLite file's absolute path. Refused for a session that shares the main
/// checkout's database, or has none.
pub(crate) async fn database_url(
    reference: &SessionRef,
    record: &SessionRecord,
    details: Option<DatabaseDetails>,
) -> Result<String, ApiError> {
    let session = &record.row;
    let Some(name) = &session.database else {
        return Err(ApiError::invalid(format!(
            "{reference} has no session database, so there is no connection URL"
        )));
    };
    if details
        .as_ref()
        .is_some_and(|details| details.mode == DatabaseMode::Shared)
    {
        return Err(ApiError::invalid(format!(
            "{reference} shares the main checkout's database, so it has no session database \
             of its own to connect to"
        )));
    }
    if details
        .as_ref()
        .is_some_and(|details| details.engine == Engine::Sqlite)
    {
        return Ok(name.clone());
    }
    let config = load_config(session).await.map_err(|error| {
        ApiError::failed(format!("could not read the config of {reference}"), &error)
    })?;
    let env_file = config
        .env
        .file
        .as_ref()
        .map_or_else(env::default_env_file, |file| file.value.clone());
    let (connection, _) = database::read_connection(
        &config.database,
        &session.worktree,
        &env_file,
        &session.project.path,
    )
    .await
    .map_err(|error| {
        ApiError::failed(
            format!("could not read the database login of {reference}"),
            &error,
        )
    })?;
    match connection {
        Connection::Sqlite(_) => Ok(name.clone()),
        Connection::Mysql(mysql) => {
            let server = details
                .and_then(|details| details.server.parse().ok())
                .unwrap_or(mysql.server);
            Ok(mysql_url(&mysql.app, &server, name))
        }
    }
}
