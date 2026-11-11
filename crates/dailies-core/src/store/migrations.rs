//! The store's schema, one migration at a time. `PRAGMA user_version` holds how many have
//! run, so each runs exactly once. Never edit a migration that has shipped: add a new one.

use rusqlite::{Connection, Transaction};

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
];

/// Runs the migrations `connection` hasn't run yet, all in one transaction.
pub(super) fn migrate(connection: &mut Connection) -> Result<(), StoreError> {
    let transaction = connection.transaction()?;
    let applied = applied(&transaction)?;
    for migration in MIGRATIONS.iter().skip(applied) {
        transaction.execute_batch(migration)?;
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
