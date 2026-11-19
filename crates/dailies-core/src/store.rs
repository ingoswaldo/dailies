//! SQLite persistence for projects, sessions, owned resources, port allocations, custom
//! agent definitions and the settings (architecture §4.9). The host opens the store at
//! `$DAILIES_HOME/dailies.db`.

mod agents;
mod environments;
mod migrations;
mod ownership;
mod ports;
mod projects;
mod sessions;
mod settings;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::Connection;

pub(crate) use environments::{DatabaseDetails, EnvironmentRecord, StepOutcome, StepRow};
pub(crate) use projects::ProjectRow;
pub(crate) use sessions::{
    Merged, NewSession, NewSingleSession, SessionAgent, SessionEntry, SessionRecord, SessionRow,
    SingleRow,
};
pub(crate) use settings::Settings;

/// An open store. Calls are synchronous; async code goes through [`SharedStore`].
#[derive(Debug)]
pub(crate) struct Store {
    connection: Connection,
}

impl Store {
    /// Opens (or creates) the store at `path` and brings its schema up to date.
    pub(crate) fn open(path: &Path) -> Result<Self, StoreError> {
        Self::prepare(Connection::open(path)?)
    }

    fn prepare(mut connection: Connection) -> Result<Self, StoreError> {
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        migrations::migrate(&mut connection)?;
        Ok(Self { connection })
    }
}

/// The store, shared by the host's tasks. Each call runs on tokio's blocking pool, so a
/// slow disk never stalls the async workers.
#[derive(Debug, Clone)]
pub(crate) struct SharedStore(Arc<Mutex<Store>>);

impl SharedStore {
    pub(crate) fn new(store: Store) -> Self {
        Self(Arc::new(Mutex::new(store)))
    }

    /// Runs `call` with the store to itself.
    pub(crate) async fn run<T, F>(&self, call: F) -> Result<T, StoreError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T, StoreError> + Send + 'static,
    {
        let store = Arc::clone(&self.0);
        tokio::task::spawn_blocking(move || {
            // A panic inside an earlier call poisons the lock; SQLite has already rolled
            // back whatever that call left unfinished, so the store is still usable.
            let mut store = store.lock().unwrap_or_else(PoisonError::into_inner);
            call(&mut store)
        })
        .await
        .map_err(|_| StoreError::Panicked)?
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum StoreError {
    #[error("the store failed")]
    Sqlite(#[from] rusqlite::Error),
    #[error("the store holds a value Dailies can't read: {0}")]
    Corrupt(String),
    #[error(
        "the store was written by a newer Dailies (schema version {0}); upgrade Dailies to use it"
    )]
    NewerSchema(usize),
    #[error("{} is not valid UTF-8, so the store can't hold it", .0.display())]
    NotUtf8(PathBuf),
    #[error("a store call panicked")]
    Panicked,
}
