//! Rewrites a worktree session's env file with the session's values (EN-4, ADR-0005).
//!
//! The new text goes into a new file next to the env file, which is then renamed over it.
//! A rename replaces a symlink rather than writing through it, so an env file that `[copy]
//! link` made a symlink to the main checkout's becomes a rewritten copy, and the main
//! checkout's env file is only ever read (principle 9).

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use dailies_domain::checkout_path::CheckoutPath;
use dailies_domain::env_file::{self, EnvKey};

/// The env file Dailies rewrites when the config's `[env] file` names none (EN-4).
pub(crate) fn default_env_file() -> CheckoutPath {
    ".env".parse().expect("`.env` is a valid checkout path")
}

/// The text of the env file at `file` in `checkout`; empty when there is none.
pub(crate) async fn read_env_file(checkout: &Path, file: &CheckoutPath) -> io::Result<String> {
    match tokio::fs::read_to_string(checkout.join(file.as_path())).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        read => read,
    }
}

/// What the rewritten env file took the place of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Replaced {
    /// The worktree had no env file: the new one holds only the values, readable by its
    /// owner only, as env files often come to hold secrets.
    Nothing,
    /// A file, rewritten.
    File,
    /// A symlink, such as one `[copy] link` made: what it led to was read, and a rewritten
    /// copy took the symlink's place.
    Symlink,
}

/// Sets `values` in the env file at `file` in `worktree`, keeping the rest of it as it is
/// (`env_file::rewrite`), and its permissions.
pub(crate) async fn rewrite(
    worktree: &Path,
    file: CheckoutPath,
    values: BTreeMap<EnvKey, String>,
) -> Result<Replaced, DotenvError> {
    let worktree = worktree.to_owned();
    tokio::task::spawn_blocking(move || rewrite_now(&worktree, &file, &values))
        .await
        .map_err(|_| DotenvError::Panicked)?
}

fn rewrite_now(
    worktree: &Path,
    file: &CheckoutPath,
    values: &BTreeMap<EnvKey, String>,
) -> Result<Replaced, DotenvError> {
    let path = worktree.join(file.as_path());
    let failed = |source| DotenvError::Io {
        file: file.clone(),
        source,
    };
    if !super::stays_inside(worktree, &path).map_err(failed)? {
        return Err(DotenvError::LeavesWorktree { file: file.clone() });
    }
    let (text, permissions, replaced) = match fs::read_to_string(&path) {
        Ok(text) => {
            let permissions = fs::metadata(&path).map_err(failed)?.permissions();
            let is_symlink = fs::symlink_metadata(&path)
                .map_err(failed)?
                .file_type()
                .is_symlink();
            let replaced = if is_symlink {
                Replaced::Symlink
            } else {
                Replaced::File
            };
            (text, Some(permissions), replaced)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            (String::new(), None, Replaced::Nothing)
        }
        Err(source) => return Err(failed(source)),
    };

    let folder = path.parent().unwrap_or(worktree);
    fs::create_dir_all(folder).map_err(failed)?;
    let mut new = tempfile::Builder::new()
        .prefix(".dailies-env-")
        .tempfile_in(folder)
        .map_err(failed)?;
    new.write_all(env_file::rewrite(&text, values).as_bytes())
        .map_err(failed)?;
    if let Some(permissions) = permissions {
        new.as_file().set_permissions(permissions).map_err(failed)?;
    }
    new.as_file().sync_all().map_err(failed)?;
    new.persist(&path).map_err(|error| failed(error.error))?;
    Ok(replaced)
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum DotenvError {
    #[error("could not rewrite the env file {file}")]
    Io {
        file: CheckoutPath,
        #[source]
        source: io::Error,
    },
    #[error(
        "the env file {file} leads out of the worktree through a symlink in its folders, so \
         it was not rewritten"
    )]
    LeavesWorktree { file: CheckoutPath },
    #[error("rewriting the env file panicked")]
    Panicked,
}
