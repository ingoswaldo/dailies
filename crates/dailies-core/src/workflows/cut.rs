//! Cut a worktree session (SE-8, NF-6): stop its processes, then remove what it owns,
//! newest first, and nothing else. Each ownership record is dropped only once its resource
//! is gone, so a cut that stops halfway can simply be run again.

use std::path::Path;

use dailies_domain::session::{OwnedResource, ResourceKind, SessionId};
use tracing::info;

use crate::api::sessions::parse_reference;
use crate::api::{ApiError, Core};
use crate::git::{self, GitError};
use crate::store::{SessionRow, StoreError};
use crate::view_models::{CutView, OwnedView};

pub(crate) async fn run(core: &Core, reference: &str) -> Result<CutView, ApiError> {
    let reference = parse_reference(reference)?;
    let _workflow = core.begin_workflow().await?;
    let record = core.find_session(&reference).await?;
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
        removed.push(OwnedView::from(resource));
    }

    let id = session.id;
    core.store
        .run(move |store| store.delete_session(id))
        .await?;
    info!(session = %reference, "cut a worktree session");
    Ok(CutView {
        session: reference.to_string(),
        removed,
    })
}

/// Removes one owned resource. Each kind is removed only through the main checkout's git
/// or the proxy, never by deleting files directly.
async fn remove(
    core: &Core,
    session: &SessionRow,
    resource: &OwnedResource,
) -> Result<(), GitError> {
    let repo = &session.project.path;
    match resource.kind {
        ResourceKind::Route => {
            core.routes.remove(&resource.name);
            Ok(())
        }
        ResourceKind::Worktree => git::remove_worktree(repo, Path::new(&resource.name)).await,
        ResourceKind::Branch => git::delete_branch(repo, &resource.name).await,
    }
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
