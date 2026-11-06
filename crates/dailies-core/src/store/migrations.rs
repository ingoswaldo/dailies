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
