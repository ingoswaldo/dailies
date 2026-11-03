//! Port allocations (EN-5): each session process keeps its port for the session's life.

use std::collections::{BTreeMap, HashSet};

use dailies_domain::environment::ProcessName;
use dailies_domain::session::SessionId;
use rusqlite::params;

use super::{Store, StoreError};

impl Store {
    /// Every port allocated to any session.
    pub(crate) fn allocated_ports(&self) -> Result<HashSet<u16>, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT port FROM port_allocations")?;
        let ports = statement
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(ports)
    }

    pub(crate) fn record_port(
        &mut self,
        session: SessionId,
        process: &ProcessName,
        port: u16,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "INSERT INTO port_allocations (session_id, process, port) VALUES (?1, ?2, ?3)",
            params![session.0, process.as_str(), port],
        )?;
        Ok(())
    }

    /// The ports of `session`'s processes.
    pub(crate) fn ports(
        &self,
        session: SessionId,
    ) -> Result<BTreeMap<ProcessName, u16>, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT process, port FROM port_allocations WHERE session_id = ?1")?;
        let rows = statement
            .query_map([session.0], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, u16>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(process, port)| {
                let process = process.parse().map_err(|error| {
                    StoreError::Corrupt(format!("session {}: {error}", session.0))
                })?;
                Ok((process, port))
            })
            .collect()
    }
}
