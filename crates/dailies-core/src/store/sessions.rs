//! Sessions in the store (SE-2, SE-7).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dailies_domain::agent::AgentKey;
use dailies_domain::environment::ProcessName;
use dailies_domain::naming::{SessionRef, SessionSlug};
use dailies_domain::project::ProjectId;
use dailies_domain::session::{OwnedResource, SessionId, SetupState};
use dailies_domain::session_url::SessionHost;
use rusqlite::{OptionalExtension, Row, params};

use super::projects::{PROJECT_COLUMNS, ProjectColumns, path_text, project_columns_at};
use super::{ProjectRow, Store, StoreError};

/// A session as the store holds it.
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
}

/// A session's agent, as the store holds it (SE-10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionAgent {
    /// The key of the agent definition it launches with.
    pub(crate) key: AgentKey,
    /// What its first launch is sent.
    pub(crate) first_prompt: Option<String>,
    /// It has launched before, so it launches without the first prompt.
    pub(crate) launched: bool,
    /// The name of the custom agent the key names, when there is one.
    pub(crate) custom_name: Option<String>,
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

/// A session with what it owns and its ports.
#[derive(Debug, Clone)]
pub(crate) struct SessionRecord {
    pub(crate) row: SessionRow,
    pub(crate) owned: Vec<OwnedResource>,
    pub(crate) ports: BTreeMap<ProcessName, u16>,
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

const SELECT_SESSIONS: &str = "
    SELECT s.id, s.slug, s.branch, s.base_branch, s.worktree, s.setup, s.setup_error,
           s.database, s.stopped, s.broken, p.id, p.name, p.path, p.main_checkout_url,
           s.agent, s.agent_prompt, s.agent_launched, a.name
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
                custom_name: None,
            }),
        })
    }

    /// Every session, by project name and then slug.
    fn sessions(&self) -> Result<Vec<SessionRow>, StoreError> {
        let mut statement = self
            .connection
            .prepare(&format!("{SELECT_SESSIONS} ORDER BY p.name, s.slug"))?;
        let rows = statement
            .query_map([], session_columns)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(SessionColumns::parse).collect()
    }

    /// Every session with what it owns and its ports, by project name and then slug.
    pub(crate) fn session_records(&self) -> Result<Vec<SessionRecord>, StoreError> {
        self.sessions()?
            .into_iter()
            .map(|row| self.record(row))
            .collect()
    }

    /// The session `reference` names, with what it owns and its ports.
    pub(crate) fn session_record(
        &self,
        reference: &SessionRef,
    ) -> Result<Option<SessionRecord>, StoreError> {
        let Some(project) = self.project_by_name(&reference.project)? else {
            return Ok(None);
        };
        self.session(project.id, &reference.slug)?
            .map(|row| self.record(row))
            .transpose()
    }

    fn record(&self, row: SessionRow) -> Result<SessionRecord, StoreError> {
        Ok(SessionRecord {
            owned: self.owned(row.id)?,
            ports: self.ports(row.id)?,
            row,
        })
    }

    fn session(
        &self,
        project: ProjectId,
        slug: &SessionSlug,
    ) -> Result<Option<SessionRow>, StoreError> {
        self.connection
            .query_row(
                &format!("{SELECT_SESSIONS} WHERE s.project_id = ?1 AND s.slug = ?2"),
                params![project.0, slug.as_str()],
                session_columns,
            )
            .optional()?
            .map(SessionColumns::parse)
            .transpose()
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

    /// Records that `session`'s agent has launched, so it launches without its first prompt
    /// from now on.
    pub(crate) fn set_agent_launched(&mut self, session: SessionId) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE sessions SET agent_launched = 1 WHERE id = ?1",
            [session.0],
        )?;
        Ok(())
    }

    /// Marks sessions whose setup never finished, because the host stopped during it, as
    /// failed. Returns how many there were.
    pub(crate) fn fail_unfinished_setups(&mut self, error: &str) -> Result<usize, StoreError> {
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
    /// resource, so no ownership record is ever lost.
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
    slug: String,
    branch: String,
    base_branch: String,
    worktree: String,
    setup: String,
    setup_error: Option<String>,
    database: Option<String>,
    stopped: bool,
    broken: Option<String>,
    project: ProjectColumns,
    agent: Option<String>,
    agent_prompt: Option<String>,
    agent_launched: bool,
    agent_name: Option<String>,
}

impl SessionColumns {
    fn parse(self) -> Result<SessionRow, StoreError> {
        let corrupt = |what: String| StoreError::Corrupt(format!("session {}: {what}", self.id));
        let slug = self
            .slug
            .parse()
            .map_err(|error| corrupt(format!("{error}")))?;
        let setup = match self.setup.as_str() {
            "creating" => SetupState::Creating,
            "ready" => SetupState::Ready,
            "failed" => SetupState::Failed,
            other => return Err(corrupt(format!("unknown setup state `{other}`"))),
        };
        let agent = self
            .agent
            .map(|key| {
                key.parse()
                    .map_err(|error| corrupt(format!("agent: {error}")))
                    .map(|key| SessionAgent {
                        key,
                        first_prompt: self.agent_prompt,
                        launched: self.agent_launched,
                        custom_name: self.agent_name,
                    })
            })
            .transpose()?;
        Ok(SessionRow {
            id: SessionId(self.id),
            project: self.project.parse()?,
            slug,
            branch: self.branch,
            base_branch: self.base_branch,
            worktree: PathBuf::from(self.worktree),
            setup,
            setup_error: self.setup_error,
            database: self.database,
            stopped: self.stopped,
            broken: self.broken,
            agent,
        })
    }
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
    })
}
