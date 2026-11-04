//! Session databases (EN-3, ADR-0007).

use std::error::Error;
use std::fmt;
use std::path::Path;

use serde::Deserialize;

use crate::checkout_path::CheckoutPath;
use crate::env_file;

/// How a worktree session gets its database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DatabaseMode {
    /// The session uses the main checkout's database.
    Shared,
    /// The session database starts as a copy of the main checkout's database.
    Clone,
    /// The session database starts empty.
    Empty,
}

impl DatabaseMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Clone => "clone",
            Self::Empty => "empty",
        }
    }
}

/// The database file a SQLite connection uses when its env file names none, as Laravel's
/// `database_path('database.sqlite')` does.
const DEFAULT_SQLITE_FILE: &str = "database/database.sqlite";

/// The database connection a checkout's env file names (EN-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Connection {
    /// A SQLite database: the file, inside the checkout.
    Sqlite(CheckoutPath),
}

/// The connection that `env`, the text of the env file of the checkout at `checkout`,
/// names through `keys`, the `[database.connection] keys` such as `DB_*`: the engine in
/// `<prefix>CONNECTION`, and for SQLite the file in `<prefix>DATABASE`.
pub fn connection(keys: &str, env: &str, checkout: &Path) -> Result<Connection, ConnectionError> {
    let prefix = keys
        .strip_suffix('*')
        .ok_or_else(|| ConnectionError::Keys(keys.to_owned()))?;
    let connection_key = format!("{prefix}CONNECTION");
    let engine = env_file::value(env, &connection_key).ok_or(ConnectionError::NoConnection {
        key: connection_key,
    })?;
    match engine.as_str() {
        "sqlite" => {
            let database = env_file::value(env, &format!("{prefix}DATABASE")).unwrap_or_default();
            sqlite_file(&database, checkout).map(Connection::Sqlite)
        }
        _ => Err(ConnectionError::Unsupported(engine)),
    }
}

/// The file inside `checkout` that `database`, the value of `DB_DATABASE`, names: a path
/// relative to the checkout, as `php artisan` runs there, or an absolute one inside it.
/// [`DEFAULT_SQLITE_FILE`] when it is empty.
fn sqlite_file(database: &str, checkout: &Path) -> Result<CheckoutPath, ConnectionError> {
    if database.is_empty() {
        return Ok(DEFAULT_SQLITE_FILE
            .parse()
            .expect("the default SQLite file is a checkout path"));
    }
    let outside = || ConnectionError::SqliteOutside(database.to_owned());
    // SQLite's name for a database that lives only in memory.
    if database == ":memory:" {
        return Err(outside());
    }
    let path = Path::new(database);
    let relative = if path.is_absolute() {
        path.strip_prefix(checkout).map_err(|_| outside())?
    } else {
        path
    };
    relative
        .to_str()
        .and_then(|relative| relative.parse().ok())
        .ok_or_else(outside)
}

/// Why a checkout's database connection can't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionError {
    /// `[database.connection] keys` isn't a prefix followed by `*`.
    Keys(String),
    /// The env file doesn't set the key that names the engine.
    NoConnection { key: String },
    /// An engine Dailies can't make session databases for yet.
    Unsupported(String),
    /// A SQLite database that isn't a file inside the checkout, such as `:memory:`, so the
    /// session can't have its own at the same place in its worktree.
    SqliteOutside(String),
}

impl fmt::Display for ConnectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keys(keys) => write!(
                f,
                "[database.connection] keys = \"{keys}\" is not supported; use a prefix \
                 followed by `*`, such as \"DB_*\""
            ),
            Self::NoConnection { key } => write!(f, "the env file doesn't set {key}"),
            Self::Unsupported(engine) => write!(
                f,
                "Dailies can't make session databases for the `{engine}` connection yet; \
                 the supported connections are: sqlite"
            ),
            Self::SqliteOutside(database) => write!(
                f,
                "the SQLite database `{database}` is not a file inside the main checkout, so \
                 the session can't have its own copy at the same place in its worktree"
            ),
        }
    }
}

impl Error for ConnectionError {}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "/repos/shop";

    fn sqlite(path: &str) -> Connection {
        Connection::Sqlite(path.parse().unwrap())
    }

    #[test]
    fn a_sqlite_connection_without_a_database_uses_laravels_default_file() {
        for env in [
            "DB_CONNECTION=sqlite\n",
            "DB_CONNECTION=sqlite\nDB_DATABASE=\n",
        ] {
            assert_eq!(
                connection("DB_*", env, Path::new(MAIN)),
                Ok(sqlite("database/database.sqlite")),
                "{env:?}"
            );
        }
    }

    #[test]
    fn a_sqlite_database_is_a_path_relative_to_the_checkout_or_an_absolute_one_inside_it() {
        for (database, file) in [
            ("storage/app.sqlite", "storage/app.sqlite"),
            ("./storage/app.sqlite", "storage/app.sqlite"),
            ("/repos/shop/storage/app.sqlite", "storage/app.sqlite"),
            ("'/repos/shop/data base.sqlite'", "data base.sqlite"),
        ] {
            let env = format!("DB_CONNECTION=sqlite\nDB_DATABASE={database}\n");
            assert_eq!(
                connection("DB_*", &env, Path::new(MAIN)),
                Ok(sqlite(file)),
                "{database:?}"
            );
        }
    }

    #[test]
    fn a_sqlite_database_outside_the_checkout_or_in_memory_is_refused() {
        for database in [
            "/var/db/shop.sqlite",
            "/repos/shop-old/database.sqlite",
            "../shared.sqlite",
            "/repos/shop",
            ":memory:",
        ] {
            let env = format!("DB_CONNECTION=sqlite\nDB_DATABASE={database}\n");
            assert_eq!(
                connection("DB_*", &env, Path::new(MAIN)),
                Err(ConnectionError::SqliteOutside(database.to_owned())),
                "{database:?}"
            );
        }
    }

    #[test]
    fn the_engine_is_read_from_the_connection_key_with_the_keys_prefix() {
        let env = "APP_DB_CONNECTION=sqlite\nAPP_DB_DATABASE=app.sqlite\nDB_CONNECTION=mysql\n";

        assert_eq!(
            connection("APP_DB_*", env, Path::new(MAIN)),
            Ok(sqlite("app.sqlite"))
        );
        assert_eq!(
            connection("DB_*", env, Path::new(MAIN))
                .unwrap_err()
                .to_string(),
            "Dailies can't make session databases for the `mysql` connection yet; the \
             supported connections are: sqlite"
        );
        assert_eq!(
            connection("DB_*", "DB_DATABASE=shop\n", Path::new(MAIN))
                .unwrap_err()
                .to_string(),
            "the env file doesn't set DB_CONNECTION"
        );
        assert_eq!(
            connection("DATABASE_URL", env, Path::new(MAIN)),
            Err(ConnectionError::Keys("DATABASE_URL".to_owned()))
        );
    }
}
