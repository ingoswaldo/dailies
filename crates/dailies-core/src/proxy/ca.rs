//! The local certificate authority (EN-6): made once per `DAILIES_HOME`, it signs a
//! certificate for each session host, so browsers that trust it accept every session URL.
//!
//! Private keys never reach a log: the types that hold them show only their paths in
//! `Debug` (rule obs-no-sensitive-data).

mod authority;
mod leaf;

use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rustls::crypto::CryptoProvider;
use tracing::warn;

pub(crate) use authority::{Authority, COMMON_NAME};
pub(crate) use leaf::{Certificates, PROBE_HOST, TlsFiles};

/// Owner read and write, nothing for anyone else.
const OWNER_ONLY: u32 = 0o600;

/// A folder only its owner can list or enter.
const OWNER_ONLY_DIR: u32 = 0o700;

/// Why the certificate authority couldn't be loaded, made, or sign a certificate.
#[derive(Debug, thiserror::Error)]
pub(crate) enum CaError {
    #[error("could not read or write {}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(
        "{} is missing, so the certificate authority can't sign certificates; remove {} to \
         make a new one, then run `dailies trust` again",
        key.display(),
        key.parent().unwrap_or(key).display()
    )]
    MissingKey { key: PathBuf },
    #[error("{} is not a certificate", path.display())]
    InvalidCertificate {
        path: PathBuf,
        #[source]
        source: rustls::pki_types::pem::Error,
    },
    #[error("{} is not a private key", path.display())]
    InvalidKey {
        path: PathBuf,
        #[source]
        source: rcgen::Error,
    },
    #[error("could not make a certificate")]
    Certificate(#[from] rcgen::Error),
    #[error("could not use a certificate for TLS")]
    Tls(#[from] rustls::Error),
    #[error("the certificate work stopped unexpectedly")]
    Panicked,
}

impl CaError {
    fn io(path: &Path) -> impl FnOnce(io::Error) -> Self + '_ {
        move |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}

/// ring, the one crypto library Dailies builds.
#[expect(
    deprecated,
    reason = "rustls deprecates ring only for lacking post-quantum algorithms, and this TLS \
              never leaves the computer; aws-lc-rs would add a second crypto library"
)]
pub(crate) fn crypto_provider() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// Creates `dir` and its parents, if missing, for its owner only.
fn create_private_dir(dir: &Path) -> Result<(), CaError> {
    DirBuilder::new()
        .recursive(true)
        .mode(OWNER_ONLY_DIR)
        .create(dir)
        .map_err(CaError::io(dir))
}

/// Writes `contents` to `path`, readable by its owner only, for a private key.
fn write_private(path: &Path, contents: &str) -> Result<(), CaError> {
    let write = || -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(OWNER_ONLY)
            .open(path)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        // `mode` only applies to a new file; one left behind keeps its own.
        fs::set_permissions(path, Permissions::from_mode(OWNER_ONLY))
    };
    write().map_err(CaError::io(path))
}

/// Makes the private key at `path` readable by its owner only, if it isn't already.
fn restrict_to_owner(path: &Path) -> Result<(), CaError> {
    let mode = fs::metadata(path)
        .map_err(CaError::io(path))?
        .permissions()
        .mode();
    if mode & 0o077 != 0 {
        warn!(path = %path.display(), mode = format!("{mode:o}"), "a private key was readable by others; restricting it to its owner");
        fs::set_permissions(path, Permissions::from_mode(OWNER_ONLY)).map_err(CaError::io(path))?;
    }
    Ok(())
}

/// Writes `contents` to `path` through a temporary file, so a reader never sees half of it.
fn write_whole(path: &Path, contents: &str) -> Result<(), CaError> {
    let partial = path.with_extension("partial");
    fs::write(&partial, contents).map_err(CaError::io(&partial))?;
    fs::rename(&partial, path).map_err(CaError::io(path))
}
