//! Finding an agent's command (AG-1). Pure over its inputs: the caller passes the `PATH` to
//! search, so the host decides which environment counts. It only looks at files; it never
//! runs the agent.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Where `command` resolves to, or `None` when the agent isn't detected.
///
/// An absolute path resolves to itself when it is an executable file. A bare name is looked
/// up in each folder of `path` (a `PATH` value) in order, and the first executable file of
/// that name wins. A relative path, and a relative or empty `PATH` folder, would depend on
/// the folder the host happens to run in, so they never resolve.
pub fn find(command: &str, path: &OsStr) -> Option<PathBuf> {
    let command = Path::new(command);
    if command.is_absolute() {
        return is_executable(command).then(|| command.to_owned());
    }
    if command.components().count() != 1 || command.as_os_str().is_empty() {
        return None;
    }
    std::env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(command))
        .find(|candidate| is_executable(candidate))
}

/// A file (or a link to one) that someone may execute.
fn is_executable(file: &Path) -> bool {
    fs::metadata(file)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}
