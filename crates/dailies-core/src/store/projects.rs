//! Projects in the store (PR-1).

use std::path::{Path, PathBuf};

use dailies_domain::naming::ProjectName;
use dailies_domain::project::ProjectId;
use rusqlite::{OptionalExtension, Row, params};

use super::{Store, StoreError};

/// A project as the store holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProjectRow {
    pub(crate) id: ProjectId,
    pub(crate) name: ProjectName,
    /// The main checkout, canonical.
    pub(crate) path: PathBuf,
}

impl Store {
    pub(crate) fn insert_project(
        &mut self,
        name: &ProjectName,
        path: &Path,
    ) -> Result<ProjectRow, StoreError> {
        self.connection.execute(
            "INSERT INTO projects (name, path) VALUES (?1, ?2)",
            params![name.as_str(), path_text(path)?],
        )?;
        Ok(ProjectRow {
            id: ProjectId(self.connection.last_insert_rowid()),
            name: name.clone(),
            path: path.to_owned(),
        })
    }

    pub(crate) fn project_by_name(
        &self,
        name: &ProjectName,
    ) -> Result<Option<ProjectRow>, StoreError> {
        self.connection
            .query_row(
                "SELECT id, name, path FROM projects WHERE name = ?1",
                [name.as_str()],
                project_columns,
            )
            .optional()?
            .map(ProjectColumns::parse)
            .transpose()
    }

    pub(crate) fn project_by_path(&self, path: &Path) -> Result<Option<ProjectRow>, StoreError> {
        self.connection
            .query_row(
                "SELECT id, name, path FROM projects WHERE path = ?1",
                [path_text(path)?],
                project_columns,
            )
            .optional()?
            .map(ProjectColumns::parse)
            .transpose()
    }

    pub(crate) fn project_names(&self) -> Result<Vec<String>, StoreError> {
        let mut statement = self.connection.prepare("SELECT name FROM projects")?;
        let names = statement
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(names)
    }
}

/// A project's columns as SQLite returns them, before they are checked.
pub(super) struct ProjectColumns {
    id: i64,
    name: String,
    path: String,
}

impl ProjectColumns {
    pub(super) fn parse(self) -> Result<ProjectRow, StoreError> {
        let name = self
            .name
            .parse()
            .map_err(|error| StoreError::Corrupt(format!("project {}: {error}", self.id)))?;
        Ok(ProjectRow {
            id: ProjectId(self.id),
            name,
            path: PathBuf::from(self.path),
        })
    }
}

/// Reads `id, name, path` starting at the row's first column.
fn project_columns(row: &Row<'_>) -> rusqlite::Result<ProjectColumns> {
    project_columns_at(row, 0)
}

/// Reads `id, name, path` starting at column `first`.
pub(super) fn project_columns_at(row: &Row<'_>, first: usize) -> rusqlite::Result<ProjectColumns> {
    Ok(ProjectColumns {
        id: row.get(first)?,
        name: row.get(first + 1)?,
        path: row.get(first + 2)?,
    })
}

/// Paths are stored as text, so they have to be valid UTF-8.
pub(super) fn path_text(path: &Path) -> Result<&str, StoreError> {
    path.to_str()
        .ok_or_else(|| StoreError::NotUtf8(path.to_owned()))
}
