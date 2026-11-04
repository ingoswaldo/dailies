//! SQLite session databases: a file in the worktree, at the same place as the main
//! checkout's. Dailies makes the file itself, so it never writes through something the
//! worktree already had there, such as a `[copy] link` to the main checkout's file, and
//! deletes it only while its path stays inside the worktree.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use dailies_domain::checkout_path::CheckoutPath;
use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags};
use tracing::warn;

use crate::env;

/// How long the clone waits between tries while another connection, such as the main
/// checkout's running app, holds a lock on the main checkout's database.
const BUSY_PAUSE: Duration = Duration::from_millis(50);

/// Makes an empty database file at `file` in `worktree`, which an empty file is to SQLite,
/// and returns its path. Fails when the worktree already has something there.
pub(crate) async fn create_sqlite(
    worktree: &Path,
    file: &CheckoutPath,
) -> Result<PathBuf, SqliteError> {
    let (worktree, file) = (worktree.to_owned(), file.clone());
    tokio::task::spawn_blocking(move || create_now(&worktree, &file))
        .await
        .map_err(|_| SqliteError::Panicked)?
}

fn create_now(worktree: &Path, file: &CheckoutPath) -> Result<PathBuf, SqliteError> {
    let path = worktree.join(file.as_path());
    let failed = |source| SqliteError::Create {
        file: file.clone(),
        source,
    };
    if env::is_taken(&path).map_err(failed)? {
        return Err(SqliteError::Exists { file: file.clone() });
    }
    if !env::stays_inside(worktree, &path).map_err(failed)? {
        return Err(SqliteError::LeavesWorktree { file: file.clone() });
    }
    env::create_parent(&path).map_err(failed)?;
    // `create_new` neither follows nor replaces a symlink, so the file is one Dailies made.
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(_) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Err(SqliteError::Exists { file: file.clone() })
        }
        Err(source) => Err(failed(source)),
    }
}

/// Copies the main checkout's database at `from` into `to`, a file [`create_sqlite`] made,
/// with SQLite's backup API: it copies one consistent state of the database even while the
/// main checkout's app writes to it, which copying the file's bytes would not. `from` is
/// opened read-only. `file` names both, for errors.
pub(crate) async fn clone_sqlite(
    from: &Path,
    to: &Path,
    file: &CheckoutPath,
) -> Result<(), SqliteError> {
    let (from, to, file) = (from.to_owned(), to.to_owned(), file.clone());
    tokio::task::spawn_blocking(move || clone_now(&from, &to, &file))
        .await
        .map_err(|_| SqliteError::Panicked)?
}

fn clone_now(from: &Path, to: &Path, file: &CheckoutPath) -> Result<(), SqliteError> {
    match fs::metadata(from) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Err(SqliteError::NoMainDatabase { file: file.clone() }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(SqliteError::NoMainDatabase { file: file.clone() });
        }
        Err(source) => {
            return Err(SqliteError::ReadMain {
                file: file.clone(),
                source,
            });
        }
    }
    let failed = |source| SqliteError::Clone {
        file: file.clone(),
        source,
    };
    let main = Connection::open_with_flags(
        from,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(failed)?;
    // Without SQLITE_OPEN_CREATE: the file is the one create_sqlite made.
    let mut session = Connection::open_with_flags(
        to,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(failed)?;
    let backup = Backup::new(&main, &mut session).map_err(failed)?;
    loop {
        // -1 copies every page in one step, under one read lock, so the copy is one state
        // of the database.
        match backup.step(-1).map_err(failed)? {
            StepResult::Busy | StepResult::Locked => thread::sleep(BUSY_PAUSE),
            StepResult::Done => return Ok(()),
            // Not after a step of every page, but `StepResult` may gain variants; stepping
            // again is right for any that isn't an error.
            _ => {}
        }
    }
}

/// Deletes the session database at `file`, an absolute path [`create_sqlite`] returned,
/// unless that path now leads out of `worktree`, as when a folder on its way was replaced by
/// a symlink to the main checkout's: the file Dailies made was inside the worktree, so
/// whatever the path leads to now isn't it, and is left alone (NF-6). Nothing there is
/// nothing to delete.
pub(crate) async fn remove_sqlite(worktree: &Path, file: &Path) -> Result<(), SqliteError> {
    let (worktree, file) = (worktree.to_owned(), file.to_owned());
    tokio::task::spawn_blocking(move || remove_now(&worktree, &file))
        .await
        .map_err(|_| SqliteError::Panicked)?
}

fn remove_now(worktree: &Path, file: &Path) -> Result<(), SqliteError> {
    let failed = |source| SqliteError::Remove {
        file: file.to_owned(),
        source,
    };
    if !env::is_taken(file).map_err(failed)? {
        return Ok(());
    }
    if !env::stays_inside(worktree, file).map_err(failed)? {
        warn!(
            file = %file.display(),
            "left a session database path alone: it leads out of the worktree now, so what \
             is there isn't the file Dailies made"
        );
        return Ok(());
    }
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(failed(error)),
        _ => Ok(()),
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SqliteError {
    #[error(
        "the worktree already has {file}, from its branch or from [copy]; Dailies makes the \
         session database there itself, so leave it out of [copy]"
    )]
    Exists { file: CheckoutPath },
    #[error(
        "{file} leads out of the worktree through a symlink in its folders, so the session \
         database was not made there"
    )]
    LeavesWorktree { file: CheckoutPath },
    #[error("could not make the session database {file}")]
    Create {
        file: CheckoutPath,
        #[source]
        source: io::Error,
    },
    #[error("the main checkout has no SQLite database at {file} to clone")]
    NoMainDatabase { file: CheckoutPath },
    #[error("could not read the main checkout's SQLite database {file}")]
    ReadMain {
        file: CheckoutPath,
        #[source]
        source: io::Error,
    },
    #[error("could not clone the main checkout's SQLite database {file}")]
    Clone {
        file: CheckoutPath,
        #[source]
        source: rusqlite::Error,
    },
    #[error("could not delete the session database {}", file.display())]
    Remove {
        file: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("a session database step panicked")]
    Panicked,
}
