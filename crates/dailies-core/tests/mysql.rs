//! MySQL session databases on shared services (EN-3, ADR-0007, NF-6): a worktree session
//! gets a clone of the main checkout's database or an empty one on the same server, made
//! with an admin login and SQL alone; the app user gets access to it; and cutting or
//! keeping drops only a database Dailies recorded as its own, never the main checkout's.
//!
//! These tests need a MySQL server: set `DAILIES_TEST_MYSQL_URL` to an admin login on one,
//! such as `mysql://root:password@127.0.0.1:3306` (CI runs a MySQL 8.4 container). Without
//! it they pass without checking anything, except the one that needs no server.

#![allow(
    clippy::unwrap_used,
    clippy::print_stderr,
    reason = "test helpers panic and print like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fmt::Write as _;
use std::path::PathBuf;

use dailies_core::api::{BeforeDelete, ErrorKind, KeepChoices, SessionChoices};
use dailies_core::view_models::KeepOutcomeView;
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection, MySqlRow};
use sqlx::{AssertSqlSafe, Connection, Executor, Row};
use support::{TestHost, project, write};

/// `text` as SQL to run: the tests build theirs from names they made.
fn sql(text: impl Into<String>) -> AssertSqlSafe<String> {
    AssertSqlSafe(text.into())
}

/// The environment variable that names the test server.
const URL_VARIABLE: &str = "DAILIES_TEST_MYSQL_URL";

/// The MySQL server `DAILIES_TEST_MYSQL_URL` names, reached from loopback.
#[derive(Clone)]
struct Server {
    host: String,
    port: u16,
    user: String,
    password: String,
}

impl Server {
    /// The test server, or `None` (after saying so) when `DAILIES_TEST_MYSQL_URL` isn't set.
    fn from_env() -> Option<Self> {
        let Ok(url) = std::env::var(URL_VARIABLE) else {
            eprintln!("{URL_VARIABLE} isn't set; skipped a MySQL test");
            return None;
        };
        let rest = url
            .strip_prefix("mysql://")
            .unwrap_or_else(|| panic!("{URL_VARIABLE} doesn't start with mysql://"));
        let (login, address) = rest.rsplit_once('@').expect("mysql://user:password@host");
        let (user, password) = login.split_once(':').unwrap_or((login, ""));
        let address = address.trim_end_matches('/');
        let (host, port) = address.rsplit_once(':').unwrap_or((address, "3306"));
        Some(Self {
            host: host.to_owned(),
            port: port.parse().expect("a port number"),
            user: user.to_owned(),
            password: password.to_owned(),
        })
    }

    fn options(&self) -> MySqlConnectOptions {
        MySqlConnectOptions::new()
            .host(&self.host)
            .port(self.port)
            .username(&self.user)
            .password(&self.password)
    }

    /// A connection as the admin, to `database` when one is named.
    async fn admin(&self, database: Option<&str>) -> MySqlConnection {
        let options = self.options();
        let options = match database {
            Some(database) => options.database(database),
            None => options,
        };
        MySqlConnection::connect_with(&options)
            .await
            .expect("connect to the test MySQL server")
    }

    /// Whether a database named `name` exists.
    async fn has_database(&self, name: &str) -> bool {
        let mut admin = self.admin(None).await;
        let found: Option<MySqlRow> =
            sqlx::query("SELECT 1 FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = ?")
                .bind(name)
                .fetch_optional(&mut admin)
                .await
                .unwrap();
        found.is_some()
    }
}

/// A project whose main checkout's database is on the test server, as a Sail project's is:
/// its own database, and an app user with the admin's password. Dropped with the project.
struct MysqlProject {
    server: Server,
    /// The project's name, unique to the test run, so tests can share the server.
    name: String,
    /// The main checkout's database.
    main: String,
    app_user: String,
    repo: PathBuf,
}

impl MysqlProject {
    /// A project in `mode` whose main checkout's database holds `schema`, with `extra`
    /// lines in `[database]`, and whose `.env` names the test server's address.
    async fn new(
        host: &TestHost,
        server: &Server,
        mode: &str,
        extra: &str,
        schema: &[&str],
    ) -> Self {
        let mut suffix = [0_u8; 4];
        getrandom::fill(&mut suffix).unwrap();
        let tag: String = suffix.iter().fold(String::new(), |mut tag, byte| {
            write!(tag, "{byte:02x}").unwrap();
            tag
        });
        let name = format!("shop{tag}");
        let main = format!("{name}_main");
        let app_user = format!("app{tag}");

        let mut admin = server.admin(None).await;
        for statement in [
            format!("CREATE DATABASE `{main}`"),
            format!(
                "CREATE USER '{app_user}'@'%' IDENTIFIED BY '{}'",
                server.password
            ),
            format!("GRANT ALL PRIVILEGES ON `{main}`.* TO '{app_user}'@'%'"),
        ] {
            admin.execute(sql(statement)).await.unwrap();
        }
        let mut main_db = server.admin(Some(&main)).await;
        for statement in schema {
            main_db.execute(sql(*statement)).await.unwrap();
        }

        let config = format!(
            "[copy]\nfiles = [\".env\"]\n\n[env.set]\nDB_DATABASE = \"{{{{database}}}}\"\n\n\
             [database]\nmode = \"{mode}\"\n{extra}\n[database.connection]\nkeys = \"DB_*\"\n\n\
             [database.admin]\nuser = \"{}\"\npassword_env = \"DB_PASSWORD\"\n",
            server.user
        );
        let repo = project(host, &name, &[".env"], &config).await;
        let project = Self {
            server: server.clone(),
            name,
            main,
            app_user,
            repo,
        };
        project.write_env(&format!(
            "DB_HOST={}\nDB_PORT={}\n",
            server.host, server.port
        ));
        project
    }

    /// Writes the main checkout's `.env`, with `host` as its host and port lines.
    fn write_env(&self, host: &str) {
        write(
            &self.repo.join(".env"),
            &format!(
                "APP_NAME=shop\nDB_CONNECTION=mysql\n{host}DB_DATABASE={}\nDB_USERNAME={}\n\
                 DB_PASSWORD={}\n",
                self.main, self.app_user, self.server.password
            ),
        );
    }

    /// The name Dailies gives the database of the session `slug`, `-` as `_`.
    fn session_database(&self, slug: &str) -> String {
        format!("{}_{}", self.name, slug.replace('-', "_"))
    }

    /// The ownership record of the session `slug`'s database.
    fn record(&self, slug: &str) -> String {
        format!(
            "mysql://{}:{}/{}",
            self.server.host,
            self.server.port,
            self.session_database(slug)
        )
    }

    /// A connection as the admin to `database`.
    async fn admin(&self, database: &str) -> MySqlConnection {
        self.server.admin(Some(database)).await
    }

    /// A connection as the app user to `database`.
    async fn app(&self, database: &str) -> MySqlConnection {
        let options = self
            .server
            .options()
            .username(&self.app_user)
            .database(database);
        MySqlConnection::connect_with(&options).await.unwrap()
    }
}

impl Drop for MysqlProject {
    /// Drops the project's databases and app user, on a runtime of its own, since a test's
    /// runtime can't run a cleanup from `drop`.
    fn drop(&mut self) {
        let (server, name, app_user) = (
            self.server.clone(),
            self.name.clone(),
            self.app_user.clone(),
        );
        let cleanup = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async {
                let mut admin = server.admin(None).await;
                let databases: Vec<String> = sqlx::query_scalar(
                    "SELECT SCHEMA_NAME FROM information_schema.SCHEMATA \
                     WHERE SCHEMA_NAME LIKE CONCAT(?, '\\_%')",
                )
                .bind(&name)
                .fetch_all(&mut admin)
                .await
                .unwrap();
                for database in databases {
                    let drop = format!("DROP DATABASE `{database}`");
                    admin.execute(sql(drop)).await.unwrap();
                }
                let drop = format!("DROP USER IF EXISTS '{app_user}'@'%'");
                admin.execute(sql(drop)).await.unwrap();
            });
        });
        // A failed cleanup only leaves databases behind; it shouldn't hide a test's panic.
        let _ = cleanup.join();
    }
}

/// The first column of each row `sql` returns, as text.
async fn column(connection: &mut MySqlConnection, query: &str) -> Vec<String> {
    let rows = connection
        .fetch_all(sql(query))
        .await
        .unwrap_or_else(|error| panic!("{query}: {error}"));
    rows.iter()
        .map(|row| {
            row.try_get::<String, _>(0)
                .or_else(|_| row.try_get::<i64, _>(0).map(|n| n.to_string()))
                .or_else(|_| row.try_get::<u64, _>(0).map(|n| n.to_string()))
                .or_else(|_| {
                    row.try_get::<Vec<u8>, _>(0)
                        .map(|bytes| String::from_utf8(bytes).unwrap())
                })
                .unwrap_or_else(|error| panic!("{query}: {error}"))
        })
        .collect()
}

/// The shape of `table` in the connection's database: its columns with their types,
/// character sets and defaults; its indexes; its foreign keys, and whether they point into
/// the same database; and its next auto-increment value. Read from `information_schema`
/// rather than compared as `SHOW CREATE TABLE` text, which can differ in how it spells the
/// same column character set.
async fn table_shape(connection: &mut MySqlConnection, table: &str) -> Vec<String> {
    let mut shape = column(
        connection,
        &format!(
            "SELECT CONCAT_WS(' ', COLUMN_NAME, COLUMN_TYPE, IFNULL(CHARACTER_SET_NAME, '-'), \
             IFNULL(COLLATION_NAME, '-'), IS_NULLABLE, IFNULL(COLUMN_DEFAULT, '-'), EXTRA, \
             GENERATION_EXPRESSION) FROM information_schema.COLUMNS \
             WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = '{table}' \
             ORDER BY ORDINAL_POSITION"
        ),
    )
    .await;
    shape.extend(
        column(
            connection,
            &format!(
                "SELECT CONCAT_WS(' ', 'index', INDEX_NAME, NON_UNIQUE, SEQ_IN_INDEX, \
                 COLUMN_NAME) FROM information_schema.STATISTICS \
                 WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = '{table}' \
                 ORDER BY INDEX_NAME, SEQ_IN_INDEX"
            ),
        )
        .await,
    );
    shape.extend(
        column(
            connection,
            &format!(
                "SELECT CONCAT_WS(' ', 'foreign key', k.CONSTRAINT_NAME, k.COLUMN_NAME, \
                 IF(k.REFERENCED_TABLE_SCHEMA = DATABASE(), 'here', 'elsewhere'), \
                 k.REFERENCED_TABLE_NAME, k.REFERENCED_COLUMN_NAME, r.UPDATE_RULE, \
                 r.DELETE_RULE) FROM information_schema.KEY_COLUMN_USAGE k \
                 JOIN information_schema.REFERENTIAL_CONSTRAINTS r \
                 ON r.CONSTRAINT_SCHEMA = k.CONSTRAINT_SCHEMA \
                 AND r.CONSTRAINT_NAME = k.CONSTRAINT_NAME \
                 WHERE k.TABLE_SCHEMA = DATABASE() AND k.TABLE_NAME = '{table}' \
                 ORDER BY k.CONSTRAINT_NAME, k.ORDINAL_POSITION"
            ),
        )
        .await,
    );
    // information_schema caches AUTO_INCREMENT; SHOW CREATE TABLE has the live value.
    let row = connection
        .fetch_one(sql(format!("SHOW CREATE TABLE `{table}`")))
        .await
        .unwrap();
    let definition: String = row.try_get(1).unwrap();
    let next = definition
        .split_whitespace()
        .find(|word| word.starts_with("AUTO_INCREMENT="))
        .unwrap_or("no AUTO_INCREMENT=");
    shape.push(next.to_owned());
    shape
}

/// A shop's schema: customers with a unique index, orders with a foreign key, an index and
/// a generated column, and an audit table a trigger fills; two views, the second built on
/// the first; a function and a procedure. A deleted customer leaves the auto-increment
/// counter past the highest id.
const SHOP: &[&str] = &[
    "CREATE TABLE customers (
        id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
        email VARCHAR(191) NOT NULL,
        UNIQUE KEY customers_email_unique (email)
    ) DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci",
    "CREATE TABLE orders (
        id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
        customer_id BIGINT UNSIGNED NOT NULL,
        total INT NOT NULL,
        total_cents INT AS (total * 100) STORED,
        created_at TIMESTAMP NULL DEFAULT CURRENT_TIMESTAMP,
        KEY orders_total_index (total),
        CONSTRAINT orders_customer_id_foreign FOREIGN KEY (customer_id)
            REFERENCES customers (id) ON DELETE CASCADE
    )",
    "CREATE TABLE order_audits (
        id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
        order_id BIGINT UNSIGNED NOT NULL
    )",
    "CREATE TRIGGER orders_audit AFTER INSERT ON orders FOR EACH ROW
        INSERT INTO order_audits (order_id) VALUES (NEW.id)",
    "CREATE VIEW customer_totals AS
        SELECT c.email, SUM(o.total) AS total
        FROM customers c JOIN orders o ON o.customer_id = c.id
        GROUP BY c.email",
    "CREATE VIEW big_spenders AS SELECT email FROM customer_totals WHERE total > 10",
    "CREATE FUNCTION with_tax(amount INT) RETURNS INT DETERMINISTIC
        RETURN amount + amount DIV 10",
    "CREATE PROCEDURE add_customer(IN address VARCHAR(191))
        INSERT INTO customers (email) VALUES (address)",
    "INSERT INTO customers (email)
        VALUES ('ada@example.com'), ('grace@example.com'), ('gone@example.com')",
    "INSERT INTO orders (customer_id, total) VALUES (1, 5), (1, 8), (2, 3)",
    "DELETE FROM customers WHERE email = 'gone@example.com'",
];

/// The tables of [`SHOP`].
const SHOP_TABLES: [&str; 3] = ["customers", "order_audits", "orders"];

#[tokio::test]
async fn a_server_that_isnt_running_stops_setup_and_says_the_shared_services_are_down() {
    let host = TestHost::start().await;
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let repo = project(
        &host,
        "down",
        &[".env"],
        "[copy]\nfiles = [\".env\"]\n[env.set]\nDB_DATABASE = \"{{database}}\"\n\
         [database]\nmode = \"clone\"\n[database.connection]\nkeys = \"DB_*\"\n",
    )
    .await;
    write(
        &repo.join(".env"),
        &format!("DB_CONNECTION=mysql\nDB_HOST=127.0.0.1\nDB_PORT={port}\nDB_DATABASE=down\n"),
    );

    let error = host
        .core()
        .create_session("down", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(
        error.message.contains(&format!(
            "the shared services for down aren't running (tried 127.0.0.1:{port})"
        )),
        "{error}"
    );
    let [session] = host.core().sessions().await.unwrap().try_into().unwrap();
    assert_eq!(
        support::owned(&session)
            .into_iter()
            .map(|(kind, _)| kind)
            .collect::<Vec<_>>(),
        ["branch", "worktree"]
    );
}

#[tokio::test]
async fn a_cloned_session_database_keeps_rows_indexes_auto_increment_and_foreign_keys() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let host = TestHost::start().await;
    let shop = MysqlProject::new(&host, &server, "clone", "", SHOP).await;

    let session = host
        .core()
        .create_session(&shop.name, "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let database = shop.session_database("feat-x");
    assert!(
        support::owned(&session).contains(&("database".to_owned(), shop.record("feat-x"))),
        "{:?}",
        session.owned
    );
    let (mut main, mut copy) = (shop.admin(&shop.main).await, shop.admin(&database).await);
    for table in SHOP_TABLES {
        assert_eq!(
            table_shape(&mut copy, table).await,
            table_shape(&mut main, table).await,
            "{table}"
        );
    }
    let orders = table_shape(&mut copy, "orders").await;
    assert!(
        orders.iter().any(|line| line
            .starts_with("foreign key orders_customer_id_foreign customer_id here customers id")),
        "{orders:#?}"
    );
    assert!(
        orders.contains(&"AUTO_INCREMENT=4".to_owned()),
        "{orders:#?}"
    );
    assert_eq!(
        column(&mut copy, "SELECT email FROM customers ORDER BY id").await,
        ["ada@example.com", "grace@example.com"]
    );
    assert_eq!(
        column(&mut copy, "SELECT total_cents FROM orders ORDER BY id").await,
        ["500", "800", "300"]
    );
    assert_eq!(
        column(&mut copy, "SELECT order_id FROM order_audits ORDER BY id").await,
        ["1", "2", "3"],
        "the audit trigger fired while the rows were copied"
    );

    copy.execute("INSERT INTO customers (email) VALUES ('new@example.com')")
        .await
        .unwrap();
    assert_eq!(
        column(
            &mut copy,
            "SELECT id FROM customers WHERE email = 'new@example.com'"
        )
        .await,
        ["4"],
        "the auto-increment counter didn't carry over"
    );
    copy.execute("DELETE FROM customers WHERE id = 1")
        .await
        .unwrap();
    assert_eq!(
        column(&mut copy, "SELECT COUNT(*) FROM orders").await,
        ["1"],
        "deleting a customer didn't cascade to its orders"
    );
}

#[tokio::test]
async fn a_cloned_session_databases_views_triggers_and_routines_work_on_its_own_tables() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let host = TestHost::start().await;
    let shop = MysqlProject::new(&host, &server, "clone", "", SHOP).await;

    host.core()
        .create_session(&shop.name, "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let mut copy = shop.admin(&shop.session_database("feat-x")).await;
    assert_eq!(
        column(&mut copy, "SELECT email FROM big_spenders").await,
        ["ada@example.com"]
    );
    copy.execute("INSERT INTO orders (customer_id, total) VALUES (2, 20)")
        .await
        .unwrap();
    copy.execute("CALL add_customer('linus@example.com')")
        .await
        .unwrap();
    assert_eq!(
        column(&mut copy, "SELECT email FROM big_spenders ORDER BY email").await,
        ["ada@example.com", "grace@example.com"]
    );
    assert_eq!(
        column(&mut copy, "SELECT COUNT(*) FROM order_audits").await,
        ["4"]
    );
    assert_eq!(
        column(&mut copy, "SELECT email FROM customers WHERE id = 4").await,
        ["linus@example.com"]
    );
    assert_eq!(column(&mut copy, "SELECT with_tax(100)").await, ["110"]);

    let mut main = shop.admin(&shop.main).await;
    assert_eq!(
        column(&mut main, "SELECT email FROM big_spenders").await,
        ["ada@example.com"]
    );
    assert_eq!(
        column(&mut main, "SELECT COUNT(*) FROM order_audits").await,
        ["3"]
    );
    assert_eq!(
        column(&mut main, "SELECT COUNT(*) FROM customers").await,
        ["2"]
    );
}

/// `CHECKSUM TABLE` of each of [`SHOP_TABLES`] in `database`.
async fn checksums(shop: &MysqlProject, database: &str) -> Vec<String> {
    let mut connection = shop.admin(database).await;
    let mut sums = Vec::new();
    for table in SHOP_TABLES {
        let row = connection
            .fetch_one(sql(format!("CHECKSUM TABLE `{table}`")))
            .await
            .unwrap();
        let sum: Option<i64> = row.try_get(1).unwrap();
        sums.push(format!("{table}: {sum:?}"));
    }
    sums
}

#[tokio::test]
async fn the_app_user_can_use_the_session_database_and_main_stays_as_it_was() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let host = TestHost::start().await;
    let shop = MysqlProject::new(&host, &server, "clone", "", SHOP).await;
    let before = checksums(&shop, &shop.main).await;

    let session = host
        .core()
        .create_session(&shop.name, "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let database = shop.session_database("feat-x");
    assert_eq!(
        std::fs::read_to_string(session.worktree.as_deref().unwrap().join(".env")).unwrap(),
        format!(
            "APP_NAME=shop\nDB_CONNECTION=mysql\nDB_HOST={}\nDB_PORT={}\nDB_DATABASE={database}\n\
             DB_USERNAME={}\nDB_PASSWORD={}\n",
            server.host, server.port, shop.app_user, server.password
        )
    );
    let mut app = shop.app(&database).await;
    app.execute("INSERT INTO customers (email) VALUES ('app@example.com')")
        .await
        .unwrap();
    app.execute("CREATE TABLE migrations (id INT PRIMARY KEY)")
        .await
        .unwrap();
    assert_eq!(
        column(&mut app, "SELECT COUNT(*) FROM customers").await,
        ["3"]
    );
    assert_eq!(checksums(&shop, &shop.main).await, before);
    let mut main = shop.admin(&shop.main).await;
    assert_eq!(
        column(
            &mut main,
            "SELECT TABLE_NAME FROM information_schema.TABLES \
             WHERE TABLE_SCHEMA = DATABASE() ORDER BY TABLE_NAME"
        )
        .await,
        [
            "big_spenders",
            "customer_totals",
            "customers",
            "order_audits",
            "orders"
        ]
    );
}

/// An `after` command that keeps a copy of the worktree's `.env` as it is when it runs.
const KEEP_ENV: &str = "after = \"cp .env after.env\"\n";

#[tokio::test]
async fn an_empty_session_database_has_no_tables_and_after_runs_once_the_env_names_it() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let host = TestHost::start().await;
    let shop = MysqlProject::new(&host, &server, "empty", KEEP_ENV, SHOP).await;

    let session = host
        .core()
        .create_session(&shop.name, "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let database = shop.session_database("feat-x");
    let mut copy = shop.admin(&database).await;
    assert_eq!(
        column(
            &mut copy,
            "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE()"
        )
        .await,
        ["0"]
    );
    let after =
        std::fs::read_to_string(session.worktree.as_deref().unwrap().join("after.env")).unwrap();
    assert!(
        after.contains(&format!("DB_DATABASE={database}\n")),
        "{after}"
    );
    let mut app = shop.app(&database).await;
    app.execute("CREATE TABLE migrations (id INT PRIMARY KEY)")
        .await
        .unwrap();
}

#[tokio::test]
async fn a_shared_session_uses_the_main_database_owns_none_and_cut_leaves_it() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let host = TestHost::start().await;
    let shop = MysqlProject::new(&host, &server, "shared", KEEP_ENV, SHOP).await;

    let session = host
        .core()
        .create_session(&shop.name, "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let env = std::fs::read_to_string(session.worktree.as_deref().unwrap().join(".env")).unwrap();
    assert!(
        env.contains(&format!("DB_DATABASE={}\n", shop.main)),
        "{env}"
    );
    assert!(
        !session
            .worktree
            .as_deref()
            .unwrap()
            .join("after.env")
            .exists(),
        "after ran against main's database"
    );
    assert!(!server.has_database(&shop.session_database("feat-x")).await);
    assert!(
        !session.owned.iter().any(|owned| owned.kind == "database"),
        "{:?}",
        session.owned
    );

    host.core()
        .cut_session(&format!("{}/feat-x", shop.name), BeforeDelete::Run)
        .await
        .unwrap();

    assert!(server.has_database(&shop.main).await);
}

#[tokio::test]
async fn a_sail_container_host_is_reached_on_loopback_at_the_forwarded_port() {
    let Some(server) = Server::from_env() else {
        return;
    };
    assert_eq!(
        server.host, "127.0.0.1",
        "Sail's ports are published on loopback"
    );
    let host = TestHost::start().await;
    let shop = MysqlProject::new(&host, &server, "clone", "", SHOP).await;
    // Inside Sail's network the app reaches the container by name, on its own port.
    shop.write_env(&format!(
        "DB_HOST=mysql\nDB_PORT=3306\nFORWARD_DB_PORT={}\n",
        server.port
    ));

    let session = host
        .core()
        .create_session(&shop.name, "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let env = std::fs::read_to_string(session.worktree.as_deref().unwrap().join(".env")).unwrap();
    assert!(
        env.contains(&format!("DB_HOST=127.0.0.1\nDB_PORT={}\n", server.port)),
        "{env}"
    );
    assert!(server.has_database(&shop.session_database("feat-x")).await);
}

#[tokio::test]
async fn cutting_drops_the_session_database_and_leaves_main() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let host = TestHost::start().await;
    let shop = MysqlProject::new(&host, &server, "clone", "", SHOP).await;
    host.core()
        .create_session(&shop.name, "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let before = checksums(&shop, &shop.main).await;

    let cut = host
        .core()
        .cut_session(&format!("{}/feat-x", shop.name), BeforeDelete::Run)
        .await
        .unwrap();

    assert!(
        cut.removed
            .iter()
            .any(|owned| owned.kind == "database" && owned.name == shop.record("feat-x")),
        "{:?}",
        cut.removed
    );
    assert!(!server.has_database(&shop.session_database("feat-x")).await);
    assert_eq!(checksums(&shop, &shop.main).await, before);
}

#[tokio::test]
async fn keeping_drops_the_session_database_and_never_the_main_checkouts() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let host = TestHost::start().await;
    let shop = MysqlProject::new(&host, &server, "clone", "", SHOP).await;
    host.core()
        .create_session(&shop.name, "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let before = checksums(&shop, &shop.main).await;
    // A record that names the main checkout's database, whatever wrote it.
    let main_record = format!("mysql://{}:{}/{}", server.host, server.port, shop.main);
    rusqlite::Connection::open(host.home().join("dailies.db"))
        .unwrap()
        .execute(
            "INSERT INTO owned_resources (session_id, kind, name)
                 SELECT id, 'database', ?1 FROM sessions WHERE slug = 'feat-x'",
            [&main_record],
        )
        .unwrap();

    let outcome = host
        .core()
        .keep_session(&format!("{}/feat-x", shop.name), &KeepChoices::default())
        .await
        .unwrap();

    let KeepOutcomeView::Kept(kept) = outcome else {
        panic!("{outcome:?}");
    };
    assert!(
        kept.removed
            .iter()
            .any(|owned| owned.kind == "database" && owned.name == shop.record("feat-x")),
        "{:?}",
        kept.removed
    );
    assert!(!server.has_database(&shop.session_database("feat-x")).await);
    let failed: Vec<&str> = kept
        .failed
        .iter()
        .map(|f| f.resource.name.as_str())
        .collect();
    assert_eq!(failed, [main_record.as_str()]);
    assert!(
        kept.failed[0].problem.contains("main checkout's"),
        "{}",
        kept.failed[0].problem
    );
    assert!(server.has_database(&shop.main).await);
    assert_eq!(checksums(&shop, &shop.main).await, before);
}

#[tokio::test]
async fn cutting_never_drops_a_database_that_has_no_ownership_record() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let host = TestHost::start().await;
    let shop = MysqlProject::new(&host, &server, "clone", "", SHOP).await;
    // Someone else's database already has the name the session's would get.
    let theirs = shop.session_database("feat-x");
    let mut admin = server.admin(None).await;
    admin
        .execute(sql(format!("CREATE DATABASE `{theirs}`")))
        .await
        .unwrap();
    admin
        .execute(sql(format!(
            "CREATE TABLE `{theirs}`.notes (id INT PRIMARY KEY)"
        )))
        .await
        .unwrap();

    let error = host
        .core()
        .create_session(&shop.name, "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();
    host.core()
        .cut_session(&format!("{}/feat-x", shop.name), BeforeDelete::Run)
        .await
        .unwrap();

    assert!(error.message.contains(&theirs), "{error}");
    let mut kept = shop.admin(&theirs).await;
    assert_eq!(
        column(
            &mut kept,
            "SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE()"
        )
        .await,
        ["notes"]
    );
}

#[tokio::test]
async fn the_environment_view_shows_a_cloned_mysql_database_and_no_step_shows_its_password() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let host = TestHost::start().await;
    let shop = MysqlProject::new(&host, &server, "clone", KEEP_ENV, SHOP).await;
    host.core()
        .create_session(&shop.name, "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let view = host
        .core()
        .environment(&format!("{}/feat-x", shop.name))
        .await
        .unwrap();

    let database = view.database.unwrap();
    assert_eq!(
        database.engine,
        Some(dailies_core::view_models::DatabaseEngine::Mysql)
    );
    assert_eq!(
        database.name.as_deref(),
        Some(shop.session_database("feat-x").as_str())
    );
    assert_eq!(
        database.server,
        Some(format!("{}:{}", server.host, server.port))
    );
    assert_eq!(
        database.mode,
        Some(dailies_core::view_models::DatabaseModeView::Clone)
    );
    assert_eq!(database.source.as_deref(), Some(shop.main.as_str()));
    assert_eq!(database.after.as_deref(), Some("cp .env after.env"));
    assert!(database.is_owned);
    for step in &view.setup_steps {
        assert!(!step.label.contains(&server.password), "{step:?}");
        assert!(!step.detail.contains(&server.password), "{step:?}");
    }
}

#[tokio::test]
async fn a_mysql_connection_url_reads_back_and_connects_as_the_app_user() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let host = TestHost::start().await;
    let shop = MysqlProject::new(&host, &server, "empty", "", SHOP).await;
    host.core()
        .create_session(&shop.name, "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let text = host
        .core()
        .database_url(&format!("{}/feat-x", shop.name))
        .await
        .unwrap();

    let url = url::Url::parse(&text).unwrap();
    assert_eq!(url.scheme(), "mysql");
    assert_eq!(url.username(), shop.app_user);
    assert_eq!(url.host_str(), Some(server.host.as_str()));
    assert_eq!(url.port(), Some(server.port));
    assert_eq!(url.path(), format!("/{}", shop.session_database("feat-x")));
    let options: MySqlConnectOptions = text.parse().unwrap();
    let mut connection = MySqlConnection::connect_with(&options).await.unwrap();
    assert_eq!(
        column(&mut connection, "SELECT DATABASE()").await,
        [shop.session_database("feat-x")]
    );
}

#[tokio::test]
async fn a_shared_mysql_session_names_the_main_database_and_has_no_connection_url() {
    let Some(server) = Server::from_env() else {
        return;
    };
    let host = TestHost::start().await;
    let shop = MysqlProject::new(&host, &server, "shared", "", SHOP).await;
    host.core()
        .create_session(&shop.name, "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let session = format!("{}/feat-x", shop.name);

    let database = host
        .core()
        .environment(&session)
        .await
        .unwrap()
        .database
        .unwrap();
    let refused = host.core().database_url(&session).await.unwrap_err();

    assert_eq!(
        database.mode,
        Some(dailies_core::view_models::DatabaseModeView::Shared)
    );
    assert_eq!(database.name.as_deref(), Some(shop.main.as_str()));
    assert!(!database.is_owned);
    assert_eq!(refused.kind, ErrorKind::Invalid, "{refused:?}");
}
