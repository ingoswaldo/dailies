//! Worktree sessions (SE-2, SE-8, SE-11).

use dailies_domain::agent::AgentKey;
use dailies_domain::naming::{ProjectName, SessionRef};
use serde::{Deserialize, Serialize};

use super::{ApiError, Core, parse};
use crate::store::SessionRecord;
use crate::view_models::{
    CutView, LeftView, LossView, LossesView, OwnedView, SessionStatus, SessionView,
};
use crate::workflows::{create_worktree, cut, stop_start};

impl Core {
    /// Creates a worktree session of `project` on the new branch `branch` (SE-2): the
    /// branch, its worktree, its processes and its route, then starts its agent, the one
    /// `agent` names, if any (SE-10). Only the agent's first launch gets `first_prompt`.
    /// An agent that doesn't exist or isn't detected, or a first prompt without an agent,
    /// is refused before anything is created. A setup that fails doesn't start the agent,
    /// which the session keeps, so it can start anyway.
    pub async fn create_session(
        &self,
        project: &str,
        branch: &str,
        agent: Option<&str>,
        first_prompt: Option<&str>,
    ) -> Result<SessionView, ApiError> {
        let project: ProjectName = parse(project)?;
        let agent: Option<AgentKey> = agent.map(parse).transpose()?;
        if agent.is_none() && first_prompt.is_some() {
            return Err(ApiError::invalid(
                "a first prompt needs an agent to send it to",
            ));
        }
        let agent = agent.map(|key| (key, first_prompt.map(str::to_owned)));
        let record = create_worktree::run(self, &project, branch, agent).await?;
        Ok(self.view(&record))
    }

    /// Cuts the session `reference` (`<project>/<slug>`) names (SE-8): runs its
    /// `before_delete` hooks unless `before_delete` skips them, then stops its processes and
    /// removes everything it owns, without merging. A failing hook stops the cut before it
    /// changes anything, with [`ErrorKind::HookFailed`](super::ErrorKind::HookFailed). A
    /// resource that can't be removed doesn't stop it: the view lists it as left, and the
    /// session stays, stopped, until a cut removes everything.
    pub async fn cut_session(
        &self,
        reference: &str,
        before_delete: BeforeDelete,
    ) -> Result<CutView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let outcome = cut::run(self, &reference, before_delete).await?;
        Ok(CutView {
            session: reference.to_string(),
            removed: outcome.removed.iter().map(OwnedView::from).collect(),
            left: outcome
                .left
                .into_iter()
                .map(|left| LeftView {
                    resource: OwnedView::from(&left.resource),
                    problem: left.problem,
                })
                .collect(),
        })
    }

    /// The exact list of what cutting the session `reference` (`<project>/<slug>`) names
    /// loses (NF-6), for the user to confirm: its session URL, its session database, its
    /// worktree with the files whose changes aren't committed, and its branch with the
    /// commits its base branch doesn't have. Only what Dailies created is listed.
    pub async fn cut_losses(&self, reference: &str) -> Result<LossesView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let losses = cut::losses(self, &reference).await?;
        Ok(LossesView {
            session: reference.to_string(),
            losses: losses.into_iter().map(LossView::from).collect(),
        })
    }

    /// Stops the session `reference` (`<project>/<slug>`) names (SE-8): stops its processes
    /// and takes its session URL out of the proxy, keeping everything else, its ports
    /// included. It stays stopped when the host starts again.
    pub async fn stop_session(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let record = stop_start::stop(self, &reference).await?;
        Ok(self.view(&record))
    }

    /// Starts the session `reference` (`<project>/<slug>`) names again (SE-8): runs its
    /// `before_start` hooks, then its processes, each on the port it had, and routes its
    /// session URL.
    pub async fn start_session(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let record = stop_start::start(self, &reference).await?;
        Ok(self.view(&record))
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
    pub(crate) async fn record(&self, reference: &SessionRef) -> Result<SessionRecord, ApiError> {
        let lookup = reference.clone();
        self.store
            .run(move |store| store.session_record(&lookup))
            .await?
            .ok_or_else(|| ApiError::not_found(format!("there is no session {reference}")))
    }

    pub(crate) fn view(&self, record: &SessionRecord) -> SessionView {
        let environments = self.environments();
        let agents = self.agent_runners();
        SessionView::new(
            record,
            environments.get(&record.row.id),
            agents.get(&record.row.id),
            self.agent_states.state(record.row.id),
            self.proxy_port,
        )
    }

    /// Where the session `record` holds is in its life.
    pub(crate) fn status(&self, record: &SessionRecord) -> SessionStatus {
        self.view(record).status
    }
}

/// Whether a cut runs the session's `before_delete` hooks first (EN-8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeforeDelete {
    Run,
    /// Cut without them, as when they failed and the user chose to go on.
    Skip,
}
