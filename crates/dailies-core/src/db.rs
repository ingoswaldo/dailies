//! Session databases (EN-3, architecture §4.5): made from the connection the session's
//! copied env file names. SQLite for now; MySQL follows ADR-0007.

mod sqlite;

pub(crate) use sqlite::{SqliteError, clone_sqlite, create_sqlite, remove_sqlite};
