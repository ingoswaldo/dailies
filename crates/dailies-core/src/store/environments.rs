//! What the Environment tab shows of a worktree session's setup, as setup recorded it
//! (EN-3, EN-4, EN-9): its setup steps, its session database's details, the env keys Dailies
//! last wrote and the process source of the last process listing. Sessions made before
//! these were recorded have none of them.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dailies_domain::database::{DatabaseMode, Engine};
use dailies_domain::environment::ProcessName;
use dailies_domain::session::SessionId;
use rusqlite::{OptionalExtension, Row, params};

use super::{Store, StoreError};

/// A session database as setup made it, or found it for a `shared` session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatabaseDetails {
    pub(crate) engine: Engine,
    /// `host:port` of a MySQL server; the database file of SQLite.
    pub(crate) server: String,
    pub(crate) mode: DatabaseMode,
    /// The main checkout's database a `clone` copied.
    pub(crate) source: Option<String>,
    /// `[database] after`, as written in the config, when it ran.
    pub(crate) after: Option<String>,
}

/// How a setup step ended, or that it hasn't yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StepOutcome {
    Running,
    Done,
    Failed(String),
}

/// One setup step as the store holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StepRow {
    pub(crate) position: u32,
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) started_at: SystemTime,
    pub(crate) finished_at: Option<SystemTime>,
    pub(crate) outcome: StepOutcome,
}

/// What a worktree session's setup recorded for the Environment tab.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct EnvironmentRecord {
    pub(crate) database: Option<DatabaseDetails>,
    /// The env file setup rewrote, as the config names it.
    pub(crate) env_file: Option<String>,
    /// The keys it wrote the last time it rewrote the env file, in order.
    pub(crate) env_keys: Option<Vec<String>>,
    /// Where the last process listing came from, such as `php artisan dev`.
    pub(crate) process_source: Option<String>,
    pub(crate) steps: Vec<StepRow>,
}

impl Store {
    /// What `session`'s setup recorded for the Environment tab.
    pub(crate) fn environment(&self, session: SessionId) -> Result<EnvironmentRecord, StoreError> {
        let corrupt = |what: String| StoreError::Corrupt(format!("session {}: {what}", session.0));
        let Some(columns) = self
            .connection
            .query_row(
                "SELECT database_engine, database_server, database_mode, database_source,
                        database_after, env_file, env_keys, process_source
                 FROM sessions WHERE id = ?1",
                [session.0],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, Option<String>>(6)?,
                        row.get::<_, Option<String>>(7)?,
                    ))
                },
            )
            .optional()?
        else {
            return Ok(EnvironmentRecord::default());
        };
        let (engine, server, mode, source, after, env_file, env_keys, process_source) = columns;
        let database = match (engine, server, mode) {
            (Some(engine), Some(server), Some(mode)) => Some(DatabaseDetails {
                engine: engine
                    .parse()
                    .map_err(|error| corrupt(format!("{error}")))?,
                server,
                mode: mode.parse().map_err(|error| corrupt(format!("{error}")))?,
                source,
                after,
            }),
            _ => None,
        };
        let env_keys = env_keys
            .map(|keys| serde_json::from_str(&keys))
            .transpose()
            .map_err(|error| corrupt(format!("env keys: {error}")))?;
        Ok(EnvironmentRecord {
            database,
            env_file,
            env_keys,
            process_source,
            steps: self.setup_steps(session)?,
        })
    }

    /// Records the details of `session`'s database.
    pub(crate) fn set_database_details(
        &mut self,
        session: SessionId,
        details: &DatabaseDetails,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE sessions SET database_engine = ?2, database_server = ?3, database_mode = ?4,
                                 database_source = ?5, database_after = ?6
             WHERE id = ?1",
            params![
                session.0,
                details.engine.as_str(),
                details.server,
                details.mode.as_str(),
                details.source,
                details.after,
            ],
        )?;
        Ok(())
    }

    /// Records that `session`'s env file `file` was just rewritten with `keys`, in order.
    pub(crate) fn set_env_written(
        &mut self,
        session: SessionId,
        file: &str,
        keys: &[String],
    ) -> Result<(), StoreError> {
        let keys = serde_json::to_string(keys)
            .map_err(|error| StoreError::Corrupt(format!("env keys: {error}")))?;
        self.connection.execute(
            "UPDATE sessions SET env_file = ?2, env_keys = ?3 WHERE id = ?1",
            params![session.0, file, keys],
        )?;
        Ok(())
    }

    /// Records where `session`'s processes were just listed from, and their order.
    pub(crate) fn set_process_listing(
        &mut self,
        session: SessionId,
        source: &str,
        order: &[ProcessName],
    ) -> Result<(), StoreError> {
        let transaction = self.connection.transaction()?;
        transaction.execute(
            "UPDATE sessions SET process_source = ?2 WHERE id = ?1",
            params![session.0, source],
        )?;
        transaction.execute(
            "UPDATE port_allocations SET position = NULL WHERE session_id = ?1",
            [session.0],
        )?;
        for (position, name) in (0_i64..).zip(order) {
            transaction.execute(
                "UPDATE port_allocations SET position = ?3 WHERE session_id = ?1 AND process = ?2",
                params![session.0, name.as_str(), position],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Records that `session`'s setup step at `position` started at `at`.
    pub(crate) fn start_setup_step(
        &mut self,
        session: SessionId,
        position: u32,
        label: &str,
        detail: &str,
        at: SystemTime,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "INSERT INTO setup_steps (session_id, position, label, detail, started_at, outcome)
             VALUES (?1, ?2, ?3, ?4, ?5, 'running')",
            params![session.0, position, label, detail, millis(at)],
        )?;
        Ok(())
    }

    /// Records that `session`'s setup step at `position` ended at `at`: done, now saying
    /// `label` and `detail`, or failed with `error`.
    pub(crate) fn finish_setup_step(
        &mut self,
        session: SessionId,
        position: u32,
        label: &str,
        detail: &str,
        at: SystemTime,
        error: Option<&str>,
    ) -> Result<(), StoreError> {
        let outcome = if error.is_some() { "failed" } else { "done" };
        self.connection.execute(
            "UPDATE setup_steps SET label = ?3, detail = ?4, finished_at = ?5, outcome = ?6,
                                    error = ?7
             WHERE session_id = ?1 AND position = ?2",
            params![
                session.0,
                position,
                label,
                detail,
                millis(at),
                outcome,
                error
            ],
        )?;
        Ok(())
    }

    /// `session`'s setup steps, in order.
    fn setup_steps(&self, session: SessionId) -> Result<Vec<StepRow>, StoreError> {
        let mut statement = self.connection.prepare(
            "SELECT position, label, detail, started_at, finished_at, outcome, error
             FROM setup_steps WHERE session_id = ?1 ORDER BY position",
        )?;
        let rows = statement
            .query_map([session.0], step_columns)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(row, outcome, error)| {
                let outcome = match (outcome.as_str(), error) {
                    ("running", None) => StepOutcome::Running,
                    ("done", None) => StepOutcome::Done,
                    ("failed", Some(error)) => StepOutcome::Failed(error),
                    (other, _) => {
                        return Err(StoreError::Corrupt(format!(
                            "session {}: setup step outcome `{other}`",
                            session.0
                        )));
                    }
                };
                Ok(StepRow { outcome, ..row })
            })
            .collect()
    }

    /// The order `session`'s processes were last listed in, then any not listed since, by
    /// name.
    pub(crate) fn process_order(&self, session: SessionId) -> Result<Vec<ProcessName>, StoreError> {
        let mut statement = self.connection.prepare(
            "SELECT process FROM port_allocations WHERE session_id = ?1
             ORDER BY position IS NULL, position, process",
        )?;
        let names = statement
            .query_map([session.0], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        names
            .into_iter()
            .map(|name| {
                name.parse()
                    .map_err(|error| StoreError::Corrupt(format!("session {}: {error}", session.0)))
            })
            .collect()
    }
}

/// A step's columns, its outcome and error still unread.
fn step_columns(row: &Row<'_>) -> rusqlite::Result<(StepRow, String, Option<String>)> {
    Ok((
        StepRow {
            position: row.get(0)?,
            label: row.get(1)?,
            detail: row.get(2)?,
            started_at: time_at(row.get(3)?),
            finished_at: row.get::<_, Option<i64>>(4)?.map(time_at),
            outcome: StepOutcome::Running,
        },
        row.get(5)?,
        row.get(6)?,
    ))
}

/// `at` in milliseconds since the Unix epoch.
fn millis(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .unwrap_or_default()
}

/// The time `millis` milliseconds after the Unix epoch.
fn time_at(millis: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(u64::try_from(millis).unwrap_or_default())
}
