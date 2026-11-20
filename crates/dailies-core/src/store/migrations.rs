//! The store's schema, one migration at a time. `PRAGMA user_version` holds how many have
//! run, so each runs exactly once. Never edit a migration that has shipped: add a new one.

use rusqlite::{Connection, OptionalExtension, Transaction};

use super::StoreError;

const MIGRATIONS: &[&str] = &[
    // 1: projects, sessions, owned resources and port allocations (M0).
    "
    CREATE TABLE projects (
        id         INTEGER PRIMARY KEY,
        name       TEXT NOT NULL UNIQUE,
        path       TEXT NOT NULL UNIQUE,
        created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );

    CREATE TABLE sessions (
        id          INTEGER PRIMARY KEY,
        project_id  INTEGER NOT NULL REFERENCES projects (id),
        slug        TEXT NOT NULL,
        branch      TEXT NOT NULL,
        base_branch TEXT NOT NULL,
        worktree    TEXT NOT NULL,
        setup       TEXT NOT NULL CHECK (setup IN ('creating', 'ready', 'failed')),
        setup_error TEXT,
        created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        UNIQUE (project_id, slug)
    );

    -- Everything Dailies created for a session, and so the only things it may remove
    -- (NF-6). No cascade: a session can't be deleted while it still owns something.
    CREATE TABLE owned_resources (
        id         INTEGER PRIMARY KEY,
        session_id INTEGER NOT NULL REFERENCES sessions (id),
        kind       TEXT NOT NULL CHECK (kind IN ('branch', 'worktree', 'route')),
        name       TEXT NOT NULL,
        created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        UNIQUE (session_id, kind, name)
    );

    -- Stable ports per session process (EN-5), unique across all sessions.
    CREATE TABLE port_allocations (
        session_id INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        process    TEXT NOT NULL,
        port       INTEGER NOT NULL UNIQUE,
        PRIMARY KEY (session_id, process)
    );
    ",
    // 2: session databases (EN-3) as owned resources. SQLite can't change a CHECK, so the
    // table is made again with the new kind and its rows copied over.
    "
    CREATE TABLE owned_resources_new (
        id         INTEGER PRIMARY KEY,
        session_id INTEGER NOT NULL REFERENCES sessions (id),
        kind       TEXT NOT NULL CHECK (kind IN ('branch', 'worktree', 'route', 'database')),
        name       TEXT NOT NULL,
        created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        UNIQUE (session_id, kind, name)
    );
    INSERT INTO owned_resources_new (id, session_id, kind, name, created_at)
        SELECT id, session_id, kind, name, created_at FROM owned_resources;
    DROP TABLE owned_resources;
    ALTER TABLE owned_resources_new RENAME TO owned_resources;
    ",
    // 3: what `{{database}}` and `DAILIES_DATABASE` stand for in a session, so the commands
    // run after setup, such as `before_delete` hooks (EN-8), see the same database.
    "ALTER TABLE sessions ADD COLUMN database TEXT;",
    // 4: whether the user stopped a session (SE-8), so a host that starts again restores
    // only the sessions that were running (SE-7), and why a session that should run can't.
    "
    ALTER TABLE sessions ADD COLUMN stopped INTEGER NOT NULL DEFAULT 0 CHECK (stopped IN (0, 1));
    ALTER TABLE sessions ADD COLUMN broken TEXT;
    ",
    // 5: custom agent definitions (AG-3); the built-in ones live in code. `key` is fixed
    // when the agent is added. `arguments` is a JSON array of strings. `prompt_flag` is set
    // exactly when the prompt argument is a flag; no prompt argument leaves both NULL.
    "
    CREATE TABLE agents (
        id              INTEGER PRIMARY KEY,
        key             TEXT NOT NULL UNIQUE,
        name            TEXT NOT NULL UNIQUE COLLATE NOCASE,
        command         TEXT NOT NULL,
        arguments       TEXT NOT NULL DEFAULT '[]',
        prompt_argument TEXT CHECK (prompt_argument IN ('positional', 'flag')),
        prompt_flag     TEXT,
        created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        CHECK ((prompt_argument IS 'flag') = (prompt_flag IS NOT NULL))
    );
    ",
    // 6: a session's agent (SE-10, AG-2): its definition's key, its first prompt, and
    // whether it has launched yet, as only its first launch gets the first prompt. Sessions
    // made before have no agent. Not a reference to `agents`: built-in keys aren't there,
    // and a removed custom agent leaves its sessions' key in place.
    "
    ALTER TABLE sessions ADD COLUMN agent TEXT;
    ALTER TABLE sessions ADD COLUMN agent_prompt TEXT
        CHECK (agent_prompt IS NULL OR agent IS NOT NULL);
    ALTER TABLE sessions ADD COLUMN agent_launched INTEGER NOT NULL DEFAULT 0
        CHECK (agent_launched IN (0, 1));
    ",
    // 7: where the user's own setup serves a project's main checkout (ADR-0004), which
    // Dailies only shows. Projects added before have none.
    "ALTER TABLE projects ADD COLUMN main_checkout_url TEXT;",
    // 8: single sessions (SE-1, SE-3), which work in the main checkout: no base branch,
    // worktree or setup, and always an agent. `name` is a single session's name,
    // `<agent> on <branch>`, fixed at creation; a worktree session's name is its branch.
    // SQLite can't drop a NOT NULL, so the table is made again and its rows copied over.
    "
    CREATE TABLE sessions_new (
        id             INTEGER PRIMARY KEY,
        project_id     INTEGER NOT NULL REFERENCES projects (id),
        mode           TEXT NOT NULL DEFAULT 'worktree' CHECK (mode IN ('worktree', 'single')),
        slug           TEXT NOT NULL,
        name           TEXT,
        branch         TEXT NOT NULL,
        base_branch    TEXT,
        worktree       TEXT,
        setup          TEXT CHECK (setup IN ('creating', 'ready', 'failed')),
        setup_error    TEXT,
        created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        database       TEXT,
        stopped        INTEGER NOT NULL DEFAULT 0 CHECK (stopped IN (0, 1)),
        broken         TEXT,
        agent          TEXT,
        agent_prompt   TEXT CHECK (agent_prompt IS NULL OR agent IS NOT NULL),
        agent_launched INTEGER NOT NULL DEFAULT 0 CHECK (agent_launched IN (0, 1)),
        UNIQUE (project_id, slug),
        CHECK (CASE mode
            WHEN 'worktree' THEN name IS NULL AND base_branch IS NOT NULL
                AND worktree IS NOT NULL AND setup IS NOT NULL
            ELSE name IS NOT NULL AND agent IS NOT NULL AND base_branch IS NULL
                AND worktree IS NULL AND setup IS NULL AND setup_error IS NULL
                AND database IS NULL AND stopped = 0 AND broken IS NULL
        END)
    );
    INSERT INTO sessions_new (id, project_id, mode, slug, branch, base_branch, worktree, setup,
                              setup_error, created_at, database, stopped, broken, agent,
                              agent_prompt, agent_launched)
        SELECT id, project_id, 'worktree', slug, branch, base_branch, worktree, setup,
               setup_error, created_at, database, stopped, broken, agent, agent_prompt,
               agent_launched
        FROM sessions;
    DROP TABLE sessions;
    ALTER TABLE sessions_new RENAME TO sessions;
    ",
    // 9: what the Environment tab shows of a worktree session's setup (EN-3, EN-4, EN-9):
    // each setup step with its outcome and timing (milliseconds since the Unix epoch); the
    // session database's details, recorded at setup so a later config change doesn't
    // rewrite them; the env file and the keys Dailies last wrote to it, as a JSON array; the
    // process source of the last process listing; and the order processes were listed in.
    // Sessions made before have none of these.
    "
    CREATE TABLE setup_steps (
        session_id  INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        position    INTEGER NOT NULL,
        label       TEXT NOT NULL,
        detail      TEXT NOT NULL DEFAULT '',
        started_at  INTEGER NOT NULL,
        finished_at INTEGER,
        outcome     TEXT NOT NULL CHECK (outcome IN ('running', 'done', 'failed')),
        error       TEXT CHECK ((outcome = 'failed') = (error IS NOT NULL)),
        PRIMARY KEY (session_id, position)
    );
    ALTER TABLE sessions ADD COLUMN database_engine TEXT
        CHECK (database_engine IN ('sqlite', 'mysql'));
    ALTER TABLE sessions ADD COLUMN database_server TEXT;
    ALTER TABLE sessions ADD COLUMN database_mode TEXT
        CHECK (database_mode IN ('shared', 'clone', 'empty'));
    ALTER TABLE sessions ADD COLUMN database_source TEXT;
    ALTER TABLE sessions ADD COLUMN database_after TEXT;
    ALTER TABLE sessions ADD COLUMN env_file TEXT;
    ALTER TABLE sessions ADD COLUMN env_keys TEXT;
    ALTER TABLE sessions ADD COLUMN process_source TEXT;
    ALTER TABLE port_allocations ADD COLUMN position INTEGER;
    ",
    // 10: a worktree session that Keep merged (RV-6): the base branch's commit after the
    // merge, the one before it and the strategy, so keeping it again only retries its
    // clean-up and still says what the merge did. Sessions made before, and single
    // sessions, have none.
    "
    ALTER TABLE sessions ADD COLUMN merged TEXT;
    ALTER TABLE sessions ADD COLUMN merged_from TEXT;
    ALTER TABLE sessions ADD COLUMN merged_strategy TEXT
        CHECK (merged_strategy IN ('squash', 'merge', 'rebase'));
    ",
    // 11: the settings, choices that apply to all projects, in their one row: the key of
    // the chosen browser (EN-7) and editor (RV-3). NULL is the default: System default and
    // First detected.
    "
    CREATE TABLE settings (
        id      INTEGER PRIMARY KEY CHECK (id = 1),
        browser TEXT,
        editor  TEXT
    );
    INSERT INTO settings (id) VALUES (1);
    ",
    // 12: the session URL port the proxy binds when the host starts (NULL: 7443), whether
    // clean URLs are on, and the port their resolver answers on (NULL: 7053) (EN-6,
    // ADR-0014).
    "
    ALTER TABLE settings ADD COLUMN session_url_port INTEGER
        CHECK (session_url_port BETWEEN 1 AND 65535);
    ALTER TABLE settings ADD COLUMN clean_urls INTEGER NOT NULL DEFAULT 0
        CHECK (clean_urls IN (0, 1));
    ALTER TABLE settings ADD COLUMN resolver_port INTEGER
        CHECK (resolver_port BETWEEN 1 AND 65535);
    ",
    // 13: resuming the agent's conversation (AG-7). A custom agent's resume argument:
    // `latest` with the arguments that resume the latest conversation, as a JSON array, or
    // `exact` with the flags that start and resume a conversation by its id; NULL when it
    // can't resume. And the id of a session's current conversation, when its agent takes
    // one; sessions launched before have none.
    "
    ALTER TABLE agents ADD COLUMN resume_argument TEXT
        CHECK (resume_argument IN ('latest', 'exact'));
    ALTER TABLE agents ADD COLUMN resume_arguments TEXT
        CHECK ((resume_argument IS 'latest') = (resume_arguments IS NOT NULL));
    ALTER TABLE agents ADD COLUMN resume_start_flag TEXT
        CHECK ((resume_argument IS 'exact') = (resume_start_flag IS NOT NULL));
    ALTER TABLE agents ADD COLUMN resume_flag TEXT
        CHECK ((resume_argument IS 'exact') = (resume_flag IS NOT NULL));
    ALTER TABLE sessions ADD COLUMN agent_conversation TEXT
        CHECK (agent_conversation IS NULL OR agent IS NOT NULL);
    ",
    // 14: a worktree session's pull request, as its code host last said (RV-5), so the
    // session header and the sidebar show it before the code host is asked again.
    "
    ALTER TABLE sessions ADD COLUMN pull_request_number INTEGER;
    ALTER TABLE sessions ADD COLUMN pull_request_state TEXT
        CHECK (pull_request_state IN ('open', 'draft', 'merged', 'closed'));
    ALTER TABLE sessions ADD COLUMN pull_request_url TEXT
        CHECK ((pull_request_number IS NULL) = (pull_request_state IS NULL)
            AND (pull_request_number IS NULL) = (pull_request_url IS NULL));
    ",
];

/// Runs the migrations `connection` hasn't run yet, all in one transaction. Foreign keys
/// are off meanwhile, so a migration can make a table again without its children's rows
/// being refused or deleted with it; they are checked before the transaction commits.
pub(super) fn migrate(connection: &mut Connection) -> Result<(), StoreError> {
    let foreign_keys: bool =
        connection.pragma_query_value(None, "foreign_keys", |row| row.get(0))?;
    // A no-op inside a transaction, so it is set before one starts.
    connection.pragma_update(None, "foreign_keys", false)?;
    let migrated = run_pending(connection);
    connection.pragma_update(None, "foreign_keys", foreign_keys)?;
    migrated
}

fn run_pending(connection: &mut Connection) -> Result<(), StoreError> {
    let transaction = connection.transaction()?;
    let applied = applied(&transaction)?;
    for migration in MIGRATIONS.iter().skip(applied) {
        transaction.execute_batch(migration)?;
    }
    let broken: Option<String> = transaction
        .query_row("PRAGMA foreign_key_check", [], |row| row.get(0))
        .optional()?;
    if let Some(table) = broken {
        return Err(StoreError::Corrupt(format!(
            "a migration left {table} with a row whose reference is gone"
        )));
    }
    let version = i64::try_from(MIGRATIONS.len()).expect("there are few migrations");
    transaction.pragma_update(None, "user_version", version)?;
    transaction.commit()?;
    Ok(())
}

fn applied(transaction: &Transaction<'_>) -> Result<usize, StoreError> {
    let version: i64 = transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let version = usize::try_from(version)
        .map_err(|_| StoreError::Corrupt(format!("user_version is {version}")))?;
    if version > MIGRATIONS.len() {
        return Err(StoreError::NewerSchema(version));
    }
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store as the M0 migrations (1 to 4) left it, holding a project and a session.
    fn m0_store() -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..4] {
            connection.execute_batch(migration).unwrap();
        }
        connection.pragma_update(None, "user_version", 4).unwrap();
        connection
            .execute_batch(
                "INSERT INTO projects (name, path) VALUES ('shop', '/repos/shop');
                 INSERT INTO sessions (project_id, slug, branch, base_branch, worktree, setup)
                     VALUES (1, 'feat-x', 'feat-x', 'main', '/w/shop/feat-x', 'ready');",
            )
            .unwrap();
        connection
    }

    #[test]
    fn the_agents_migration_runs_on_a_store_the_m0_migrations_made_and_keeps_its_rows() {
        let mut connection = m0_store();

        migrate(&mut connection).unwrap();

        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, i64::try_from(MIGRATIONS.len()).unwrap());
        let slug: String = connection
            .query_row("SELECT slug FROM sessions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(slug, "feat-x");
        connection
            .execute(
                "INSERT INTO agents (key, name, command, prompt_argument, prompt_flag)
                     VALUES ('aider', 'Aider', 'aider', 'flag', '--message')",
                [],
            )
            .unwrap();
    }

    #[test]
    fn the_session_agent_migration_runs_on_a_store_the_earlier_migrations_made() {
        let mut connection = m0_store();
        for migration in &MIGRATIONS[4..5] {
            connection.execute_batch(migration).unwrap();
        }
        connection.pragma_update(None, "user_version", 5).unwrap();

        migrate(&mut connection).unwrap();

        let (agent, launched): (Option<String>, bool) = connection
            .query_row("SELECT agent, agent_launched FROM sessions", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!((agent, launched), (None, false));
        let refused = connection.execute("UPDATE sessions SET agent_prompt = 'hi'", []);
        assert!(refused.is_err(), "a first prompt without an agent was kept");
    }

    #[test]
    fn the_main_checkout_url_migration_leaves_projects_added_before_without_one() {
        let mut connection = m0_store();
        for migration in &MIGRATIONS[4..6] {
            connection.execute_batch(migration).unwrap();
        }
        connection.pragma_update(None, "user_version", 6).unwrap();

        migrate(&mut connection).unwrap();

        let url: Option<String> = connection
            .query_row("SELECT main_checkout_url FROM projects", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(url, None);
        connection
            .execute(
                "UPDATE projects SET main_checkout_url = 'https://shop.test'",
                [],
            )
            .unwrap();
    }

    /// A store as migrations 1 to 7 left it: the M0 store's session, now with an agent, a
    /// database, an owned branch and a port.
    fn before_single_sessions() -> Connection {
        let connection = m0_store();
        for migration in &MIGRATIONS[4..7] {
            connection.execute_batch(migration).unwrap();
        }
        connection.pragma_update(None, "user_version", 7).unwrap();
        // As the store opens it: rebuilding `sessions` mustn't cascade to its children.
        connection
            .pragma_update(None, "foreign_keys", true)
            .unwrap();
        connection
            .execute_batch(
                "UPDATE sessions SET database = 'shop_feat_x', stopped = 1, agent = 'claude',
                     agent_prompt = 'hi', agent_launched = 1;
                 INSERT INTO owned_resources (session_id, kind, name) VALUES (1, 'branch', 'feat-x');
                 INSERT INTO port_allocations (session_id, process, port) VALUES (1, 'web', 4100);",
            )
            .unwrap();
        connection
    }

    #[test]
    fn the_single_sessions_migration_keeps_every_session_as_a_worktree_session_with_its_data() {
        let mut connection = before_single_sessions();
        let before: Vec<String> = row_text(&connection, "SELECT * FROM sessions");

        migrate(&mut connection).unwrap();

        let mode: String = connection
            .query_row("SELECT mode FROM sessions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "worktree");
        let after = row_text(
            &connection,
            "SELECT id, project_id, slug, branch, base_branch, worktree, setup, setup_error,
                    created_at, database, stopped, broken, agent, agent_prompt, agent_launched
             FROM sessions",
        );
        assert_eq!(after, before);
        let kept: (i64, i64) = connection
            .query_row(
                "SELECT (SELECT count(*) FROM owned_resources),
                        (SELECT count(*) FROM port_allocations)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(kept, (1, 1));
        let problems: Vec<String> = row_text(&connection, "PRAGMA foreign_key_check");
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn a_single_session_needs_an_agent_and_has_no_worktree() {
        let mut connection = before_single_sessions();
        migrate(&mut connection).unwrap();

        connection
            .execute(
                "INSERT INTO sessions (project_id, mode, slug, name, branch, agent)
                     VALUES (1, 'single', 'claude-code-on-main', 'Claude Code on main', 'main',
                             'claude')",
                [],
            )
            .unwrap();
        let without_agent = connection.execute(
            "INSERT INTO sessions (project_id, mode, slug, name, branch)
                 VALUES (1, 'single', 'x', 'x', 'main')",
            [],
        );
        let with_worktree = connection.execute(
            "INSERT INTO sessions (project_id, mode, slug, name, branch, agent, worktree)
                 VALUES (1, 'single', 'y', 'y', 'main', 'claude', '/w/shop/y')",
            [],
        );
        let worktree_without_one = connection.execute(
            "INSERT INTO sessions (project_id, slug, branch) VALUES (1, 'z', 'z')",
            [],
        );

        assert!(without_agent.is_err());
        assert!(with_worktree.is_err());
        assert!(worktree_without_one.is_err());
    }

    /// Every column of every row `query` returns, as text.
    fn row_text(connection: &Connection, query: &str) -> Vec<String> {
        let mut statement = connection.prepare(query).unwrap();
        let columns = statement.column_count();
        statement
            .query_map([], |row| {
                (0..columns)
                    .map(|index| {
                        let value: rusqlite::types::Value = row.get(index)?;
                        Ok(format!("{value:?}"))
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .map(|values| values.join("|"))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn the_environment_migration_leaves_older_sessions_without_steps_or_details() {
        let mut connection = before_single_sessions();
        migrate(&mut connection).unwrap();

        let steps: i64 = connection
            .query_row("SELECT count(*) FROM setup_steps", [], |row| row.get(0))
            .unwrap();
        assert_eq!(steps, 0);
        let details: (Option<String>, Option<String>, Option<String>) = connection
            .query_row(
                "SELECT database_engine, env_keys, process_source FROM sessions",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(details, (None, None, None));
        let failed_without_error = connection.execute(
            "INSERT INTO setup_steps (session_id, position, label, started_at, outcome)
                 VALUES (1, 0, 'x', 0, 'failed')",
            [],
        );
        assert!(failed_without_error.is_err());
    }

    #[test]
    fn the_settings_migration_starts_with_system_default_and_first_detected() {
        let mut connection = m0_store();
        for migration in &MIGRATIONS[4..10] {
            connection.execute_batch(migration).unwrap();
        }
        connection.pragma_update(None, "user_version", 10).unwrap();

        migrate(&mut connection).unwrap();

        let settings: Vec<String> = row_text(&connection, "SELECT browser, editor FROM settings");
        assert_eq!(settings, ["Null|Null"]);
        let second_row = connection.execute("INSERT INTO settings (id) VALUES (2)", []);
        assert!(second_row.is_err(), "the settings got a second row");
    }

    #[test]
    fn the_clean_urls_migration_keeps_the_settings_and_starts_with_the_defaults() {
        let mut connection = m0_store();
        for migration in &MIGRATIONS[4..11] {
            connection.execute_batch(migration).unwrap();
        }
        connection.pragma_update(None, "user_version", 11).unwrap();
        connection
            .execute("UPDATE settings SET browser = 'firefox' WHERE id = 1", [])
            .unwrap();

        migrate(&mut connection).unwrap();

        let settings: Vec<String> = row_text(
            &connection,
            "SELECT browser, session_url_port, clean_urls, resolver_port FROM settings",
        );
        assert_eq!(settings, ["Text(\"firefox\")|Null|Integer(0)|Null"]);
        let out_of_range = connection.execute(
            "UPDATE settings SET session_url_port = 70000 WHERE id = 1",
            [],
        );
        assert!(out_of_range.is_err(), "a port above 65535 was stored");
    }

    #[test]
    fn the_conversation_migration_leaves_sessions_and_agents_without_one() {
        let mut connection = m0_store();
        for migration in &MIGRATIONS[4..12] {
            connection.execute_batch(migration).unwrap();
        }
        connection.pragma_update(None, "user_version", 12).unwrap();
        connection
            .execute_batch(
                "UPDATE sessions SET agent = 'claude-code', agent_launched = 1;
                 INSERT INTO agents (key, name, command) VALUES ('aider', 'Aider', 'aider');",
            )
            .unwrap();

        migrate(&mut connection).unwrap();

        let session = row_text(
            &connection,
            "SELECT agent_launched, agent_conversation FROM sessions",
        );
        assert_eq!(session, ["Integer(1)|Null"]);
        let agent = row_text(
            &connection,
            "SELECT resume_argument, resume_arguments, resume_start_flag, resume_flag FROM agents",
        );
        assert_eq!(agent, ["Null|Null|Null|Null"]);
        let latest_without_arguments =
            connection.execute("UPDATE agents SET resume_argument = 'latest'", []);
        let exact_without_flags =
            connection.execute("UPDATE agents SET resume_argument = 'exact'", []);
        let conversation_without_agent = connection.execute(
            "UPDATE sessions SET agent = NULL, agent_prompt = NULL,
                 agent_conversation = '00000000-0000-4000-8000-000000000000'",
            [],
        );
        assert!(latest_without_arguments.is_err());
        assert!(exact_without_flags.is_err());
        assert!(conversation_without_agent.is_err());
    }

    #[test]
    fn the_agents_table_refuses_a_flag_prompt_without_its_flag() {
        let mut connection = m0_store();
        migrate(&mut connection).unwrap();

        let refused = connection.execute(
            "INSERT INTO agents (key, name, command, prompt_argument) \
             VALUES ('aider', 'Aider', 'aider', 'flag')",
            [],
        );

        assert!(refused.is_err());
    }
}
