//! Worktree sessions (SE-2, SE-8, SE-11).

use dailies_domain::naming::{ProjectName, SessionRef};

use super::{ApiError, Core, parse};
use crate::store::SessionRecord;
use crate::view_models::{CutView, OwnedView, SessionView};
use crate::workflows::{create_worktree, cut};

impl Core {
    /// Creates a worktree session of `project` on the new branch `branch` (SE-2): the
    /// branch, its worktree, its processes and its route.
    pub async fn create_session(
        &self,
        project: &str,
        branch: &str,
    ) -> Result<SessionView, ApiError> {
        let project: ProjectName = parse(project)?;
        let record = create_worktree::run(self, &project, branch).await?;
        Ok(self.view(&record))
    }

    /// Cuts the session `reference` (`<project>/<slug>`) names (SE-8): stops its processes
    /// and removes everything it owns, without merging.
    pub async fn cut_session(&self, reference: &str) -> Result<CutView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let removed = cut::run(self, &reference).await?;
        Ok(CutView {
            session: reference.to_string(),
            removed: removed.iter().map(OwnedView::from).collect(),
        })
    }

    /// Every session, by project and slug.
    pub async fn sessions(&self) -> Result<Vec<SessionView>, ApiError> {
        let records = self.store.run(|store| store.session_records()).await?;
        Ok(records.iter().map(|record| self.view(record)).collect())
    }

    /// The session `reference` (`<project>/<slug>`) names.
    pub async fn session(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let record = self.record(&reference).await?;
        Ok(self.view(&record))
    }

    /// The session `reference` names, from the store.
    pub(super) async fn record(&self, reference: &SessionRef) -> Result<SessionRecord, ApiError> {
        let lookup = reference.clone();
        self.store
            .run(move |store| store.session_record(&lookup))
            .await?
            .ok_or_else(|| ApiError::not_found(format!("there is no session {reference}")))
    }

    pub(super) fn view(&self, record: &SessionRecord) -> SessionView {
        let environments = self.environments();
        SessionView::new(record, environments.get(&record.row.id), self.proxy_port)
    }
}
