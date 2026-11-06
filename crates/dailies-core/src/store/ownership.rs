//! Owned resources (NF-6): the single record of what Dailies created, and so of what it
//! may remove. Each is recorded the moment it exists, before the next setup step runs
//! (architecture principle 10).

use dailies_domain::session::{OwnedResource, ResourceKind, SessionId};
use rusqlite::params;

use super::{Store, StoreError};

impl Store {
    pub(crate) fn record_owned(
        &mut self,
        session: SessionId,
        resource: &OwnedResource,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "INSERT INTO owned_resources (session_id, kind, name) VALUES (?1, ?2, ?3)",
            params![session.0, resource.kind.as_str(), resource.name],
        )?;
        Ok(())
    }

    /// What `session` owns, oldest first.
    pub(crate) fn owned(&self, session: SessionId) -> Result<Vec<OwnedResource>, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT kind, name FROM owned_resources WHERE session_id = ?1 ORDER BY id")?;
        let rows = statement
            .query_map([session.0], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(kind, name)| {
                let kind: ResourceKind = kind.parse().map_err(|error| {
                    StoreError::Corrupt(format!("session {}: {error}", session.0))
                })?;
                Ok(OwnedResource { kind, name })
            })
            .collect()
    }

    /// Forgets `resource` once it has been removed.
    pub(crate) fn forget_owned(
        &mut self,
        session: SessionId,
        resource: &OwnedResource,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "DELETE FROM owned_resources WHERE session_id = ?1 AND kind = ?2 AND name = ?3",
            params![session.0, resource.kind.as_str(), resource.name],
        )?;
        Ok(())
    }
}
