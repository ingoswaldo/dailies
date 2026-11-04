//! Dependency pairs (EN-2): the folder a lockfile installs, such as `vendor` from
//! `composer.lock`. A worktree whose lockfile is the main checkout's byte for byte gets the
//! main checkout's folder as a clone, which APFS makes near-instantly and without using
//! space. Otherwise the folder needs the pair's install command, which the caller runs.

use std::fs;
use std::io;
use std::path::Path;

use dailies_domain::checkout_path::CheckoutPath;
use dailies_domain::config::schema::DependencyPair;
use nix::errno::Errno;

/// How a worktree gets a dependency pair's folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reuse {
    /// Cloned from the main checkout.
    Cloned,
    /// Not cloned, so the pair's install command has to make it.
    Install(NotCloned),
    /// Neither cloned nor to be installed. Not a failure: setup goes on without it.
    LeftOut(LeftOut),
}

/// Why a dependency pair was left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LeftOut {
    /// The worktree has no lockfile to compare or install from, as when a preset lists a
    /// package manager the project doesn't use.
    NoLockfile,
    /// The worktree already has something at the folder's path: from its branch, or from
    /// `[copy]`. It is kept as it is, since a `[copy] link` there leads to the main
    /// checkout's folder, which an install would change.
    Exists,
}

impl LeftOut {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::NoLockfile => "the worktree has no such lockfile",
            Self::Exists => "the worktree already has the folder",
        }
    }
}

/// Why a dependency folder wasn't cloned from the main checkout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotCloned {
    /// The worktree's lockfile isn't the main checkout's byte for byte, or the main
    /// checkout has none.
    LockfileDiffers,
    /// The main checkout has no folder to clone.
    NoFolder,
}

impl NotCloned {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::LockfileDiffers => "the lockfile differs from the main checkout's",
            Self::NoFolder => "the main checkout has no such folder",
        }
    }
}

/// Clones `pair`'s folder from `main_checkout` into `worktree` when their lockfiles match
/// and the main checkout has the folder, and says whether it did.
pub(crate) async fn reuse(
    main_checkout: &Path,
    worktree: &Path,
    pair: &DependencyPair,
) -> Result<Reuse, DepsError> {
    let (main_checkout, worktree) = (main_checkout.to_owned(), worktree.to_owned());
    let (lockfile, dir) = (pair.lockfile.clone(), pair.dir.clone());
    tokio::task::spawn_blocking(move || reuse_now(&main_checkout, &worktree, &lockfile, &dir))
        .await
        .map_err(|_| DepsError::Panicked)?
}

fn reuse_now(
    main_checkout: &Path,
    worktree: &Path,
    lockfile: &CheckoutPath,
    dir: &CheckoutPath,
) -> Result<Reuse, DepsError> {
    let lockfile_failed = |source| DepsError::Lockfile {
        lockfile: lockfile.clone(),
        source,
    };
    let clone_failed = |source| DepsError::Clone {
        dir: dir.clone(),
        source,
    };
    let Some(ours) = read_if_exists(&worktree.join(lockfile.as_path())).map_err(lockfile_failed)?
    else {
        return Ok(Reuse::LeftOut(LeftOut::NoLockfile));
    };
    let to = worktree.join(dir.as_path());
    if super::copy::is_taken(&to).map_err(clone_failed)? {
        return Ok(Reuse::LeftOut(LeftOut::Exists));
    }
    // Before cloning or installing: either would write through such a symlink, possibly
    // into the main checkout when `[copy] link` made it.
    if !super::stays_inside(worktree, &to).map_err(clone_failed)? {
        return Err(DepsError::LeavesWorktree { dir: dir.clone() });
    }
    let theirs =
        read_if_exists(&main_checkout.join(lockfile.as_path())).map_err(lockfile_failed)?;
    if theirs.as_ref() != Some(&ours) {
        return Ok(Reuse::Install(NotCloned::LockfileDiffers));
    }

    let Some(from) = folder(&main_checkout.join(dir.as_path())).map_err(clone_failed)? else {
        return Ok(Reuse::Install(NotCloned::NoFolder));
    };
    super::copy::create_parent(&to).map_err(clone_failed)?;
    clone_folder(&from, &to).map_err(clone_failed)?;
    Ok(Reuse::Cloned)
}

/// The bytes of the file at `path`, or `None` when there is none.
fn read_if_exists(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if is_missing(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The real path of the folder at `path`, following symlinks, or `None` when there is no
/// folder there.
fn folder(path: &Path) -> io::Result<Option<std::path::PathBuf>> {
    match fs::canonicalize(path) {
        Ok(real) if real.is_dir() => Ok(Some(real)),
        Ok(_) => Ok(None),
        Err(error) if is_missing(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

fn is_missing(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

/// Clones the folder `from` to `to`: whole, in one call, where the file system can (APFS's
/// `clonefile` on macOS), and file by file otherwise, as `[copy]` copies folders.
fn clone_folder(from: &Path, to: &Path) -> io::Result<()> {
    if cfg!(target_os = "macos") {
        match reflink_copy::reflink(from, to) {
            Err(error) if cannot_clone(&error) => {}
            cloned => return cloned,
        }
    }
    super::copy::copy_folder(from, to)
}

/// Whether `clonefile` failed because the file system can't clone from `from` to `to` at all
/// (it isn't APFS, or they are on different volumes), in which case it made nothing.
fn cannot_clone(error: &io::Error) -> bool {
    error
        .raw_os_error()
        .is_some_and(|code| matches!(Errno::from_raw(code), Errno::ENOTSUP | Errno::EXDEV))
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum DepsError {
    #[error("could not compare {lockfile} with the main checkout's")]
    Lockfile {
        lockfile: CheckoutPath,
        #[source]
        source: io::Error,
    },
    #[error("could not clone {dir} from the main checkout")]
    Clone {
        dir: CheckoutPath,
        #[source]
        source: io::Error,
    },
    #[error(
        "{dir} leads out of the worktree through a symlink in its folders, so it was \
         neither cloned nor installed"
    )]
    LeavesWorktree { dir: CheckoutPath },
    #[error("cloning a dependency folder panicked")]
    Panicked,
}
