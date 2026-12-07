//! Stop and start a worktree session (SE-8, EN-9). Stopping ends its agent, its session
//! shell and its processes and takes its route out of the proxy, keeping its worktree,
//! branch, session database, ports and session URL. Starting runs its `before_start` hooks and its processes
//! again with the config its worktree has now, each process on the port it had, but not its
//! agent or its shell. Stopping only its environment, from the Environment tab, leaves its
//! agent and its shell running.

use std::collections::BTreeMap;

use dailies_domain::environment::LifecycleHook;
use dailies_domain::naming::SessionRef;
use dailies_domain::session::{ResourceKind, SessionId, SetupState};
use tracing::info;

use crate::api::{ApiError, ErrorKind, WorktreeCall};
use crate::app::Core;
use crate::procs::ProcessGroup;
use crate::store::{SessionEntry, SessionRecord, SessionRow, StoreError};
use crate::workflows::changes;
use crate::workflows::create_worktree::{
    EnvFile, Pass, SetupError, allocate_ports, default_routed_process, launch, list_specs,
    load_config, prepare_route, record_listing, rewrite_env_file,
};
use crate::workflows::hooks;
use crate::workflows::values::SessionValues;

/// Starts the session `reference` names and returns it. Starting a session that is running
/// changes nothing.
pub(crate) async fn start(core: &Core, reference: &SessionRef) -> Result<SessionRecord, ApiError> {
    let _workflow = core.begin_workflow().await?;
    let record = core.record_for(reference, WorktreeCall::Start).await?;
    refuse_unless_set_up(reference, record.row.setup)?;
    start_now(core, reference, record).await
}

/// Starts the session `reference` names as the host restores it (SE-7), unless it is gone,
/// isn't set up or the user stopped it, which may have changed since the restore listed
/// it. Returns whether it started.
pub(crate) async fn restore(core: &Core, reference: &SessionRef) -> Result<bool, ApiError> {
    let _workflow = core.begin_workflow().await?;
    let lookup = reference.clone();
    let Some(SessionEntry::Worktree(record)) =
        core.store.run(move |store| store.session(&lookup)).await?
    else {
        return Ok(false);
    };
    if record.row.setup != SetupState::Ready || record.row.stopped {
        return Ok(false);
    }
    start_now(core, reference, record).await?;
    Ok(true)
}

/// Starts the set-up session `record`, while the caller holds the workflow lock.
async fn start_now(
    core: &Core,
    reference: &SessionRef,
    record: SessionRecord,
) -> Result<SessionRecord, ApiError> {
    let session = &record.row;
    if core.environments().contains_key(&session.id) {
        return Ok(record);
    }
    if !worktree_exists(session).await {
        let broken = format!(
            "its worktree {} is gone, so its environment can't start; cutting the session \
             removes what is left",
            session.worktree.display()
        );
        let (id, recorded) = (session.id, broken.clone());
        core.store
            .run(move |store| store.set_broken(id, Some(&recorded)))
            .await?;
        changes::stop_watching(core, id);
        core.refresh_status(reference).await;
        return Err(ApiError::new(
            ErrorKind::Failed,
            format!("starting {reference} failed: {broken}"),
        ));
    }
    let processes = bring_up(core, reference, &record)
        .await
        .map_err(|failure| ApiError::failed(format!("starting {reference} failed"), &failure))?;
    if let Err(error) = record_started(core, session.id).await {
        core.routes.remove(session.host().as_str());
        processes.stop().await;
        return Err(error.into());
    }
    core.environments().insert(session.id, processes);
    // A session that was broken is no longer, so its worktree is watched again.
    if !core.watches.is_watching(session.id) {
        let started = SessionRow {
            broken: None,
            ..session.clone()
        };
        changes::start_watching(core, changes::Checkout::of_worktree(&started)).await;
    }
    info!(session = %reference, "started a worktree session");
    // Read again: a process that had no port yet has one now.
    let record = core.record(reference).await?;
    core.publish_status(&record);
    Ok(record)
}

/// Rewrites the env file's values built from the session URL or the proxy port, since
/// clean URLs or the session URL port may have changed since it last started (EN-6), then
/// runs the session's `before_start` hooks, then its processes, and routes its session URL.
async fn bring_up(
    core: &Core,
    reference: &SessionRef,
    record: &SessionRecord,
) -> Result<ProcessGroup, SetupError> {
    let session = &record.row;
    let config = load_config(session).await?;
    let listing = list_specs(core, session, reference, config.processes).await?;
    let specs = listing.specs;
    let routed = config
        .proxy
        .process
        .map_or_else(default_routed_process, |process| process.value);
    let ports = allocate_ports(core, session, &specs).await?;
    record_listing(core, session.id, &listing.source, &specs).await?;
    let host = session.host();
    let tls = if !specs.iter().any(|spec| spec.name == routed) {
        None
    } else if record
        .owned
        .iter()
        .any(|resource| resource.kind == ResourceKind::Route)
    {
        // Issued again: the proxy forgets certificates when the host stops.
        Some(
            core.certificates
                .issue(&host)
                .await
                .map_err(SetupError::Certificate)?,
        )
    } else {
        Some(prepare_route(core, session.id, &host).await?)
    };
    let values = SessionValues {
        home: &core.home,
        session,
        host: &host,
        url_port: core.url_port(),
        ports: &ports,
        tls: tls.as_ref(),
        database: session.database.as_deref(),
    };
    rewrite_env_file(
        reference,
        &EnvFile::of(config.env),
        &values,
        Pass::UrlValues,
    )
    .await?;
    hooks::run(
        core,
        reference,
        LifecycleHook::BeforeStart,
        &config.hooks,
        &values,
    )
    .await?;
    launch(core, reference, &specs, &routed, &values).await
}

/// Rewrites the env file's values built from the session URL or the proxy port, as a start
/// does, for the running session `record` whose processes are about to start again, and
/// returns the `DAILIES_*` variables they should start with now (EN-6).
pub(crate) async fn refresh_url_values(
    core: &Core,
    reference: &SessionRef,
    record: &SessionRecord,
) -> Result<BTreeMap<String, String>, SetupError> {
    let session = &record.row;
    let config = load_config(session).await?;
    let host = session.host();
    let tls = record
        .owned
        .iter()
        .any(|resource| resource.kind == ResourceKind::Route)
        .then(|| core.certificates.files(host.as_str()));
    let values = SessionValues {
        home: &core.home,
        session,
        host: &host,
        url_port: core.url_port(),
        ports: &record.ports,
        tls: tls.as_ref(),
        database: session.database.as_deref(),
    };
    rewrite_env_file(
        reference,
        &EnvFile::of(config.env),
        &values,
        Pass::UrlValues,
    )
    .await?;
    Ok(values.variables()?)
}

/// What a stop stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stopping {
    /// The session: its agent, then its environment.
    Session,
    /// Only its environment: its processes and route. Its agent keeps running.
    Environment,
}

/// Stops the session `reference` names, or only its environment, as `what` says, and
/// returns it. Stopping a session that isn't running changes nothing.
pub(crate) async fn stop(
    core: &Core,
    reference: &SessionRef,
    what: Stopping,
) -> Result<SessionRecord, ApiError> {
    let _workflow = core.begin_workflow().await?;
    let record = core.record_for(reference, WorktreeCall::Stop).await?;
    let session = &record.row;
    refuse_unless_set_up(reference, session.setup)?;
    if what == Stopping::Session {
        tokio::join!(
            core.stop_agent_of(session.id),
            core.end_shell_of(session.id)
        );
    }
    core.routes.remove(session.host().as_str());
    let processes = core.environments().remove(&session.id);
    if let Some(processes) = processes {
        processes.stop().await;
    }
    record_stopped(core, session.id).await?;
    match what {
        Stopping::Session => info!(session = %reference, "stopped a worktree session"),
        Stopping::Environment => {
            info!(session = %reference, "stopped a worktree session's environment");
        }
    }
    let record = core.record(reference).await?;
    core.publish_status(&record);
    Ok(record)
}

/// Only a session whose setup finished has an environment to stop or start.
fn refuse_unless_set_up(reference: &SessionRef, setup: SetupState) -> Result<(), ApiError> {
    match setup {
        SetupState::Ready => Ok(()),
        SetupState::Creating => Err(ApiError::conflict(format!(
            "{reference} is still being set up"
        ))),
        SetupState::Failed => Err(ApiError::invalid(format!(
            "setting up {reference} failed, so it has no environment to stop or start; cut \
             it and create it again"
        ))),
    }
}

/// Records that the user stopped `session`, so the host doesn't restore it.
async fn record_stopped(core: &Core, session: SessionId) -> Result<(), StoreError> {
    core.store
        .run(move |store| store.set_stopped(session, true))
        .await
}

/// Records that `session` runs: not stopped, nor broken.
async fn record_started(core: &Core, session: SessionId) -> Result<(), StoreError> {
    core.store
        .run(move |store| {
            store.set_stopped(session, false)?;
            store.set_broken(session, None)
        })
        .await
}

/// Whether the session's worktree folder is still there. A folder that can't be looked at
/// counts as there, so starting reports what is wrong with it.
async fn worktree_exists(session: &SessionRow) -> bool {
    tokio::fs::try_exists(&session.worktree)
        .await
        .unwrap_or(true)
}
