//! The host lock (ADR-0001, NF-10): `$DAILIES_HOME/host.lock`, locked by the one running
//! host. While locked it also holds where the host listens, for clients to read.
//!
//! Clients trust what the file says only while a host holds the lock: a host that crashed
//! leaves its addresses behind, and the port may belong to another process by now, which
//! must never receive the control token (NF-7).

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tracing::warn;

/// What a running host publishes in its lock file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HostInfo {
    pub(crate) pid: u32,
    pub(crate) control: SocketAddr,
    pub(crate) proxy: SocketAddr,
}

/// How often, and how long apart, a starting host tries to take a lock it finds held. A
/// client holds it shared for a moment while it checks for a host.
const LOCK_ATTEMPTS: u32 = 20;
const LOCK_RETRY: Duration = Duration::from_millis(25);

impl HostInfo {
    /// What the running host published in the lock file at `path`. `None` when no host
    /// holds the lock, or one does but hasn't published yet because it is still starting.
    pub(crate) fn read(path: &Path) -> io::Result<Option<Self>> {
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        match file.try_lock_shared() {
            // Nobody holds it, so nobody is listening where it says. Closing the file
            // releases the shared lock.
            Ok(()) => return Ok(None),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(error),
        }
        let mut text = String::new();
        file.read_to_string(&mut text)?;
        if text.is_empty() {
            return Ok(None);
        }
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

/// Held for as long as this process is the host. Dropping it empties the lock file and
/// releases the lock.
#[derive(Debug)]
pub(crate) struct HostLock {
    file: File,
}

/// Why the lock couldn't be taken.
#[derive(Debug)]
pub(crate) enum LockError {
    /// Another process holds it; `pid` is the one it published, if any.
    Held {
        pid: Option<u32>,
    },
    Io(io::Error),
}

impl HostLock {
    pub(crate) fn acquire(path: &Path) -> Result<Self, LockError> {
        // Not truncated on open: a host that is already running keeps what it published.
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(LockError::Io)?;
        for _ in 1..LOCK_ATTEMPTS {
            match file.try_lock() {
                Ok(()) => return Ok(Self { file }),
                // Maybe only a client checking for a host; it lets go at once.
                Err(TryLockError::WouldBlock) => thread::sleep(LOCK_RETRY),
                Err(TryLockError::Error(error)) => return Err(LockError::Io(error)),
            }
        }
        match file.try_lock() {
            Ok(()) => Ok(Self { file }),
            Err(TryLockError::WouldBlock) => Err(LockError::Held {
                pid: published_pid(&mut file),
            }),
            Err(TryLockError::Error(error)) => Err(LockError::Io(error)),
        }
    }

    /// Replaces what the lock file says with `info`.
    pub(crate) fn publish(&mut self, info: &HostInfo) -> io::Result<()> {
        let json = serde_json::to_vec(info).map_err(io::Error::other)?;
        self.file.set_len(0)?;
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&json)?;
        self.file.sync_data()
    }
}

impl Drop for HostLock {
    fn drop(&mut self) {
        // Clients that read the file after this find nothing and report that no host runs.
        if let Err(error) = self.file.set_len(0) {
            warn!(%error, "could not clear the host lock file");
        }
    }
}

/// The pid the running host published, for telling a second host who holds the lock. Only
/// a hint, so a file that can't be read just leaves it out.
fn published_pid(file: &mut File) -> Option<u32> {
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    serde_json::from_str::<HostInfo>(&text)
        .ok()
        .map(|info| info.pid)
}
