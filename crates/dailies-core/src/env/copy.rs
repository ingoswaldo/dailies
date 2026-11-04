//! Brings the gitignored files `[copy]` lists into a new worktree (EN-1): `files` are copied
//! from the main checkout, as a copy-on-write clone where the file system has one, and
//! `link` entries become symlinks to the main checkout's path.

use std::fs;
use std::io;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use dailies_domain::checkout_path::CheckoutPath;
use dailies_domain::config::merge::CopyConfig;

/// What `[copy]` lists.
#[derive(Debug)]
pub(crate) struct CopyList {
    /// Copied into the worktree.
    pub(crate) files: Vec<CheckoutPath>,
    /// Symlinked to the main checkout.
    pub(crate) link: Vec<CheckoutPath>,
}

impl From<CopyConfig> for CopyList {
    fn from(CopyConfig { files, link }: CopyConfig) -> Self {
        Self {
            files: files.map(|files| files.value).unwrap_or_default(),
            link: link.map(|link| link.value).unwrap_or_default(),
        }
    }
}

/// A `[copy]` entry that was left out. Not a failure: setup goes on without it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Skipped {
    pub(crate) path: CheckoutPath,
    pub(crate) reason: SkipReason,
}

/// Why a `[copy]` entry was left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SkipReason {
    /// The main checkout has nothing at the path.
    Missing,
    /// The worktree already has something at the path, or a file where one of its folders
    /// would be: from its branch, or from an earlier `[copy]` entry. It is left as it is, as
    /// replacing it could change files the branch tracks.
    Exists,
}

/// How an entry gets into the worktree.
#[derive(Debug, Clone, Copy)]
enum Way {
    Copy,
    Link,
}

/// Brings `list` from `main_checkout` into `worktree`, and returns the entries it left out.
/// Stops at the first entry it can't bring in.
pub(crate) async fn bring_in(
    main_checkout: &Path,
    worktree: &Path,
    list: CopyList,
) -> Result<Vec<Skipped>, CopyError> {
    let (main_checkout, worktree) = (main_checkout.to_owned(), worktree.to_owned());
    tokio::task::spawn_blocking(move || bring_in_now(&main_checkout, &worktree, &list))
        .await
        .map_err(|_| CopyError::Panicked)?
}

fn bring_in_now(
    main_checkout: &Path,
    worktree: &Path,
    list: &CopyList,
) -> Result<Vec<Skipped>, CopyError> {
    let entries = list
        .files
        .iter()
        .map(|path| (path, Way::Copy))
        .chain(list.link.iter().map(|path| (path, Way::Link)));
    let mut skipped = Vec::new();
    for (path, way) in entries {
        let from = main_checkout.join(path.as_path());
        let to = worktree.join(path.as_path());
        let failed = |source| CopyError::new(way, path, source);
        let skip = if !exists(&from).map_err(failed)? {
            Some(SkipReason::Missing)
        } else if !stays_inside(worktree, &to).map_err(failed)? {
            return Err(CopyError::LeavesWorktree { path: path.clone() });
        } else if is_taken(&to).map_err(failed)? {
            Some(SkipReason::Exists)
        } else {
            None
        };
        if let Some(reason) = skip {
            skipped.push(Skipped {
                path: path.clone(),
                reason,
            });
            continue;
        }
        create_parent(&to).map_err(failed)?;
        match way {
            Way::Copy => copy(&from, &to),
            Way::Link => symlink(&from, &to),
        }
        .map_err(failed)?;
    }
    Ok(skipped)
}

/// Whether there is a file or folder at `path`, following symlinks.
fn exists(path: &Path) -> io::Result<bool> {
    match fs::metadata(path) {
        Ok(_) => Ok(true),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// Whether `path` stays inside `worktree` once the symlinks in its folders are followed. A
/// symlink the branch has could otherwise send a copy outside the worktree, where cutting
/// the session would never remove it. Only the folders that exist are followed: the rest are
/// made inside the last one that does.
fn stays_inside(worktree: &Path, path: &Path) -> io::Result<bool> {
    let worktree = fs::canonicalize(worktree)?;
    for folder in path.ancestors().skip(1) {
        match fs::canonicalize(folder) {
            Ok(real) => return Ok(real.starts_with(&worktree)),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(false)
}

/// Whether the worktree has something at `path`, a symlink included, or a file where one of
/// its folders would be.
fn is_taken(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => Ok(true),
        Err(error) => Err(error),
    }
}

/// Copies the file or folder at `from` to `to`, following `from` when it is a symlink.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let kind = fs::metadata(from)?.file_type();
    if kind.is_dir() {
        copy_folder(from, to)
    } else if kind.is_file() {
        copy_file(from, to)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "it is neither a file nor a folder",
        ))
    }
}

/// Copies the folder `from` to `to`, file by file, as `cp -R` does: symlinks inside it stay
/// symlinks with the same target, and sockets and other special files, which hold no data,
/// are left out. Walked here rather than cloned whole, because only macOS clones folders.
fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            symlink(fs::read_link(&from)?, &to)?;
        } else if kind.is_dir() {
            copy_folder(&from, &to)?;
        } else if kind.is_file() {
            copy_file(&from, &to)?;
        }
    }
    // Last, so a folder that only its owner may write to can still be filled.
    fs::set_permissions(to, folder_permissions(&fs::metadata(from)?))
}

/// The permissions of a copy of the folder `source`: its own for others, so a private
/// folder stays private, but always readable, writable and searchable by its owner, so
/// cutting the session can remove the worktree.
fn folder_permissions(source: &fs::Metadata) -> fs::Permissions {
    fs::Permissions::from_mode(source.permissions().mode() | 0o700)
}

/// Copies the file `from` to `to` as a copy-on-write clone where the file system has one,
/// with its permissions.
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    reflink_copy::reflink_or_copy(from, to).map(drop)
}

fn create_parent(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(parent) => fs::create_dir_all(parent),
        None => Ok(()),
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum CopyError {
    #[error("could not copy {path} from the main checkout")]
    Copy {
        path: CheckoutPath,
        #[source]
        source: io::Error,
    },
    #[error("could not link {path} to the main checkout")]
    Link {
        path: CheckoutPath,
        #[source]
        source: io::Error,
    },
    #[error(
        "{path} leads out of the worktree through a symlink in its folders, so it was not \
         copied or linked"
    )]
    LeavesWorktree { path: CheckoutPath },
    #[error("copying the files of [copy] panicked")]
    Panicked,
}

impl CopyError {
    fn new(way: Way, path: &CheckoutPath, source: io::Error) -> Self {
        let path = path.clone();
        match way {
            Way::Copy => Self::Copy { path, source },
            Way::Link => Self::Link { path, source },
        }
    }
}
