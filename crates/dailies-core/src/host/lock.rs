//! The host lock (ADR-0001, NF-10): `$DAILIES_HOME/host.lock`, locked by the one running
//! host. While locked it also holds where the host listens, for clients to read.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::SocketAddr;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tracing::warn;

/// What a running host publishes in its lock file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HostInfo {
    pub(crate) pid: u32,
    pub(crate) control: SocketAddr,
    pub(crate) proxy: SocketAddr,
}

impl HostInfo {
    /// What the lock file at `path` says, if a host has published anything there.
    pub(crate) fn read(path: &Path) -> io::Result<Option<Self>> {
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(read_info(&mut file))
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
        match file.try_lock() {
            Ok(()) => Ok(Self { file }),
            Err(TryLockError::WouldBlock) => Err(LockError::Held {
                pid: read_info(&mut file).map(|info| info.pid),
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

fn read_info(file: &mut File) -> Option<HostInfo> {
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    serde_json::from_str(&text).ok()
}
