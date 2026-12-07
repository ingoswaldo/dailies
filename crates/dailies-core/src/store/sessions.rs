//! Sessions in the store (SE-1, SE-2, SE-7): worktree sessions with what they own and
//! their ports, and single sessions, which work in the main checkout and own nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dailies_domain::agent::{AgentKey, ConversationId, built_ins};
use dailies_domain::environment::ProcessName;
use dailies_domain::naming::{ProjectName, SessionRef, SessionSlug};
use dailies_domain::policies::conflict::SessionPlace;
use dailies_domain::policies::keep::Strategy;
use dailies_domain::project::ProjectId;
use dailies_domain::pull_request::PullRequest;
use dailies_domain::session::{OwnedResource, SessionId, SessionMode, SetupState};
use dailies_domain::session_url::SessionHost;
use rusqlite::{OptionalExtension, Row, params};

use super::projects::{PROJECT_COLUMNS, ProjectColumns, path_text, project_columns_at};
use super::{ProjectRow, Store, StoreError};

/// A worktree session as the store holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionRow {
    pub(crate) id: SessionId,
    pub(crate) project: ProjectRow,
    pub(crate) slug: SessionSlug,
    /// The session's branch, also its name (SE-11).
    pub(crate) branch: String,
    pub(crate) base_branch: String,
    pub(crate) worktree: PathBuf,
    pub(crate) setup: SetupState,
    /// Why setup failed, when it did.
    pub(crate) setup_error: Option<String>,
    /// What `{{database}}` stands for, once setup has given the session a database.
    pub(crate) database: Option<String>,
    /// The user stopped the session, so a host that starts again leaves it stopped.
    pub(crate) stopped: bool,
    /// Why the session is broken: set up, but missing what its environment needs to start,
    /// such as its worktree.
    pub(crate) broken: Option<String>,
    /// The session's agent, if it has one.
    pub(crate) agent: Option<SessionAgent>,
    /// What Keep merged, once it has (RV-6); a merged session that is still here has
    /// clean-up left to retry. Boxed, as most sessions have none.
    pub(crate) merged: Option<Box<Merged>>,
    /// Its pull request, as the code host last said (RV-5). Boxed, as most sessions have
    /// none.
    pub(crate) pull_request: Option<Box<PullRequest>>,
}

/// A merge Keep made of a session's branch into its base branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Merged {
    /// The full hash of the base branch's commit after the merge.
    pub(crate) commit: String,
    /// The full hash of the base branch's commit before it; `commit` when there was nothing
    /// to merge.
    pub(crate) from: String,
    pub(crate) strategy: Strategy,
}

/// A session's agent, as the store holds it (SE-10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionAgent {
    /// The key of the agent definition it launches with.
    pub(crate) key: AgentKey,
    /// What its first launch is sent.
    pub(crate) first_prompt: Option<String>,
    /// It has launched before, so it launches without the first prompt, and resumes its
    /// conversation (AG-7).
    pub(crate) launched: bool,
    /// The id of its current conversation: the one Dailies gave its agent, or the one its
    /// agent reported last. `None` when there is neither, as for a session that launched
    /// before Dailies recorded ids.
    pub(crate) conversation: Option<ConversationId>,
    /// The name of the custom agent the key names, when there is one.
    pub(crate) custom_name: Option<String>,
    /// Its agent definition has a resume argument, so a launch after its first resumes
    /// its conversation (AG-7). False once the definition was removed.
    pub(crate) resumable: bool,
}

impl SessionRow {
    /// `<project>/<slug>`, the way callers name the session.
    pub(crate) fn reference(&self) -> SessionRef {
        SessionRef {
            project: self.project.name.clone(),
            slug: self.slug.clone(),
        }
    }

    /// The host of the session URL.
    pub(crate) fn host(&self) -> SessionHost {
        SessionHost::new(&self.project.name, &self.slug)
    }
}

/// A worktree session with what it owns and its ports.
#[derive(Debug, Clone)]
pub(crate) struct SessionRecord {
    pub(crate) row: SessionRow,
    pub(crate) owned: Vec<OwnedResource>,
    pub(crate) ports: BTreeMap<ProcessName, u16>,
    /// Its processes in the order they were last listed in.
    pub(crate) order: Vec<ProcessName>,
}

/// A single session as the store holds it (SE-1): its agent works in the project's main
/// checkout, so it has no worktree, base branch, setup, ports or owned resources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SingleRow {
    pub(crate) id: SessionId,
    pub(crate) project: ProjectRow,
    pub(crate) slug: SessionSlug,
    /// `<agent> on <branch>`, fixed at creation (SE-11).
    pub(crate) name: String,
    /// The main checkout's branch when the session was created, or its short commit on a
    /// detached `HEAD`.
    pub(crate) branch: String,
    /// A single session always has an agent.
    pub(crate) agent: SessionAgent,
}

impl SingleRow {
    /// `<project>/<slug>`, the way callers name the session.
    pub(crate) fn reference(&self) -> SessionRef {
        SessionRef {
            project: self.project.name.clone(),
            slug: self.slug.clone(),
        }
    }
}

/// Any session in the store.
#[derive(Debug, Clone)]
pub(crate) enum SessionEntry {
    Worktree(SessionRecord),
    Single(SingleRow),
}

impl SessionEntry {
    pub(crate) fn id(&self) -> SessionId {
        match self {
            Self::Worktree(record) => record.row.id,
            Self::Single(row) => row.id,
        }
    }

    pub(crate) fn reference(&self) -> SessionRef {
        match self {
            Self::Worktree(record) => record.row.reference(),
            Self::Single(row) => row.reference(),
        }
    }

    /// The session's agent, if it has one; a single session always does.
    pub(crate) fn agent(&self) -> Option<&SessionAgent> {
        match self {
            Self::Worktree(record) => record.row.agent.as_ref(),
            Self::Single(row) => Some(&row.agent),
        }
    }
}

impl SessionPlace for SessionEntry {
    fn project(&self) -> &ProjectName {
        match self {
            Self::Worktree(record) => &record.row.project.name,
            Self::Single(row) => &row.project.name,
        }
    }

    fn mode(&self) -> SessionMode {
        match self {
            Self::Worktree(_) => SessionMode::Worktree,
            Self::Single(_) => SessionMode::Single,
        }
    }
}

/// What [`Store::insert_session`] needs; the session starts out [`SetupState::Creating`].
#[derive(Debug)]
pub(crate) struct NewSession<'a> {
    pub(crate) project: &'a ProjectRow,
    pub(crate) slug: &'a SessionSlug,
    pub(crate) branch: &'a str,
    pub(crate) base_branch: &'a str,
    pub(crate) worktree: &'a Path,
    /// The agent's key and first prompt.
    pub(crate) agent: Option<(&'a AgentKey, Option<&'a str>)>,
}

/// What [`Store::insert_single_session`] needs.
#[derive(Debug)]
pub(crate) struct NewSingleSession<'a> {
    pub(crate) project: &'a ProjectRow,
    pub(crate) slug: &'a SessionSlug,
    pub(crate) name: &'a str,
    pub(crate) branch: &'a str,
    pub(crate) agent: &'a AgentKey,
    pub(crate) first_prompt: Option<&'a str>,
}

const SELECT_SESSIONS: &str = "
    SELECT s.id, s.slug, s.branch, s.base_branch, s.worktree, s.setup, s.setup_error,
           s.database, s.stopped, s.broken, p.id, p.name, p.path, p.main_checkout_url,
           s.agent, s.agent_prompt, s.agent_launched, a.name, s.mode, s.name, s.merged,
           s.merged_from, s.merged_strategy, s.agent_conversation,
           a.resume_argument IS NOT NULL, s.pull_request_number, s.pull_request_state,
           s.pull_request_url
    FROM sessions s JOIN projects p ON p.id = s.project_id
    LEFT JOIN agents a ON a.key = s.agent";

impl Store {
    pub(crate) fn insert_session(
        &mut self,
        new: &NewSession<'_>,
    ) -> Result<SessionRow, StoreError> {
        self.connection.execute(
            "INSERT INTO sessions
                 (project_id, slug, branch, base_branch, worktree, setup, agent, agent_prompt)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                new.project.id.0,
                new.slug.as_str(),
                new.branch,
                new.base_branch,
                path_text(new.worktree)?,
                setup_text(SetupState::Creating),
                new.agent.map(|(key, _)| key.as_str()),
                new.agent.and_then(|(_, prompt)| prompt),
            ],
        )?;
        Ok(SessionRow {
            id: SessionId(self.connection.last_insert_rowid()),
            project: new.project.clone(),
            slug: new.slug.clone(),
            branch: new.branch.to_owned(),
            base_branch: new.base_branch.to_owned(),
            worktree: new.worktree.to_owned(),
            setup: SetupState::Creating,
            setup_error: None,
            database: None,
            stopped: false,
            broken: None,
            agent: new.agent.map(|(key, first_prompt)| SessionAgent {
                key: key.clone(),
                first_prompt: first_prompt.map(str::to_owned),
                launched: false,
                conversation: None,
                custom_name: None,
                resumable: false,
            }),
            merged: None,
            pull_request: None,
        })
    }

    pub(crate) fn insert_single_session(
        &mut self,
        new: &NewSingleSession<'_>,
    ) -> Result<SingleRow, StoreError> {
        self.connection.execute(
            "INSERT INTO sessions (project_id, mode, slug, name, branch, agent, agent_prompt)
             VALUES (?1, 'single', ?2, ?3, ?4, ?5, ?6)",
            params![
                new.project.id.0,
                new.slug.as_str(),
                new.name,
                new.branch,
                new.agent.as_str(),
                new.first_prompt,
            ],
        )?;
        Ok(SingleRow {
            id: SessionId(self.connection.last_insert_rowid()),
            project: new.project.clone(),
            slug: new.slug.clone(),
            name: new.name.to_owned(),
            branch: new.branch.to_owned(),
            agent: SessionAgent {
                key: new.agent.clone(),
                first_prompt: new.first_prompt.map(str::to_owned),
                launched: false,
                conversation: None,
                custom_name: None,
                resumable: false,
            },
        })
    }

    /// Every session, worktree sessions with what they own and their ports, by project
    /// name and then slug.
    pub(crate) fn sessions(&self) -> Result<Vec<SessionEntry>, StoreError> {
        let mut statement = self
            .connection
            .prepare(&format!("{SELECT_SESSIONS} ORDER BY p.name, s.slug"))?;
        let rows = statement
            .query_map([], session_columns)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(|row| self.entry(row)).collect()
    }

    /// The session `reference` names: a worktree session with what it owns and its ports,
    /// or a single session.
    pub(crate) fn session(
        &self,
        reference: &SessionRef,
    ) -> Result<Option<SessionEntry>, StoreError> {
        let Some(project) = self.project_by_name(&reference.project)? else {
            return Ok(None);
        };
        self.connection
            .query_row(
                &format!("{SELECT_SESSIONS} WHERE s.project_id = ?1 AND s.slug = ?2"),
                params![project.id.0, reference.slug.as_str()],
                session_columns,
            )
            .optional()?
            .map(|row| self.entry(row))
            .transpose()
    }

    fn entry(&self, columns: SessionColumns) -> Result<SessionEntry, StoreError> {
        Ok(match columns.parse()? {
            Parsed::Worktree(row) => SessionEntry::Worktree(SessionRecord {
                owned: self.owned(row.id)?,
                ports: self.ports(row.id)?,
                order: self.process_order(row.id)?,
                row,
            }),
            Parsed::Single(row) => SessionEntry::Single(row),
        })
    }

    /// The slugs `project`'s sessions use.
    pub(crate) fn session_slugs(&self, project: ProjectId) -> Result<Vec<String>, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT slug FROM sessions WHERE project_id = ?1")?;
        let slugs = statement
            .query_map([project.0], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(slugs)
    }

    pub(crate) fn set_setup(
        &mut self,
        session: SessionId,
        setup: SetupState,
        error: Option<&str>,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE sessions SET setup = ?2, setup_error = ?3 WHERE id = ?1",
            params![session.0, setup_text(setup), error],
        )?;
        Ok(())
    }

    /// Records what `{{database}}` stands for in `session`.
    pub(crate) fn set_database(
        &mut self,
        session: SessionId,
        database: &str,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE sessions SET database = ?2 WHERE id = ?1",
            params![session.0, database],
        )?;
        Ok(())
    }

    /// Records why `session` is broken, or that it isn't.
    pub(crate) fn set_broken(
        &mut self,
        session: SessionId,
        broken: Option<&str>,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE sessions SET broken = ?2 WHERE id = ?1",
            params![session.0, broken],
        )?;
        Ok(())
    }

    /// Records the pull request of `session` as the code host said, or that it has none.
    pub(crate) fn set_pull_request(
        &mut self,
        session: SessionId,
        pull_request: Option<&PullRequest>,
    ) -> Result<(), StoreError> {
        let number = pull_request
            .map(|pull_request| i64::try_from(pull_request.number))
            .transpose()
            .map_err(|_| StoreError::Corrupt("a pull request number out of range".to_owned()))?;
        self.connection.execute(
            "UPDATE sessions SET pull_request_number = ?2, pull_request_state = ?3,
                 pull_request_url = ?4
             WHERE id = ?1",
            params![
                session.0,
                number,
                pull_request.map(|pull_request| pull_request.state.as_str()),
                pull_request.map(|pull_request| pull_request.url.as_str()),
            ],
        )?;
        Ok(())
    }

    /// Records that Keep merged `session` as `merged` says.
    pub(crate) fn set_merged(
        &mut self,
        session: SessionId,
        merged: &Merged,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE sessions SET merged = ?2, merged_from = ?3, merged_strategy = ?4 WHERE id = ?1",
            params![
                session.0,
                merged.commit,
                merged.from,
                merged.strategy.as_str()
            ],
        )?;
        Ok(())
    }

    /// Records whether the user stopped `session`.
    pub(crate) fn set_stopped(
        &mut self,
        session: SessionId,
        stopped: bool,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE sessions SET stopped = ?2 WHERE id = ?1",
            params![session.0, stopped],
        )?;
        Ok(())
    }

    /// Records that `session`'s agent has launched in the conversation `conversation`
    /// names, `None` when its agent takes no id. It launches without its first prompt from
    /// now on, and resumes that conversation.
    pub(crate) fn set_agent_launched(
        &mut self,
        session: SessionId,
        conversation: Option<&ConversationId>,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE sessions SET agent_launched = 1, agent_conversation = ?2 WHERE id = ?1",
            params![session.0, conversation.map(ConversationId::as_str)],
        )?;
        Ok(())
    }

    /// Records `conversation`, which `session`'s agent reported, as its current one.
    pub(crate) fn set_agent_conversation(
        &mut self,
        session: SessionId,
        conversation: &ConversationId,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE sessions SET agent_conversation = ?2 WHERE id = ?1",
            params![session.0, conversation.as_str()],
        )?;
        Ok(())
    }

    /// Marks sessions whose setup never finished, because the host stopped during it, as
    /// failed. Returns how many there were.
    pub(crate) fn fail_unfinished_setups(&mut self, error: &str) -> Result<usize, StoreError> {
        // Their running step is where they stopped.
        self.connection.execute(
            "UPDATE setup_steps SET outcome = 'failed', error = ?1,
                 finished_at = CAST(unixepoch('subsec') * 1000 AS INTEGER)
             WHERE outcome = 'running'",
            [error],
        )?;
        Ok(self.connection.execute(
            "UPDATE sessions SET setup = ?1, setup_error = ?2 WHERE setup = ?3",
            params![
                setup_text(SetupState::Failed),
                error,
                setup_text(SetupState::Creating)
            ],
        )?)
    }

    /// Deletes the session and its port allocations. Fails while the session still owns a
    /// resource, so no ownership record is ever lost. Used by Cut and Keep once nothing is
    /// left, and by End.
    pub(crate) fn delete_session(&mut self, session: SessionId) -> Result<(), StoreError> {
        self.connection
            .execute("DELETE FROM sessions WHERE id = ?1", [session.0])?;
        Ok(())
    }
}

fn setup_text(setup: SetupState) -> &'static str {
    match setup {
        SetupState::Creating => "creating",
        SetupState::Ready => "ready",
        SetupState::Failed => "failed",
    }
}

/// A session's columns as SQLite returns them, before they are checked.
struct SessionColumns {
    id: i64,
    mode: String,
    slug: String,
    name: Option<String>,
    branch: String,
    base_branch: Option<String>,
    worktree: Option<String>,
    setup: Option<String>,
    setup_error: Option<String>,
    database: Option<String>,
    stopped: bool,
    broken: Option<String>,
    project: ProjectColumns,
    agent: Option<String>,
    agent_prompt: Option<String>,
    agent_launched: bool,
    agent_conversation: Option<String>,
    agent_name: Option<String>,
    /// The custom agent the key names has a resume argument; false for a built-in key.
    agent_custom_resumes: bool,
    merged: Option<String>,
    merged_from: Option<String>,
    merged_strategy: Option<String>,
    pull_request_number: Option<i64>,
    pull_request_state: Option<String>,
    pull_request_url: Option<String>,
}

/// A session's checked columns.
enum Parsed {
    Worktree(SessionRow),
    Single(SingleRow),
}

impl SessionColumns {
    fn parse(self) -> Result<Parsed, StoreError> {
        let id = self.id;
        let corrupt = |what: String| StoreError::Corrupt(format!("session {id}: {what}"));
        let slug = self
            .slug
            .parse()
            .map_err(|error| corrupt(format!("{error}")))?;
        let conversation = self
            .agent_conversation
            .map(|id| id.parse())
            .transpose()
            .map_err(|error| corrupt(format!("agent conversation: {error}")))?;
        let agent = self
            .agent
            .map(|key| {
                key.parse()
                    .map_err(|error| corrupt(format!("agent: {error}")))
                    .map(|key: AgentKey| {
                        let resumable = if self.agent_name.is_some() {
                            self.agent_custom_resumes
                        } else {
                            built_ins()
                                .iter()
                                .any(|built_in| built_in.key == key && built_in.resume.is_some())
                        };
                        SessionAgent {
                            key,
                            first_prompt: self.agent_prompt,
                            launched: self.agent_launched,
                            conversation,
                            custom_name: self.agent_name,
                            resumable,
                        }
                    })
            })
            .transpose()?;
        let project = self.project.parse()?;
        let mode: SessionMode = self
            .mode
            .parse()
            .map_err(|error| corrupt(format!("{error}")))?;
        if mode == SessionMode::Single {
            let (Some(name), Some(agent)) = (self.name, agent) else {
                return Err(corrupt(
                    "a single session without a name or agent".to_owned(),
                ));
            };
            return Ok(Parsed::Single(SingleRow {
                id: SessionId(id),
                project,
                slug,
                name,
                branch: self.branch,
                agent,
            }));
        }
        let (Some(base_branch), Some(worktree), Some(setup)) =
            (self.base_branch, self.worktree, self.setup)
        else {
            return Err(corrupt(
                "a worktree session without a base branch, worktree or setup".to_owned(),
            ));
        };
        let setup = match setup.as_str() {
            "creating" => SetupState::Creating,
            "ready" => SetupState::Ready,
            "failed" => SetupState::Failed,
            other => return Err(corrupt(format!("unknown setup state `{other}`"))),
        };
        let merged =
            merged(self.merged, self.merged_from, self.merged_strategy).map_err(corrupt)?;
        let pull_request = pull_request(
            self.pull_request_number,
            self.pull_request_state,
            self.pull_request_url,
        )
        .map_err(corrupt)?;
        Ok(Parsed::Worktree(SessionRow {
            id: SessionId(id),
            project,
            slug,
            branch: self.branch,
            base_branch,
            worktree: PathBuf::from(worktree),
            setup,
            setup_error: self.setup_error,
            database: self.database,
            stopped: self.stopped,
            broken: self.broken,
            agent,
            merged,
            pull_request,
        }))
    }
}

/// What Keep merged of a session, from its columns, which are all set or all `NULL`.
fn merged(
    commit: Option<String>,
    from: Option<String>,
    strategy: Option<String>,
) -> Result<Option<Box<Merged>>, String> {
    match (commit, from, strategy) {
        (Some(commit), Some(from), Some(strategy)) => Ok(Some(Box::new(Merged {
            commit,
            from,
            strategy: strategy.parse().map_err(|error| format!("{error}"))?,
        }))),
        (None, None, None) => Ok(None),
        _ => Err("a merge without its commits or strategy".to_owned()),
    }
}

/// A session's pull request from its columns, which are all set or all `NULL`.
fn pull_request(
    number: Option<i64>,
    state: Option<String>,
    url: Option<String>,
) -> Result<Option<Box<PullRequest>>, String> {
    let (Some(number), Some(state), Some(url)) = (number, state, url) else {
        return Ok(None);
    };
    Ok(Some(Box::new(PullRequest {
        number: u64::try_from(number).map_err(|_| format!("pull request number {number}"))?,
        state: state.parse().map_err(|error| format!("{error}"))?,
        url,
    })))
}

fn session_columns(row: &Row<'_>) -> rusqlite::Result<SessionColumns> {
    Ok(SessionColumns {
        id: row.get(0)?,
        slug: row.get(1)?,
        branch: row.get(2)?,
        base_branch: row.get(3)?,
        worktree: row.get(4)?,
        setup: row.get(5)?,
        setup_error: row.get(6)?,
        database: row.get(7)?,
        stopped: row.get(8)?,
        broken: row.get(9)?,
        project: project_columns_at(row, 10)?,
        agent: row.get(10 + PROJECT_COLUMNS)?,
        agent_prompt: row.get(11 + PROJECT_COLUMNS)?,
        agent_launched: row.get(12 + PROJECT_COLUMNS)?,
        agent_name: row.get(13 + PROJECT_COLUMNS)?,
        mode: row.get(14 + PROJECT_COLUMNS)?,
        name: row.get(15 + PROJECT_COLUMNS)?,
        merged: row.get(16 + PROJECT_COLUMNS)?,
        merged_from: row.get(17 + PROJECT_COLUMNS)?,
        merged_strategy: row.get(18 + PROJECT_COLUMNS)?,
        agent_conversation: row.get(19 + PROJECT_COLUMNS)?,
        agent_custom_resumes: row.get(20 + PROJECT_COLUMNS)?,
        pull_request_number: row.get(21 + PROJECT_COLUMNS)?,
        pull_request_state: row.get(22 + PROJECT_COLUMNS)?,
        pull_request_url: row.get(23 + PROJECT_COLUMNS)?,
    })
}
