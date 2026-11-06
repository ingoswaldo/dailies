//! Session databases (EN-3, architecture §4.5): made from the connection the session's
//! copied env file names: SQLite files in the worktree, and MySQL databases on the
//! project's shared services (ADR-0007).

mod mysql;
mod sqlite;

pub(crate) use mysql::{MysqlAdmin, MysqlError};
pub(crate) use sqlite::{SqliteError, clone_sqlite, create_sqlite, remove_sqlite};
