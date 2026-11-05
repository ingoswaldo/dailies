//! Cut a worktree session (SE-8, NF-6): run its `before_delete` hooks (EN-8), stop its
//! processes, then remove what it owns, newest first, and nothing else. Each ownership
//! record is dropped only once its resource is gone, so a cut that stops halfway can simply
//! be run again.

use std::path::Path;

use dailies_domain::database::{Connection, DbRef, DbRefError, Server};
use dailies_domain::environment::LifecycleHook;
use dailies_domain::naming::SessionRef;
use dailies_domain::policies::destructive::{DropRefused, may_drop_database};
use dailies_domain::session::{OwnedResource, ResourceKind, SessionId};
use dailies_domain::session_url::SessionHost;
use tracing::{debug, info};

use crate::api::{ApiError, BeforeDelete, Chain, ErrorKind};
use crate::app::Core;
use crate::config::{self, ConfigError};
use crate::db::{self, MysqlAdmin, MysqlError, SqliteError};
use crate::env;
use crate::git::{self, GitError};
use crate::proxy::ca::CaError;
use crate::store::{SessionRecord, SessionRow, StoreError};
use crate::workflows::database::{self, ReadConnectionError};
use crate::workflows::hooks::{self, HookError};
use crate::workflows::values::SessionValues;

/// Cuts the session `reference` names and returns what it removed, in the order it did.
/// A failing `before_delete` hook stops it before it stops or removes anything.
pub(crate) async fn run(
    core: &Core,
    reference: &SessionRef,
    before_delete: BeforeDelete,
) -> Result<Vec<OwnedResource>, ApiError> {
    let _workflow = core.begin_workflow().await?;
    let lookup = reference.clone();
    let record = core
        .store
        .run(move |store| store.session_record(&lookup))
        .await?
        .ok_or_else(|| ApiError::not_found(format!("there is no session {reference}")))?;
    let session = &record.row;

    if before_delete == BeforeDelete::Run {
        run_before_delete(core, reference, &record)
            .await
            .map_err(|error| {
                // Going on without the hooks is no answer when the host is stopping.
                let kind = match error {
                    BeforeDeleteError::Hook(HookError::HostStopping) => ErrorKind::Failed,
                    _ => ErrorKind::HookFailed,
                };
                ApiError::new(
                    kind,
                    format!(
                        "cutting {reference} stopped before it removed anything: {}",
                        Chain(&error)
                    ),
                )
            })?;
    }

    let processes = core.environments().remove(&session.id);
    if let Some(processes) = processes {
        processes.stop().await;
    }

    let mut removed = Vec::with_capacity(record.owned.len());
    for resource in record.owned.iter().rev() {
        remove(core, session, resource).await.map_err(|error| {
            ApiError::failed(
                format!(
                    "could not remove the {} {} of {reference}; what is left is still \
                     recorded, so cutting again retries",
                    resource.kind, resource.name
                ),
                &error,
            )
        })?;
        forget(core, session.id, resource.clone()).await?;
        removed.push(resource.clone());
    }

    let id = session.id;
    core.store
        .run(move |store| store.delete_session(id))
        .await?;
    info!(session = %reference, "cut a worktree session");
    Ok(removed)
}

/// Runs the session's `before_delete` hooks while everything it owns is still there and its
/// processes still run, with the config its worktree has. A session whose setup failed
/// before its worktree existed has nowhere to run them, so it runs none.
async fn run_before_delete(
    core: &Core,
    reference: &SessionRef,
    record: &SessionRecord,
) -> Result<(), BeforeDeleteError> {
    let session = &record.row;
    let owns = |kind| record.owned.iter().any(|resource| resource.kind == kind);
    if !owns(ResourceKind::Worktree) || !tokio::fs::try_exists(&session.worktree).await? {
        debug!(session = %reference, "no worktree to run before_delete hooks in");
        return Ok(());
    }
    let config = config::load(&session.worktree, &session.project.path).await?;
    let host = SessionHost::new(&session.project.name, &session.slug);
    let tls = owns(ResourceKind::Route).then(|| core.certificates.files(&host.to_string()));
    let values = SessionValues {
        home: &core.home,
        session,
        host: &host,
        proxy_port: core.proxy_port,
        ports: &record.ports,
        tls: tls.as_ref(),
        database: session.database.as_deref(),
    };
    hooks::run(
        core,
        reference,
        LifecycleHook::BeforeDelete,
        &config.hooks,
        &values,
    )
    .await?;
    Ok(())
}

/// Why the `before_delete` hooks didn't all run.
#[derive(Debug, thiserror::Error)]
enum BeforeDeleteError {
    #[error("could not look for the worktree")]
    Worktree(#[from] std::io::Error),
    #[error("could not read the config, so the before_delete hooks could not run")]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Hook(#[from] HookError),
}

/// Removes one owned resource. A worktree or branch is removed only through the main
/// checkout's git; a route through the proxy, which also deletes its host's certificate
/// files in `$DAILIES_HOME/certs`; a SQLite session database by deleting its file; a MySQL
/// one by dropping it.
async fn remove(
    core: &Core,
    session: &SessionRow,
    resource: &OwnedResource,
) -> Result<(), RemoveError> {
    let repo = &session.project.path;
    match resource.kind {
        ResourceKind::Route => {
            core.routes.remove(&resource.name);
            Ok(core.certificates.remove(&resource.name).await?)
        }
        ResourceKind::Worktree => Ok(git::remove_worktree(repo, Path::new(&resource.name)).await?),
        ResourceKind::Branch => Ok(git::delete_branch(repo, &resource.name).await?),
        ResourceKind::Database => match resource.name.parse::<DbRef>()? {
            DbRef::SqliteFile(file) => Ok(db::remove_sqlite(&session.worktree, &file).await?),
            DbRef::Mysql { server, name } => drop_mysql(session, &server, &name).await,
        },
    }
}

/// Drops the MySQL session database `name` on `server`, as its ownership record names it,
/// with the admin login of the main checkout's config and env file. That env file also
/// names the main checkout's database, which is never dropped, whatever the record says
/// (NF-6).
async fn drop_mysql(session: &SessionRow, server: &Server, name: &str) -> Result<(), RemoveError> {
    let main_checkout = &session.project.path;
    let config = config::load(main_checkout, main_checkout).await?;
    let env_file = config
        .env
        .file
        .map_or_else(env::default_env_file, |file| file.value);
    let (connection, env) =
        database::read_connection(&config.database, main_checkout, &env_file, main_checkout)
            .await?;
    let Connection::Mysql(main) = connection else {
        return Err(RemoveError::MainNotMysql);
    };
    may_drop_database(name, &main.database)?;
    let admin = database::admin(&config.database.admin, &env, &main.app);
    let mut connection = MysqlAdmin::connect(&session.project.name, server, &admin).await?;
    let dropped = connection.drop_database(name).await;
    connection.close().await;
    Ok(dropped?)
}

/// Why an owned resource couldn't be removed.
#[derive(Debug, thiserror::Error)]
enum RemoveError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Certificate(#[from] CaError),
    #[error(transparent)]
    Database(#[from] SqliteError),
    #[error(transparent)]
    Record(#[from] DbRefError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("could not read the main checkout's database connection")]
    MainConnection(#[from] ReadConnectionError),
    #[error(
        "the main checkout's env file doesn't name a MySQL database any more, so Dailies \
         can't check that it isn't the one to drop"
    )]
    MainNotMysql,
    #[error(transparent)]
    Refused(#[from] DropRefused),
    #[error(transparent)]
    Mysql(#[from] MysqlError),
}

async fn forget(
    core: &Core,
    session: SessionId,
    resource: OwnedResource,
) -> Result<(), StoreError> {
    core.store
        .run(move |store| store.forget_owned(session, &resource))
        .await
}
