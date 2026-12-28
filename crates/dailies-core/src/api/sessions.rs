//! Sessions (SE-1, SE-2, SE-5, SE-8, SE-11): worktree sessions, and single sessions that
//! work in the main checkout.

use std::collections::HashMap;

use dailies_agents::runner::TerminalRunner;
use dailies_domain::agent::AgentKey;
use dailies_domain::naming::{ProjectName, SessionRef};
use dailies_domain::policies::conflict;
use dailies_domain::session::{SessionId, SessionMode};
use serde::{Deserialize, Serialize};

use super::{ApiError, Core, parse};
use crate::store::{SessionEntry, SessionRecord};
use crate::view_models::{
    ActiveSingleView, CutView, EndedView, KeepCheckView, KeepOutcomeView, LeftView, LossView,
    LossesView, OwnedView, RebaseRequestView, SessionPreviewView, SessionStatus, SessionView,
    Terminals, session_status,
};
use crate::workflows::shell::SessionShell;
use crate::workflows::{
    create_single, create_worktree, cut, end, keep, preview_session, stop_start,
};

impl Core {
    /// Creates a worktree session of `project` on `branch` (SE-2, SE-12): the branch, unless
    /// it exists, its worktree, its processes and its route, then starts its agent, the one
    /// `choices` names, if any (SE-10). Only the agent's first launch gets the first prompt.
    /// An agent that doesn't exist or isn't detected, or a first prompt without an agent,
    /// is refused before anything is created. A setup that fails doesn't start the agent,
    /// which the session keeps, so it can start anyway. Returns once setup has ended.
    pub async fn create_session(
        &self,
        project: &str,
        branch: &str,
        choices: &SessionChoices,
    ) -> Result<SessionView, ApiError> {
        let project: ProjectName = parse(project)?;
        let request = choices.parse()?;
        let record = create_worktree::run(self, &project, branch, request).await?;
        Ok(self.view(&record))
    }

    /// Creates a worktree session as [`create_session`](Self::create_session) does, but
    /// returns as soon as the session is recorded, with status `creating`, while its setup
    /// goes on in the core. A refusal before the session is recorded is returned; a setup
    /// that fails after shows on the session, `failed`, with why.
    pub async fn create_session_without_waiting(
        &self,
        project: &str,
        branch: &str,
        choices: &SessionChoices,
    ) -> Result<SessionView, ApiError> {
        let project: ProjectName = parse(project)?;
        let request = choices.parse()?;
        let record =
            create_worktree::run_in_background(self.shared()?, project, branch.to_owned(), request)
                .await?;
        Ok(self.view(&record))
    }

    /// A session preview of `project` (SE-3, SE-11, SE-12, EN-3): everything the New
    /// session dialog shows for `mode` (`worktree` or `single`, the project's default mode
    /// when `None`), `branch` and `choices`. Creates, stores and writes nothing. A branch,
    /// base branch, database mode, agent or config the user can fix is a problem in the
    /// preview, not an error.
    pub async fn preview_session(
        &self,
        project: &str,
        mode: Option<&str>,
        branch: &str,
        choices: &SessionChoices,
    ) -> Result<SessionPreviewView, ApiError> {
        let project: ProjectName = parse(project)?;
        let mode: Option<SessionMode> = mode.map(parse).transpose()?;
        preview_session::run(self, &project, mode, branch, choices).await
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
        let kept_branch = cut::kept_branch(self, &reference).await?;
        let outcome = cut::run(self, &reference, before_delete).await?;
        Ok(CutView {
            session: reference.to_string(),
            kept_branch,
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
    /// commits its base branch doesn't have. Only what Dailies created is listed; a branch
    /// that existed before the session is named as kept.
    pub async fn cut_losses(&self, reference: &str) -> Result<LossesView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let losses = cut::losses(self, &reference).await?;
        Ok(LossesView {
            session: reference.to_string(),
            kept_branch: cut::kept_branch(self, &reference).await?,
            losses: losses.into_iter().map(LossView::from).collect(),
        })
    }

    /// The Keep check of the worktree session `reference` (`<project>/<slug>`) names
    /// (RV-6), read without changing anything: its branch changes and uncommitted files,
    /// where the merge runs and the main checkout's preconditions there, what blocks Keep,
    /// the clean-up items and the default squash message. A single session is refused: it
    /// ends instead.
    pub async fn keep_check(&self, reference: &str) -> Result<KeepCheckView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        keep::check(self, &reference).await
    }

    /// Keeps the worktree session `reference` (`<project>/<slug>`) names (RV-6): commits its
    /// uncommitted files with `choices.commit_message`, merges its branch into its base
    /// branch with `choices.strategy`, then removes every owned resource but the clean-up
    /// items `choices.leave` names, which are left in place and no longer owned; the
    /// session leaves Dailies. Every check of [`keep_check`](Self::keep_check) is made
    /// again first: anything that fails refuses, with every reason, and changes nothing.
    /// A merge conflict changes nothing either, and returns the conflicting files. A
    /// failing `before_delete` hook stops the clean-up after the merge with
    /// [`ErrorKind::HookFailed`](super::ErrorKind::HookFailed); the session stays, merged,
    /// and keeping it again only cleans up.
    pub async fn keep_session(
        &self,
        reference: &str,
        choices: &KeepChoices,
    ) -> Result<KeepOutcomeView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let request = choices.parse()?;
        keep::run(self, &reference, request).await
    }

    /// Asks the agent of the worktree session `reference` (`<project>/<slug>`) names to
    /// rebase its branch onto its base branch and resolve the conflicts merging it has,
    /// through its agent terminal. Refused when it has no running agent, or merging it
    /// doesn't conflict.
    pub async fn ask_agent_to_rebase(
        &self,
        reference: &str,
    ) -> Result<RebaseRequestView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        keep::ask_agent_to_rebase(self, &reference).await
    }

    /// Stops the session `reference` (`<project>/<slug>`) names (SE-8): stops its processes
    /// and takes its session URL out of the proxy, keeping everything else, its ports
    /// included. It stays stopped when the host starts again.
    pub async fn stop_session(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let record = stop_start::stop(self, &reference, stop_start::Stopping::Session).await?;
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
            SessionEntry::Single(row) => {
                let agents = self.agent_runners();
                let shells = self.shells();
                SessionView::single(
                    row,
                    terminals(&agents, &shells, row.id),
                    self.agent_states.state(row.id),
                )
            }
        }
    }

    pub(crate) fn view(&self, record: &SessionRecord) -> SessionView {
        let environments = self.environments();
        let agents = self.agent_runners();
        let shells = self.shells();
        SessionView::new(
            record,
            environments.get(&record.row.id),
            terminals(&agents, &shells, record.row.id),
            self.agent_states.state(record.row.id),
            self.url_port(),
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
    Keep,
    PullRequest,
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
            Self::Keep => {
                "there is nothing to merge: end it instead, which leaves the main checkout as \
                 it is"
            }
            Self::PullRequest => {
                "it has no session branch of its own to open a pull request for: push the main \
                 checkout's branch, and open one on the code host"
            }
            Self::Any => "only its agent starts and stops, and ending it finishes it",
        };
        ApiError::invalid(format!(
            "{reference} is a single session: it works in the main checkout, with no \
             environment of its own, so {then}"
        ))
    }
}

/// What the user chose when creating a worktree session. Each is optional: with none, the
/// session has no agent, its base branch and database mode come from the project's
/// effective config, and a new branch starts from the base branch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionChoices {
    /// The key of the session's agent.
    pub agent: Option<String>,
    /// The agent's first prompt, sent only on its first launch. Needs an agent.
    pub first_prompt: Option<String>,
    /// An existing local branch: where a new branch starts, and what Keep merges into.
    /// The config's `base_branch` when `None`, or else the main checkout's branch.
    pub base_branch: Option<String>,
    /// `shared`, `clone` or `empty`, in place of the config's `[database] mode` for this
    /// session. Refused when the config gives the session no database.
    pub database: Option<String>,
    /// The user has seen that the branch's `.dailies.toml` differs from the main
    /// checkout's, and lets the session run its commands. Without it, such a session is
    /// refused.
    pub accepts_branch_config: bool,
}

impl SessionChoices {
    /// Only the agent `key`, with `first_prompt`.
    pub fn with_agent(key: &str, first_prompt: Option<&str>) -> Self {
        Self {
            agent: Some(key.to_owned()),
            first_prompt: first_prompt.map(str::to_owned),
            ..Self::default()
        }
    }

    /// The choices, parsed. A first prompt without an agent is refused.
    fn parse(&self) -> Result<create_worktree::Request, ApiError> {
        let agent: Option<AgentKey> = self.agent.as_deref().map(parse).transpose()?;
        if agent.is_none() && self.first_prompt.is_some() {
            return Err(ApiError::invalid(
                "a first prompt needs an agent to send it to",
            ));
        }
        Ok(create_worktree::Request {
            agent: agent.map(|key| (key, self.first_prompt.clone())),
            base_branch: self.base_branch.clone(),
            database: self.database.as_deref().map(parse).transpose()?,
            accepts_branch_config: self.accepts_branch_config,
        })
    }
}

/// What the user chose in the Keep dialog. With none, Keep squashes with the default
/// squash message and removes everything Dailies created, after the `before_delete` hooks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeepChoices {
    /// `squash`, `merge` or `rebase`; squash when `None`.
    pub strategy: Option<String>,
    /// The squash message; the default squash message when `None`.
    pub message: Option<String>,
    /// The message to commit the session's uncommitted files with; needed when it has some.
    pub commit_message: Option<String>,
    /// The clean-up items to leave: `database`, `worktree` or `branch`. Leaving one leaves
    /// those that need it, such as the branch with the worktree.
    pub leave: Vec<String>,
    pub before_delete: BeforeDelete,
    /// In a `pull-request` project whose code host can't be asked, the user confirms the
    /// branch was merged there.
    pub merged_confirmed: bool,
}

impl KeepChoices {
    fn parse(&self) -> Result<keep::Request, ApiError> {
        Ok(keep::Request {
            strategy: self
                .strategy
                .as_deref()
                .map(parse)
                .transpose()?
                .unwrap_or_default(),
            message: self.message.clone(),
            commit_message: self.commit_message.clone(),
            leave: self
                .leave
                .iter()
                .map(|kind| parse(kind))
                .collect::<Result<_, _>>()?,
            before_delete: self.before_delete,
            merged_confirmed: self.merged_confirmed,
        })
    }
}

/// Whether a cut or Keep runs the session's `before_delete` hooks first (EN-8).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeforeDelete {
    #[default]
    Run,
    /// Cut without them, as when they failed and the user chose to go on.
    Skip,
}

/// The programs that ran last in the terminals of `session`, from `agents` and `shells`.
pub(crate) fn terminals<'a>(
    agents: &'a HashMap<SessionId, TerminalRunner>,
    shells: &'a HashMap<SessionId, SessionShell>,
    session: SessionId,
) -> Terminals<'a> {
    Terminals {
        agent: agents.get(&session),
        shell: shells.get(&session).map(SessionShell::runner),
    }
}
