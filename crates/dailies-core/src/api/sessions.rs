//! Sessions (SE-1, SE-2, SE-5, SE-8, SE-11): worktree sessions, and single sessions that
//! work in the main checkout.

use dailies_domain::agent::AgentKey;
use dailies_domain::naming::{ProjectName, SessionRef};
use dailies_domain::policies::conflict;
use serde::{Deserialize, Serialize};

use super::{ApiError, Core, parse};
use crate::store::{SessionEntry, SessionRecord};
use crate::view_models::{
    ActiveSingleView, CutView, EndedView, LeftView, LossView, LossesView, OwnedView, SessionStatus,
    SessionView, session_status,
};
use crate::workflows::{create_single, create_worktree, cut, end, stop_start};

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

    /// Creates a single session of `project` (SE-1): the agent `agent` names works in the
    /// main checkout, on its current branch, and starts at once with `first_prompt`. The
    /// session is named `<agent> on <branch>`, or on the short commit when the main
    /// checkout's `HEAD` is detached. Dailies changes nothing in the main checkout.
    /// Refused, with nothing created, when the project or its main checkout is missing or
    /// isn't a git work tree, when the agent doesn't exist or isn't detected, and, unless
    /// `acknowledge_active` says the caller knows, while another single session of the
    /// project is active (SE-5), with
    /// [`ErrorKind::SingleSessionActive`](super::ErrorKind::SingleSessionActive).
    pub async fn create_single_session(
        &self,
        project: &str,
        agent: &str,
        first_prompt: Option<&str>,
        acknowledge_active: bool,
    ) -> Result<SessionView, ApiError> {
        let project: ProjectName = parse(project)?;
        let agent: AgentKey = parse(agent)?;
        let row = create_single::run(
            self,
            &project,
            &agent,
            first_prompt.map(str::to_owned),
            acknowledge_active,
        )
        .await?;
        Ok(self.entry_view(&SessionEntry::Single(row)))
    }

    /// The single sessions of `project` that are active (SE-5): every one not yet ended,
    /// whether its agent runs or not, oldest first. Creating another one, or merging in the
    /// main checkout, warns about these.
    pub async fn active_single_sessions(
        &self,
        project: &str,
    ) -> Result<Vec<ActiveSingleView>, ApiError> {
        let project: ProjectName = parse(project)?;
        let lookup = project.clone();
        let (exists, mut sessions) = self
            .store
            .run(move |store| Ok((store.project_by_name(&lookup)?.is_some(), store.sessions()?)))
            .await?;
        if !exists {
            return Err(ApiError::not_found(format!(
                "there is no project {project}"
            )));
        }
        sessions.sort_by_key(SessionEntry::id);
        let agents = self.agent_runners();
        Ok(conflict::active_single_sessions(&project, &sessions)
            .into_iter()
            .filter_map(|entry| match entry {
                SessionEntry::Single(row) => Some(ActiveSingleView::new(row, agents.get(&row.id))),
                SessionEntry::Worktree(_) => None,
            })
            .collect())
    }

    /// Ends the single session `reference` (`<project>/<slug>`) names (SE-8): stops its
    /// agent (SIGHUP, then SIGKILL after a grace period) and the session leaves Dailies,
    /// its agent terminal's scrollback with it. The main checkout stays exactly as the
    /// agent left it. A worktree session is refused: it stops or is cut instead.
    pub async fn end_session(&self, reference: &str) -> Result<EndedView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let row = end::run(self, &reference).await?;
        Ok(EndedView {
            session: reference.to_string(),
            name: row.name,
        })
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
        let sessions = self.store.run(|store| store.sessions()).await?;
        Ok(sessions
            .iter()
            .map(|entry| self.entry_view(entry))
            .collect())
    }

    /// The session `reference` (`<project>/<slug>`) names.
    pub async fn session(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let entry = self.entry(&reference).await?;
        Ok(self.entry_view(&entry))
    }

    /// The session `reference` names, from the store: worktree or single.
    pub(crate) async fn entry(&self, reference: &SessionRef) -> Result<SessionEntry, ApiError> {
        let lookup = reference.clone();
        self.store
            .run(move |store| store.session(&lookup))
            .await?
            .ok_or_else(|| ApiError::not_found(format!("there is no session {reference}")))
    }

    /// The worktree session `reference` names, from the store. A single session is
    /// refused, as having no environment of its own.
    pub(crate) async fn record(&self, reference: &SessionRef) -> Result<SessionRecord, ApiError> {
        self.record_for(reference, WorktreeCall::Any).await
    }

    /// The worktree session `reference` names, for `call`, which a single session refuses
    /// with a message about `call`.
    pub(crate) async fn record_for(
        &self,
        reference: &SessionRef,
        call: WorktreeCall,
    ) -> Result<SessionRecord, ApiError> {
        match self.entry(reference).await? {
            SessionEntry::Worktree(record) => Ok(record),
            SessionEntry::Single(_) => Err(call.refusal(reference)),
        }
    }

    pub(crate) fn entry_view(&self, entry: &SessionEntry) -> SessionView {
        match entry {
            SessionEntry::Worktree(record) => self.view(record),
            SessionEntry::Single(row) => SessionView::single(
                row,
                self.agent_runners().get(&row.id),
                self.agent_states.state(row.id),
            ),
        }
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
        session_status(record, self.environments().get(&record.row.id)).into()
    }
}

/// A call only a worktree session takes, for the message that refuses it on a single
/// session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorktreeCall {
    Start,
    Stop,
    Restart,
    Logs,
    Cut,
    Open,
    /// Any other, without a hint of its own.
    Any,
}

impl WorktreeCall {
    /// Why a single session refuses the call, and what to do instead.
    fn refusal(self, reference: &SessionRef) -> ApiError {
        let then = match self {
            Self::Start => "there is nothing to start: start its agent instead",
            Self::Stop => "there is nothing to stop: stop its agent, or end the session",
            Self::Restart => "it has no processes to restart",
            Self::Logs => "it has no processes, so no logs",
            Self::Cut => {
                "there is nothing to cut: end it instead, which leaves the main checkout as it is"
            }
            Self::Open => "it has no session URL",
            Self::Any => "only its agent starts and stops, and ending it finishes it",
        };
        ApiError::invalid(format!(
            "{reference} is a single session: it works in the main checkout, with no \
             environment of its own, so {then}"
        ))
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
