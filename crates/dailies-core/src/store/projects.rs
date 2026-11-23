//! Projects in the store (PR-1).

use std::path::{Path, PathBuf};

use dailies_domain::naming::ProjectName;
use dailies_domain::project::{MainCheckoutUrl, ProjectId};
use rusqlite::{OptionalExtension, Row, params};

use super::{Store, StoreError};

/// A project as the store holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProjectRow {
    pub(crate) id: ProjectId,
    pub(crate) name: ProjectName,
    /// The main checkout, canonical.
    pub(crate) path: PathBuf,
    /// Where the user's own setup serves the main checkout, if they said.
    pub(crate) main_checkout_url: Option<MainCheckoutUrl>,
}

const SELECT_PROJECTS: &str = "SELECT id, name, path, main_checkout_url FROM projects";

impl Store {
    pub(crate) fn insert_project(
        &mut self,
        name: &ProjectName,
        path: &Path,
        main_checkout_url: Option<&MainCheckoutUrl>,
    ) -> Result<ProjectRow, StoreError> {
        self.connection.execute(
            "INSERT INTO projects (name, path, main_checkout_url) VALUES (?1, ?2, ?3)",
            params![
                name.as_str(),
                path_text(path)?,
                main_checkout_url.map(MainCheckoutUrl::as_str)
            ],
        )?;
        Ok(ProjectRow {
            id: ProjectId(self.connection.last_insert_rowid()),
            name: name.clone(),
            path: path.to_owned(),
            main_checkout_url: main_checkout_url.cloned(),
        })
    }

    /// Every project, in the order they were added.
    pub(crate) fn projects(&self) -> Result<Vec<ProjectRow>, StoreError> {
        let mut statement = self
            .connection
            .prepare(&format!("{SELECT_PROJECTS} ORDER BY id"))?;
        let rows = statement
            .query_map([], project_columns)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(ProjectColumns::parse).collect()
    }

    /// Sets or clears where `project`'s main checkout is served.
    pub(crate) fn set_main_checkout_url(
        &mut self,
        project: ProjectId,
        url: Option<&MainCheckoutUrl>,
    ) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE projects SET main_checkout_url = ?2 WHERE id = ?1",
            params![project.0, url.map(MainCheckoutUrl::as_str)],
        )?;
        Ok(())
    }

    /// The names of `project`'s sessions, single and worktree, by name: a worktree
    /// session's is its branch.
    pub(crate) fn session_names_of(&self, project: ProjectId) -> Result<Vec<String>, StoreError> {
        let mut statement = self.connection.prepare(
            "SELECT COALESCE(name, branch) AS shown FROM sessions WHERE project_id = ?1
             ORDER BY shown",
        )?;
        let names = statement
            .query_map([project.0], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(names)
    }

    /// Deletes `project`, which must have no sessions left.
    pub(crate) fn delete_project(&mut self, project: ProjectId) -> Result<(), StoreError> {
        self.connection
            .execute("DELETE FROM projects WHERE id = ?1", [project.0])?;
        Ok(())
    }

    pub(crate) fn project_by_name(
        &self,
        name: &ProjectName,
    ) -> Result<Option<ProjectRow>, StoreError> {
        self.connection
            .query_row(
                &format!("{SELECT_PROJECTS} WHERE name = ?1"),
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
                &format!("{SELECT_PROJECTS} WHERE path = ?1"),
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
    main_checkout_url: Option<String>,
}

impl ProjectColumns {
    pub(super) fn parse(self) -> Result<ProjectRow, StoreError> {
        let corrupt = |error: &dyn std::fmt::Display| {
            StoreError::Corrupt(format!("project {}: {error}", self.id))
        };
        let name = self.name.parse().map_err(|error| corrupt(&error))?;
        let main_checkout_url = self
            .main_checkout_url
            .as_deref()
            .map(str::parse)
            .transpose()
            .map_err(|error| corrupt(&error))?;
        Ok(ProjectRow {
            id: ProjectId(self.id),
            name,
            path: PathBuf::from(self.path),
            main_checkout_url,
        })
    }
}

/// Reads `id, name, path, main_checkout_url` starting at the row's first column.
fn project_columns(row: &Row<'_>) -> rusqlite::Result<ProjectColumns> {
    project_columns_at(row, 0)
}

/// How many columns [`project_columns_at`] reads.
pub(super) const PROJECT_COLUMNS: usize = 4;

/// Reads `id, name, path, main_checkout_url` starting at column `first`.
pub(super) fn project_columns_at(row: &Row<'_>, first: usize) -> rusqlite::Result<ProjectColumns> {
    Ok(ProjectColumns {
        id: row.get(first)?,
        name: row.get(first + 1)?,
        path: row.get(first + 2)?,
        main_checkout_url: row.get(first + 3)?,
    })
}

/// Paths are stored as text, so they have to be valid UTF-8.
pub(super) fn path_text(path: &Path) -> Result<&str, StoreError> {
    path.to_str()
        .ok_or_else(|| StoreError::NotUtf8(path.to_owned()))
}
