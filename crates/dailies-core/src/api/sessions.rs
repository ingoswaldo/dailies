//! Worktree sessions (SE-2, SE-8, SE-11).

use std::collections::BTreeMap;

use dailies_domain::environment::ProcessName;
use dailies_domain::naming::{NameError, SessionRef};
use dailies_domain::session::{OwnedResource, ResourceKind, SetupState};
use dailies_domain::session_url::SessionHost;

use super::{ApiError, Core};
use crate::store::{SessionRow, Store, StoreError};
use crate::view_models::{CutView, OwnedView, ProcessView, SessionStatus, SessionView};
use crate::workflows::{create_worktree, cut};

impl Core {
    /// Creates a worktree session of `project` on the new branch `branch` (SE-2): the
    /// branch, its worktree, its processes and its route.
    pub async fn create_session(
        &self,
        project: &str,
        branch: &str,
    ) -> Result<SessionView, ApiError> {
        create_worktree::run(self, project, branch).await
    }

    /// Cuts the session `reference` (`<project>/<slug>`) names (SE-8): stops its processes
    /// and removes everything it owns, without merging.
    pub async fn cut_session(&self, reference: &str) -> Result<CutView, ApiError> {
        cut::run(self, reference).await
    }

    /// Every session, by project and slug.
    pub async fn sessions(&self) -> Result<Vec<SessionView>, ApiError> {
        let records = self
            .store
            .run(|store| {
                store
                    .sessions()?
                    .into_iter()
                    .map(|row| SessionRecord::load(store, row))
                    .collect::<Result<Vec<_>, _>>()
            })
            .await?;
        Ok(records.iter().map(|record| self.view(record)).collect())
    }

    /// The session `reference` (`<project>/<slug>`) names.
    pub async fn session(&self, reference: &str) -> Result<SessionView, ApiError> {
        let record = self.find_session(&parse_reference(reference)?).await?;
        Ok(self.view(&record))
    }

    /// The session `reference` names, with what it owns and its ports.
    pub(crate) async fn find_session(
        &self,
        reference: &SessionRef,
    ) -> Result<SessionRecord, ApiError> {
        let found = {
            let reference = reference.clone();
            self.store
                .run(move |store| {
                    let Some(project) = store.project_by_name(&reference.project)? else {
                        return Ok(None);
                    };
                    store
                        .session(project.id, &reference.slug)?
                        .map(|row| SessionRecord::load(store, row))
                        .transpose()
                })
                .await?
        };
        found.ok_or_else(|| ApiError::not_found(format!("there is no session {reference}")))
    }

    pub(crate) fn view(&self, record: &SessionRecord) -> SessionView {
        let SessionRecord { row, owned, ports } = record;
        let environments = self.environments();
        let environment = environments.get(&row.id);
        let status = match (row.setup, environment) {
            (SetupState::Creating, _) => SessionStatus::Creating,
            (SetupState::Failed, _) => SessionStatus::Failed,
            (SetupState::Ready, Some(_)) => SessionStatus::Running,
            (SetupState::Ready, None) => SessionStatus::Stopped,
        };
        let url = owned
            .iter()
            .any(|resource| resource.kind == ResourceKind::Route)
            .then(|| SessionHost::new(&row.project.name, &row.slug).url(self.proxy_port));
        SessionView {
            project: row.project.name.to_string(),
            slug: row.slug.to_string(),
            branch: row.branch.clone(),
            base_branch: row.base_branch.clone(),
            worktree: row.worktree.clone(),
            status,
            problem: row.setup_error.clone(),
            url,
            processes: ports
                .iter()
                .map(|(name, port)| ProcessView {
                    name: name.to_string(),
                    port: *port,
                    running: environment.is_some_and(|group| group.is_running(name.as_str())),
                })
                .collect(),
            owned: owned.iter().map(OwnedView::from).collect(),
        }
    }
}

pub(crate) fn parse_reference(reference: &str) -> Result<SessionRef, ApiError> {
    reference
        .parse()
        .map_err(|error: NameError| ApiError::invalid(error.to_string()))
}

/// A session with what it owns and its ports, as the store holds them.
#[derive(Debug, Clone)]
pub(crate) struct SessionRecord {
    pub(crate) row: SessionRow,
    pub(crate) owned: Vec<OwnedResource>,
    pub(crate) ports: BTreeMap<ProcessName, u16>,
}

impl SessionRecord {
    pub(crate) fn load(store: &Store, row: SessionRow) -> Result<Self, StoreError> {
        Ok(Self {
            owned: store.owned(row.id)?,
            ports: store.ports(row.id)?,
            row,
        })
    }
}

impl From<&OwnedResource> for OwnedView {
    fn from(resource: &OwnedResource) -> Self {
        Self {
            kind: resource.kind.to_string(),
            name: resource.name.clone(),
        }
    }
}
