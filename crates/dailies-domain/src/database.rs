//! Session databases (EN-3, ADR-0007).

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::Deserialize;

use crate::checkout_path::CheckoutPath;
use crate::env_file::{self, EnvKey};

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

impl FromStr for DatabaseMode {
    type Err = UnknownDatabaseMode;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "shared" => Ok(Self::Shared),
            "clone" => Ok(Self::Clone),
            "empty" => Ok(Self::Empty),
            _ => Err(UnknownDatabaseMode(text.to_owned())),
        }
    }
}

impl fmt::Display for DatabaseMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Text that names no database mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownDatabaseMode(String);

impl fmt::Display for UnknownDatabaseMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "there is no database mode `{}`; the database modes are: shared, clone, empty",
            self.0
        )
    }
}

impl Error for UnknownDatabaseMode {}

/// The database file a SQLite connection uses when its env file names none, as Laravel's
/// `database_path('database.sqlite')` does.
const DEFAULT_SQLITE_FILE: &str = "database/database.sqlite";

/// The port a MySQL connection uses when its env file names none.
const DEFAULT_MYSQL_PORT: u16 = 3306;

/// The host a MySQL connection uses when its env file names none, and where the host
/// reaches a Sail container.
const LOOPBACK: &str = "127.0.0.1";

/// The env file key Laravel's MySQL connection reads its certificate authority from.
pub const MYSQL_SSL_CA_KEY: &str = "MYSQL_ATTR_SSL_CA";

/// The names Sail gives its database containers, which only other containers can reach by
/// name.
const SAIL_HOSTS: [&str; 2] = ["mysql", "mariadb"];

/// The database connection a checkout's env file names (EN-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Connection {
    /// A SQLite database: the file, inside the checkout.
    Sqlite(CheckoutPath),
    /// A database on a MySQL server, one of the project's shared services.
    Mysql(Mysql),
}

/// A MySQL connection (ADR-0007).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mysql {
    /// Where the server listens, as the host reaches it.
    pub server: Server,
    /// The host the env file names, as written: the server's host, or the name of a Sail
    /// container. `None` when it names none, and the server is on loopback.
    pub named_host: Option<String>,
    /// The main checkout's database.
    pub database: String,
    /// The app's own login, which gets access to the session database.
    pub app: Login,
    /// The values the session's env file needs so that its processes, which run on the
    /// host, reach [`server`](Self::server). Empty when the env file already names it.
    pub env_values: BTreeMap<EnvKey, String>,
    /// The certificate authority file the app checks the server's certificate against, as
    /// Laravel's `MYSQL_ATTR_SSL_CA` names it.
    pub ssl_ca: Option<PathBuf>,
}

/// A database server's address.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Server {
    pub host: String,
    pub port: u16,
}

impl Mysql {
    /// Whether the env file names a Sail database container as the host, which the host
    /// reaches on loopback at the port Sail forwards to it.
    pub fn is_sail(&self) -> bool {
        self.named_host
            .as_deref()
            .is_some_and(|host| SAIL_HOSTS.contains(&host))
    }
}

impl fmt::Display for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}

impl FromStr for Server {
    type Err = ServerError;

    /// Reads `host:port`, as [`Display`](fmt::Display) writes it.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = || ServerError(text.to_owned());
        let (host, port) = text.rsplit_once(':').ok_or_else(invalid)?;
        if host.is_empty() {
            return Err(invalid());
        }
        Ok(Self {
            host: host.to_owned(),
            port: port.parse().map_err(|_| invalid())?,
        })
    }
}

/// Text that isn't a server's `host:port`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerError(String);

impl fmt::Display for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is not a server's host:port", self.0)
    }
}

impl Error for ServerError {}

/// A database user and its password.
#[derive(Clone, PartialEq, Eq)]
pub struct Login {
    pub user: String,
    pub password: String,
}

impl fmt::Debug for Login {
    /// Leaves the password out, so it never reaches a log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Login")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// The connection that `env`, the text of the env file of the checkout at `checkout`,
/// names through `keys`, the `[database.connection] keys` such as `DB_*`: the engine in
/// `<prefix>CONNECTION`, and for SQLite the file in `<prefix>DATABASE`.
pub fn connection(keys: &str, env: &str, checkout: &Path) -> Result<Connection, ConnectionError> {
    let prefix = key_prefix(keys).ok_or_else(|| ConnectionError::Keys(keys.to_owned()))?;
    let connection_key = format!("{prefix}CONNECTION");
    let engine = env_file::value(env, &connection_key).ok_or(ConnectionError::NoConnection {
        key: connection_key,
    })?;
    match engine.as_str() {
        "sqlite" => {
            let database = env_file::value(env, &format!("{prefix}DATABASE")).unwrap_or_default();
            sqlite_file(&database, checkout).map(Connection::Sqlite)
        }
        "mysql" => mysql(prefix, env).map(Connection::Mysql),
        _ => Err(ConnectionError::Unsupported(engine)),
    }
}

/// What every key `keys`, the `[database.connection] keys`, names starts with: `DB_` for
/// `DB_*`. `None` when `keys` isn't a prefix followed by `*`.
pub fn key_prefix(keys: &str) -> Option<&str> {
    keys.strip_suffix('*')
}

/// The MySQL connection `env` names through the keys that start with `prefix`, with
/// Laravel's defaults for what it leaves out: `127.0.0.1`, port 3306, and `root` with no
/// password. A host that is a Sail container's name is reached on loopback instead, at
/// the port Sail forwards to it, which the session's env file then names (ADR-0007).
fn mysql(prefix: &str, env: &str) -> Result<Mysql, ConnectionError> {
    let key = |name: &str| format!("{prefix}{name}");
    let read = |name: &str| env_file::value(env, &key(name)).filter(|value| !value.is_empty());
    // The port `full_key` names, which isn't always one of the connection's keys.
    let port = |full_key: String| match env_file::value(env, &full_key)
        .filter(|value| !value.is_empty())
    {
        None => Ok(DEFAULT_MYSQL_PORT),
        Some(value) => value.parse().map_err(|_| ConnectionError::Port {
            key: full_key,
            value,
        }),
    };
    let named_host = read("HOST");
    let host = named_host.clone().unwrap_or_else(|| LOOPBACK.to_owned());
    let (server, env_values) = if SAIL_HOSTS.contains(&host.as_str()) {
        // Sail's compose file publishes the container's port at FORWARD_DB_PORT.
        let server = Server {
            host: LOOPBACK.to_owned(),
            port: port(format!("FORWARD_{prefix}PORT"))?,
        };
        let values = [
            (key("HOST"), server.host.clone()),
            (key("PORT"), server.port.to_string()),
        ]
        .into_iter()
        .map(|(name, value)| name.parse().map(|name| (name, value)))
        .collect::<Result<_, _>>()
        .map_err(|_| ConnectionError::Keys(format!("{prefix}*")))?;
        (server, values)
    } else {
        (
            Server {
                host,
                port: port(key("PORT"))?,
            },
            BTreeMap::new(),
        )
    };
    Ok(Mysql {
        server,
        named_host,
        database: read("DATABASE").ok_or_else(|| ConnectionError::NoDatabase {
            key: key("DATABASE"),
        })?,
        app: Login {
            user: read("USERNAME").unwrap_or_else(|| "root".to_owned()),
            password: env_file::value(env, &key("PASSWORD")).unwrap_or_default(),
        },
        env_values,
        ssl_ca: env_file::value(env, MYSQL_SSL_CA_KEY)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from),
    })
}

/// The engine of a session database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Engine {
    Sqlite,
    Mysql,
}

impl Engine {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Mysql => "mysql",
        }
    }
}

impl FromStr for Engine {
    type Err = UnknownEngine;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "sqlite" => Ok(Self::Sqlite),
            "mysql" => Ok(Self::Mysql),
            _ => Err(UnknownEngine(text.to_owned())),
        }
    }
}

/// An engine name [`Engine`] doesn't know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownEngine(String);

impl fmt::Display for UnknownEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is not a database engine", self.0)
    }
}

impl Error for UnknownEngine {}

/// The URL a database client such as a GUI client or `mysql` connects to `database` on
/// `server` with: `mysql://<user>:<password>@<host>:<port>/<database>`, each part
/// percent-encoded so any character reads back as itself. It holds the password, so it is
/// never logged.
pub fn mysql_url(login: &Login, server: &Server, database: &str) -> String {
    format!(
        "{MYSQL_SCHEME}{}:{}@{}:{}/{}",
        percent_encode(&login.user),
        percent_encode(&login.password),
        server.host,
        server.port,
        percent_encode(database)
    )
}

/// `text` with every byte but RFC 3986's unreserved characters percent-encoded.
fn percent_encode(text: &str) -> String {
    use std::fmt::Write as _;

    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            // Writing to a String can't fail.
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// A session database as its ownership record names it (NF-6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbRef {
    /// A SQLite file, by absolute path.
    SqliteFile(PathBuf),
    /// A database on a MySQL server, written `mysql://<host>:<port>/<name>`.
    Mysql { server: Server, name: String },
}

/// How an owned MySQL database's record starts.
const MYSQL_SCHEME: &str = "mysql://";

impl fmt::Display for DbRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SqliteFile(path) => write!(f, "{}", path.display()),
            Self::Mysql { server, name } => write!(f, "{MYSQL_SCHEME}{server}/{name}"),
        }
    }
}

impl FromStr for DbRef {
    type Err = DbRefError;

    /// Parses a record Dailies wrote: a MySQL database's, or else a SQLite file's path.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let Some(rest) = text.strip_prefix(MYSQL_SCHEME) else {
            return Ok(Self::SqliteFile(PathBuf::from(text)));
        };
        let invalid = || DbRefError(text.to_owned());
        let (address, name) = rest.split_once('/').ok_or_else(invalid)?;
        let (host, port) = address.rsplit_once(':').ok_or_else(invalid)?;
        if host.is_empty() || name.is_empty() {
            return Err(invalid());
        }
        Ok(Self::Mysql {
            server: Server {
                host: host.to_owned(),
                port: port.parse().map_err(|_| invalid())?,
            },
            name: name.to_owned(),
        })
    }
}

/// An ownership record of a session database that Dailies couldn't have written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbRefError(String);

impl fmt::Display for DbRefError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is not a session database Dailies recorded", self.0)
    }
}

impl Error for DbRefError {}

/// The login that creates session databases and grants the app access to them
/// (ADR-0007): `user`, the `[database.admin] user`, with the password that the env file
/// `env` gives `password_env`, or none. Without an admin user, the app's own login `app`.
pub fn admin_login(
    user: Option<&str>,
    password_env: Option<&str>,
    env: &str,
    app: &Login,
) -> Login {
    let Some(user) = user else {
        return app.clone();
    };
    Login {
        user: user.to_owned(),
        password: password_env
            .and_then(|key| env_file::value(env, key))
            .unwrap_or_default(),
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
    /// The env file doesn't name the main checkout's MySQL database.
    NoDatabase { key: String },
    /// A port that isn't a number from 0 to 65535.
    Port { key: String, value: String },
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
                 the supported connections are: sqlite, mysql"
            ),
            Self::NoDatabase { key } => write!(
                f,
                "the env file doesn't set {key}, so there is no main checkout database to \
                 start from"
            ),
            Self::Port { key, value } => write!(f, "{key} = `{value}` is not a port number"),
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
    use std::path::PathBuf;

    use super::*;

    const MAIN: &str = "/repos/shop";

    #[test]
    fn database_modes_round_trip_through_their_names_and_others_are_refused() {
        for mode in [
            DatabaseMode::Shared,
            DatabaseMode::Clone,
            DatabaseMode::Empty,
        ] {
            assert_eq!(mode.as_str().parse::<DatabaseMode>(), Ok(mode));
        }
        let error = "copy".parse::<DatabaseMode>().unwrap_err();
        assert_eq!(
            error.to_string(),
            "there is no database mode `copy`; the database modes are: shared, clone, empty"
        );
    }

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

    fn mysql(env: &str) -> Mysql {
        match connection("DB_*", env, Path::new(MAIN)) {
            Ok(Connection::Mysql(mysql)) => mysql,
            other => panic!("not a MySQL connection: {other:?}"),
        }
    }

    fn login(user: &str, password: &str) -> Login {
        Login {
            user: user.to_owned(),
            password: password.to_owned(),
        }
    }

    #[test]
    fn a_mysql_connection_is_read_from_the_host_port_database_and_login_keys() {
        let mysql = mysql(
            "DB_CONNECTION=mysql\nDB_HOST=127.0.0.1\nDB_PORT=3307\nDB_DATABASE=shop\n\
             DB_USERNAME=shop_app\nDB_PASSWORD='s3cret pass'\n",
        );

        assert_eq!(
            mysql,
            Mysql {
                server: Server {
                    host: "127.0.0.1".to_owned(),
                    port: 3307
                },
                named_host: Some("127.0.0.1".to_owned()),
                database: "shop".to_owned(),
                app: login("shop_app", "s3cret pass"),
                env_values: BTreeMap::new(),
                ssl_ca: None,
            }
        );
    }

    fn env_values(pairs: &[(&str, &str)]) -> BTreeMap<EnvKey, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.parse().unwrap(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn a_sail_container_host_becomes_loopback_and_the_forwarded_port_in_the_session_env() {
        for host in ["mysql", "mariadb"] {
            let mysql = mysql(&format!(
                "DB_CONNECTION=mysql\nDB_HOST={host}\nDB_PORT=3306\nDB_DATABASE=vensure\n\
                 FORWARD_DB_PORT=33060\n"
            ));

            assert_eq!(
                mysql.server,
                Server {
                    host: "127.0.0.1".to_owned(),
                    port: 33060
                },
                "{host}"
            );
            assert_eq!(
                mysql.env_values,
                env_values(&[("DB_HOST", "127.0.0.1"), ("DB_PORT", "33060")]),
                "{host}"
            );
            assert_eq!(mysql.named_host.as_deref(), Some(host));
            assert!(mysql.is_sail(), "{host}");
        }
    }

    #[test]
    fn a_sail_container_without_a_forwarded_port_is_reached_on_3306() {
        let mysql = mysql("DB_CONNECTION=mysql\nDB_HOST=mysql\nDB_PORT=3310\nDB_DATABASE=shop\n");

        assert_eq!(mysql.server.to_string(), "127.0.0.1:3306");
        assert_eq!(
            mysql.env_values,
            env_values(&[("DB_HOST", "127.0.0.1"), ("DB_PORT", "3306")])
        );
    }

    #[test]
    fn a_mysql_connection_without_host_port_or_login_uses_laravels_defaults() {
        let mysql = mysql("DB_CONNECTION=mysql\nDB_DATABASE=shop\n");

        assert_eq!(mysql.server.to_string(), "127.0.0.1:3306");
        assert_eq!(mysql.app, login("root", ""));
        assert!(mysql.env_values.is_empty());
        assert_eq!(mysql.named_host, None);
        assert!(!mysql.is_sail());
    }

    #[test]
    fn a_host_that_is_no_sail_container_is_not_sail() {
        let mysql = mysql("DB_CONNECTION=mysql\nDB_HOST=db.internal\nDB_DATABASE=shop\n");

        assert_eq!(mysql.named_host.as_deref(), Some("db.internal"));
        assert!(!mysql.is_sail());
    }

    #[test]
    fn the_key_prefix_is_the_keys_without_their_star() {
        assert_eq!(key_prefix("DB_*"), Some("DB_"));
        assert_eq!(key_prefix("DB_"), None);
    }

    #[test]
    fn a_mysql_connection_needs_a_database_and_a_numeric_port() {
        assert_eq!(
            connection("DB_*", "DB_CONNECTION=mysql\n", Path::new(MAIN)),
            Err(ConnectionError::NoDatabase {
                key: "DB_DATABASE".to_owned()
            })
        );
        assert_eq!(
            connection(
                "DB_*",
                "DB_CONNECTION=mysql\nDB_DATABASE=shop\nDB_PORT=mysql\n",
                Path::new(MAIN)
            )
            .unwrap_err()
            .to_string(),
            "DB_PORT = `mysql` is not a port number"
        );
    }

    #[test]
    fn the_admin_login_is_the_admin_user_with_the_password_its_env_key_holds() {
        let env = "DB_USERNAME=sail\nDB_PASSWORD=password\nROOT_PASSWORD=r00t\n";
        let app = login("sail", "password");

        assert_eq!(
            admin_login(Some("root"), Some("DB_PASSWORD"), env, &app),
            login("root", "password")
        );
        assert_eq!(
            admin_login(Some("admin"), Some("ROOT_PASSWORD"), env, &app),
            login("admin", "r00t")
        );
        assert_eq!(
            admin_login(Some("root"), Some("MISSING"), env, &app),
            login("root", "")
        );
        assert_eq!(
            admin_login(Some("root"), None, env, &app),
            login("root", "")
        );
    }

    #[test]
    fn without_an_admin_user_the_app_login_is_the_admin_login() {
        let app = login("root", "secret");

        assert_eq!(admin_login(None, Some("DB_PASSWORD"), "", &app), app);
    }

    #[test]
    fn an_owned_mysql_database_is_recorded_as_its_server_and_name() {
        let owned = DbRef::Mysql {
            server: Server {
                host: "127.0.0.1".to_owned(),
                port: 33060,
            },
            name: "vensure_feat_x".to_owned(),
        };

        assert_eq!(owned.to_string(), "mysql://127.0.0.1:33060/vensure_feat_x");
        assert_eq!("mysql://127.0.0.1:33060/vensure_feat_x".parse(), Ok(owned));
    }

    #[test]
    fn an_owned_sqlite_database_is_recorded_as_its_files_path() {
        let path = "/home/me/.dailies/worktrees/shop/feat-x/database/database.sqlite";

        let owned: DbRef = path.parse().unwrap();

        assert_eq!(owned, DbRef::SqliteFile(PathBuf::from(path)));
        assert_eq!(owned.to_string(), path);
    }

    #[test]
    fn a_mysql_record_without_a_port_or_name_is_not_one_dailies_wrote() {
        for text in [
            "mysql://127.0.0.1/shop_x",
            "mysql://127.0.0.1:x/shop_x",
            "mysql://127.0.0.1:3306/",
            "mysql://127.0.0.1:3306",
        ] {
            assert!(text.parse::<DbRef>().is_err(), "{text:?} parsed");
        }
    }

    #[test]
    fn the_password_never_shows_in_debug_output() {
        let shown = format!("{:?}", login("shop_app", "s3cret"));

        assert!(!shown.contains("s3cret"), "{shown}");
    }

    #[test]
    fn the_engine_is_read_from_the_connection_key_with_the_keys_prefix() {
        let env = "APP_DB_CONNECTION=sqlite\nAPP_DB_DATABASE=app.sqlite\nDB_CONNECTION=pgsql\n";

        assert_eq!(
            connection("APP_DB_*", env, Path::new(MAIN)),
            Ok(sqlite("app.sqlite"))
        );
        assert_eq!(
            connection("DB_*", env, Path::new(MAIN))
                .unwrap_err()
                .to_string(),
            "Dailies can't make session databases for the `pgsql` connection yet; the \
             supported connections are: sqlite, mysql"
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
