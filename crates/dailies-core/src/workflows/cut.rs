//! Cut a worktree session (SE-8, NF-6): stop its processes, then remove what it owns,
//! newest first, and nothing else. Each ownership record is dropped only once its resource
//! is gone, so a cut that stops halfway can simply be run again.

use std::path::Path;

use dailies_domain::naming::SessionRef;
use dailies_domain::session::{OwnedResource, ResourceKind, SessionId};
use tracing::info;

use crate::api::ApiError;
use crate::app::Core;
use crate::db::{self, SqliteError};
use crate::git::{self, GitError};
use crate::proxy::ca::CaError;
use crate::store::{SessionRow, StoreError};

/// Cuts the session `reference` names and returns what it removed, in the order it did.
pub(crate) async fn run(
    core: &Core,
    reference: &SessionRef,
) -> Result<Vec<OwnedResource>, ApiError> {
    let _workflow = core.begin_workflow().await?;
    let lookup = reference.clone();
    let record = core
        .store
        .run(move |store| store.session_record(&lookup))
        .await?
        .ok_or_else(|| ApiError::not_found(format!("there is no session {reference}")))?;
    let session = &record.row;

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

/// Removes one owned resource. A worktree or branch is removed only through the main
/// checkout's git; a route through the proxy, which also deletes its host's certificate
/// files in `$DAILIES_HOME/certs`; a SQLite session database by deleting its file.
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
        ResourceKind::Database => {
            Ok(db::remove_sqlite(&session.worktree, Path::new(&resource.name)).await?)
        }
    }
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
