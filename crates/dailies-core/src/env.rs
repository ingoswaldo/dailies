//! A worktree's files (architecture §4.4): copying and linking the gitignored files it
//! needs from the main checkout, reusing its dependency folders, and rewriting its env file
//! with the session's values.

mod copy;
mod deps;
mod dotenv;

use std::fs;
use std::io;
use std::path::Path;

pub(crate) use copy::{
    CopyError, CopyList, SkipReason, Skipped, bring_in, create_parent, is_taken,
};
pub(crate) use deps::{DepsError, Reuse, reuse};
pub(crate) use dotenv::{DotenvError, Replaced, default_env_file, read_env_file, rewrite};

/// Whether `path` stays inside `worktree` once the symlinks in its folders are followed. A
/// symlink the branch has could otherwise send a write outside the worktree, where cutting
/// the session would never remove it, or into the main checkout. Only the folders that
/// exist are followed: the rest are made inside the last one that does.
pub(crate) fn stays_inside(worktree: &Path, path: &Path) -> io::Result<bool> {
    let worktree = fs::canonicalize(worktree)?;
    for folder in path.ancestors().skip(1) {
        match fs::canonicalize(folder) {
            Ok(real) => return Ok(real.starts_with(&worktree)),
            Err(error) if is_missing(&error) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(false)
}

/// Whether `error` says there is nothing at a path: no file, or a file where one of its
/// folders would be.
fn is_missing(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}
