//! MySQL session databases (ADR-0007): made on the project's MySQL server, one of its
//! shared services, with an admin login, and cloned from the main checkout's database with
//! SQL that runs on the server. So the host needs no MySQL client tools, and no row leaves
//! the server.

use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;

use dailies_domain::database::{Login, MYSQL_SSL_CA_KEY, Server};
use dailies_domain::naming::ProjectName;
use sqlx::mysql::{
    MySqlConnectOptions, MySqlConnection, MySqlDatabaseError, MySqlRow, MySqlSslMode,
};
use sqlx::{AssertSqlSafe, ConnectOptions, Connection, Executor, Row};

/// How long connecting to the server may take before Dailies takes it to be down.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// MySQL's error number for `CREATE DATABASE` of a name the server already has.
const ER_DB_CREATE_EXISTS: u16 = 1007;

/// The session settings a clone copies rows under: foreign keys aren't checked, as tables
/// fill in name order; a `0` in an auto-increment column stays `0`; and no strict mode,
/// so rows the main checkout's database already holds are copied as they are.
const CLONE_SETTINGS: &str =
    "SET SESSION foreign_key_checks = 0, SESSION sql_mode = 'NO_AUTO_VALUE_ON_ZERO'";

/// A database's default character set and collation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Charset {
    character_set: String,
    collation: String,
}

/// How a connection to `server` uses TLS. sqlx's default, `Preferred`, falls back to plain
/// text and accepts any certificate, which is fine only while nothing leaves this computer.
fn ssl_mode(server: &Server) -> MySqlSslMode {
    if is_local(server) {
        MySqlSslMode::Preferred
    } else {
        MySqlSslMode::VerifyIdentity
    }
}

/// Whether `server` is on this computer, so nothing sent to it crosses a network.
fn is_local(server: &Server) -> bool {
    let host = server.host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

/// A connection to a project's MySQL server with the admin login.
#[derive(Debug)]
pub(crate) struct MysqlAdmin {
    connection: MySqlConnection,
    server: Server,
}

impl MysqlAdmin {
    /// Logs in to `server` as `login`. A server that doesn't answer means the shared
    /// services of `project` aren't running; Dailies never starts them (ADR-0002).
    ///
    /// The admin login goes to a server on another computer only over TLS, once its
    /// certificate is verified against the public authorities or the one in `ssl_ca`.
    pub(crate) async fn connect(
        project: &ProjectName,
        server: &Server,
        login: &Login,
        ssl_ca: Option<&Path>,
    ) -> Result<Self, MysqlError> {
        let mut options = MySqlConnectOptions::new()
            .host(&server.host)
            .port(server.port)
            .username(&login.user)
            .password(&login.password)
            .ssl_mode(ssl_mode(server))
            // A clone's copies run long by design; sqlx would warn about each one.
            .disable_statement_logging();
        if let Some(ssl_ca) = ssl_ca {
            options = options.ssl_ca(ssl_ca);
        }
        let unreachable = |source| MysqlError::Unreachable {
            project: project.clone(),
            server: server.clone(),
            source,
        };
        match tokio::time::timeout(CONNECT_TIMEOUT, MySqlConnection::connect_with(&options)).await {
            Err(_) => Err(unreachable(None)),
            Ok(Err(source @ sqlx::Error::Io(_))) => Err(unreachable(Some(source))),
            Ok(Err(source @ sqlx::Error::Tls(_))) => Err(MysqlError::Unverified {
                server: server.clone(),
                source,
            }),
            Ok(Err(source)) => Err(MysqlError::Login {
                server: server.clone(),
                user: login.user.clone(),
                source,
            }),
            Ok(Ok(connection)) => Ok(Self {
                connection,
                server: server.clone(),
            }),
        }
    }

    /// The character set and collation of the database `name`, or `None` when the server
    /// has no such database.
    pub(crate) async fn charset(&mut self, name: &str) -> Result<Option<Charset>, MysqlError> {
        let rows = self
            .rows(
                "SELECT DEFAULT_CHARACTER_SET_NAME, DEFAULT_COLLATION_NAME \
                 FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = ?",
                &[name],
                || format!("look up the database {name}"),
            )
            .await?;
        rows.first()
            .map(|row| {
                Ok(Charset {
                    character_set: self.text(row, 0)?,
                    collation: self.text(row, 1)?,
                })
            })
            .transpose()
    }

    /// Creates the database `name` with `charset`, or the server's default without one.
    /// Fails when the server already has a database by that name: it isn't Dailies'.
    pub(crate) async fn create(
        &mut self,
        name: &str,
        charset: Option<&Charset>,
    ) -> Result<(), MysqlError> {
        let statement = match charset {
            Some(Charset {
                character_set,
                collation,
            }) => format!(
                "CREATE DATABASE {} CHARACTER SET {} COLLATE {}",
                identifier(name),
                identifier(character_set),
                identifier(collation)
            ),
            None => format!("CREATE DATABASE {}", identifier(name)),
        };
        match self.connection.execute(AssertSqlSafe(statement)).await {
            Ok(_) => Ok(()),
            Err(sqlx::Error::Database(error))
                if error
                    .try_downcast_ref::<MySqlDatabaseError>()
                    .is_some_and(|error| error.number() == ER_DB_CREATE_EXISTS) =>
            {
                Err(MysqlError::Exists {
                    server: self.server.clone(),
                    name: name.to_owned(),
                })
            }
            Err(source) => Err(self.failed(format!("create the database {name}"), source)),
        }
    }

    /// Gives `user`, the app's own user, every privilege on the database `name`, from each
    /// host the server knows the user from.
    pub(crate) async fn grant(&mut self, name: &str, user: &str) -> Result<(), MysqlError> {
        let hosts = self
            .rows(
                "SELECT Host FROM mysql.user WHERE User = ?",
                &[user],
                || format!("look up the user {user}"),
            )
            .await?;
        if hosts.is_empty() {
            return Err(MysqlError::NoAppUser {
                server: self.server.clone(),
                user: user.to_owned(),
            });
        }
        for host in hosts {
            let statement = format!(
                "GRANT ALL PRIVILEGES ON {}.* TO {}@{}",
                identifier(name),
                string(user),
                string(&self.text(&host, 0)?)
            );
            self.run(statement, || format!("give {user} access to {name}"))
                .await?;
        }
        Ok(())
    }

    /// Copies the database `main` into `copy`, an empty database [`create`](Self::create)
    /// made: each table as `SHOW CREATE TABLE` defines it, which keeps its indexes, foreign
    /// keys and next auto-increment value, then its rows with `INSERT … SELECT`; then the
    /// views, triggers and routines. Triggers come after the rows, so copying doesn't fire
    /// them.
    pub(crate) async fn copy_database(&mut self, main: &str, copy: &str) -> Result<(), MysqlError> {
        let definitions = self.definitions(main).await?;
        self.run(CLONE_SETTINGS.to_owned(), || "set up the copy".to_owned())
            .await?;
        self.run(format!("USE {}", identifier(copy)), || {
            format!("open the database {copy}")
        })
        .await?;
        for table in &definitions.tables {
            self.run(table.create.clone(), || {
                format!("create the table {}", table.name)
            })
            .await?;
            let columns = table
                .columns
                .iter()
                .map(|column| identifier(column))
                .collect::<Vec<_>>()
                .join(", ");
            let statement = format!(
                "INSERT INTO {copy}.{table} ({columns}) SELECT {columns} FROM {main}.{table}",
                copy = identifier(copy),
                main = identifier(main),
                table = identifier(&table.name),
            );
            self.run(statement, || format!("copy the rows of {}", table.name))
                .await?;
        }
        self.create_views(&definitions.views).await?;
        for object in definitions.triggers.iter().chain(&definitions.routines) {
            sqlx::query("SET SESSION sql_mode = ?")
                .bind(&object.sql_mode)
                .execute(&mut self.connection)
                .await
                .map_err(|source| self.failed(format!("create {}", object.name), source))?;
            self.run(object.create.clone(), || format!("create {}", object.name))
                .await?;
        }
        Ok(())
    }

    /// Creates `views`, each as soon as the views it reads from exist: a view that fails is
    /// tried again after the others, until a round creates none.
    async fn create_views(&mut self, views: &[Definition]) -> Result<(), MysqlError> {
        let mut pending: Vec<&Definition> = views.iter().collect();
        while !pending.is_empty() {
            let mut failed = Vec::new();
            let mut last_error = None;
            for view in &pending {
                if let Err(error) = self
                    .connection
                    .execute(AssertSqlSafe(view.create.clone()))
                    .await
                {
                    failed.push(*view);
                    last_error = Some((view.name.clone(), error));
                }
            }
            if failed.len() == pending.len()
                && let Some((name, source)) = last_error
            {
                return Err(self.failed(format!("create {name}"), source));
            }
            pending = failed;
        }
        Ok(())
    }

    /// What makes up the database `main`, read with `main` as the current database, so the
    /// definitions name its tables without it and recreate them wherever they run.
    async fn definitions(&mut self, main: &str) -> Result<Definitions, MysqlError> {
        self.run(format!("USE {}", identifier(main)), || {
            format!("open the database {main}")
        })
        .await?;
        let mut definitions = Definitions::default();

        let tables = self
            .rows(
                "SELECT TABLE_NAME, TABLE_TYPE FROM information_schema.TABLES \
                 WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME",
                &[main],
                || format!("list the tables of {main}"),
            )
            .await?;
        for row in tables {
            let (name, kind) = (self.text(&row, 0)?, self.text(&row, 1)?);
            if kind == "VIEW" {
                let shown = self.show(&format!("VIEW {}", identifier(&name))).await?;
                definitions.views.push(Definition {
                    name: format!("the view {name}"),
                    create: self.text(&shown, 1)?,
                    sql_mode: String::new(),
                });
                continue;
            }
            let shown = self.show(&format!("TABLE {}", identifier(&name))).await?;
            // Generated columns compute their values, so none is copied into them.
            let columns = self
                .rows(
                    "SELECT COLUMN_NAME FROM information_schema.COLUMNS \
                     WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? AND GENERATION_EXPRESSION = '' \
                     ORDER BY ORDINAL_POSITION",
                    &[main, &name],
                    || format!("list the columns of {name}"),
                )
                .await?;
            definitions.tables.push(Table {
                create: self.text(&shown, 1)?,
                columns: columns
                    .iter()
                    .map(|row| self.text(row, 0))
                    .collect::<Result<_, _>>()?,
                name,
            });
        }

        // In the order they fire, so triggers on the same event keep their order.
        let triggers = self
            .rows(
                "SELECT TRIGGER_NAME FROM information_schema.TRIGGERS WHERE TRIGGER_SCHEMA = ? \
                 ORDER BY EVENT_OBJECT_TABLE, ACTION_TIMING, EVENT_MANIPULATION, ACTION_ORDER",
                &[main],
                || format!("list the triggers of {main}"),
            )
            .await?;
        for row in triggers {
            let name = self.text(&row, 0)?;
            let shown = self.show(&format!("TRIGGER {}", identifier(&name))).await?;
            definitions.triggers.push(Definition {
                name: format!("the trigger {name}"),
                sql_mode: self.text(&shown, 1)?,
                create: self.text(&shown, 2)?,
            });
        }

        let routines = self
            .rows(
                "SELECT ROUTINE_NAME, ROUTINE_TYPE FROM information_schema.ROUTINES \
                 WHERE ROUTINE_SCHEMA = ? ORDER BY ROUTINE_NAME",
                &[main],
                || format!("list the routines of {main}"),
            )
            .await?;
        for row in routines {
            let (name, kind) = (self.text(&row, 0)?, self.text(&row, 1)?);
            let shown = self.show(&format!("{kind} {}", identifier(&name))).await?;
            definitions.routines.push(Definition {
                name: format!("the {} {name}", kind.to_lowercase()),
                sql_mode: self.text(&shown, 1)?,
                create: self.text(&shown, 2)?,
            });
        }
        Ok(definitions)
    }

    /// The rows `query` returns with `arguments` bound to its `?`s. `action` says what it
    /// was for.
    async fn rows(
        &mut self,
        query: &'static str,
        arguments: &[&str],
        action: impl FnOnce() -> String,
    ) -> Result<Vec<MySqlRow>, MysqlError> {
        let mut query = sqlx::query(query);
        for argument in arguments {
            query = query.bind(*argument);
        }
        match query.fetch_all(&mut self.connection).await {
            Ok(rows) => Ok(rows),
            Err(source) => Err(self.failed(action(), source)),
        }
    }

    /// Column `index` of `row` as text. `SHOW` and `information_schema` give some columns
    /// as sets or binary strings, so the type isn't checked; a `NULL`, such as a routine's
    /// definition the admin may not see, fails.
    fn text(&self, row: &MySqlRow, index: usize) -> Result<String, MysqlError> {
        row.try_get_unchecked::<String, _>(index)
            .map_err(|source| self.failed("read what the server answered".to_owned(), source))
    }

    /// What `SHOW CREATE <what>` returns.
    async fn show(&mut self, what: &str) -> Result<MySqlRow, MysqlError> {
        self.connection
            .fetch_one(AssertSqlSafe(format!("SHOW CREATE {what}")))
            .await
            .map_err(|source| self.failed(format!("read the definition of {what}"), source))
    }

    /// Drops the database `name`; one that is already gone is nothing to drop. The caller
    /// checks that an ownership record names it (NF-6).
    pub(crate) async fn drop_database(&mut self, name: &str) -> Result<(), MysqlError> {
        self.run(
            format!("DROP DATABASE IF EXISTS {}", identifier(name)),
            || format!("drop the database {name}"),
        )
        .await
    }

    /// Logs out.
    pub(crate) async fn close(self) {
        // The server ends the session either way; nothing is lost when this fails.
        let _ = self.connection.close().await;
    }

    /// Runs `statement`, which takes no arguments, so it goes as plain text: `USE`,
    /// `GRANT` and most definitions can't be prepared. `action` says what it was for.
    async fn run(
        &mut self,
        statement: String,
        action: impl FnOnce() -> String,
    ) -> Result<(), MysqlError> {
        match self.connection.execute(AssertSqlSafe(statement)).await {
            Ok(_) => Ok(()),
            Err(source) => Err(self.failed(action(), source)),
        }
    }

    fn failed(&self, action: String, source: sqlx::Error) -> MysqlError {
        MysqlError::Failed {
            action,
            server: self.server.clone(),
            source,
        }
    }
}

/// What makes up a database, as its definitions.
#[derive(Debug, Default)]
struct Definitions {
    tables: Vec<Table>,
    views: Vec<Definition>,
    triggers: Vec<Definition>,
    routines: Vec<Definition>,
}

/// A table's definition and the columns its rows are copied through.
#[derive(Debug)]
struct Table {
    name: String,
    /// The statement that creates it.
    create: String,
    columns: Vec<String>,
}

/// A view's, trigger's or routine's definition, and the `sql_mode` it was made under.
#[derive(Debug)]
struct Definition {
    /// What it is, for errors: "the view x".
    name: String,
    /// The statement that creates it.
    create: String,
    sql_mode: String,
}

/// `name` as a quoted identifier.
fn identifier(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// `value` as a quoted string, for statements such as `GRANT` that take no arguments.
fn string(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "''"))
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum MysqlError {
    #[error("the shared services for {project} aren't running (tried {server})")]
    Unreachable {
        project: ProjectName,
        server: Server,
        /// Nothing when connecting took too long.
        #[source]
        source: Option<sqlx::Error>,
    },
    #[error(
        "could not make a verified TLS connection to the MySQL server at {server}; when its \
         certificate comes from a private authority, set {MYSQL_SSL_CA_KEY} in the env file \
         to that authority's certificate"
    )]
    Unverified {
        server: Server,
        #[source]
        source: sqlx::Error,
    },
    #[error("could not log in to the MySQL server at {server} as {user}")]
    Login {
        server: Server,
        user: String,
        #[source]
        source: sqlx::Error,
    },
    #[error(
        "the MySQL server at {server} already has a database named {name}, which Dailies \
         didn't create, so it was left as it is; drop or rename it to use this session name"
    )]
    Exists { server: Server, name: String },
    #[error(
        "the MySQL server at {server} has no user {user}, the env file's app user, to give \
         the session database to"
    )]
    NoAppUser { server: Server, user: String },
    #[error("could not {action} on the MySQL server at {server}")]
    Failed {
        action: String,
        server: Server,
        #[source]
        source: sqlx::Error,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_server_on_this_computer_may_skip_verified_tls() {
        for (host, is_local) in [
            ("127.0.0.1", true),
            ("localhost", true),
            ("::1", true),
            ("[::1]", true),
            ("192.168.1.20", false),
            ("db.example.com", false),
            ("localhost.example.com", false),
        ] {
            let server = Server {
                host: host.to_owned(),
                port: 3306,
            };
            let mode = ssl_mode(&server);
            assert_eq!(matches!(mode, MySqlSslMode::Preferred), is_local, "{host}");
            assert_eq!(
                matches!(mode, MySqlSslMode::VerifyIdentity),
                !is_local,
                "{host}"
            );
        }
    }
}
