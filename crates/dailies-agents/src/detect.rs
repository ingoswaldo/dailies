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
    find_agent(command, path, &[])
}

/// Where an agent's `command` resolves to: as [`find`] on `path`, then, for a bare name
/// that isn't there, in each of the `fallback` folders in order, such as the folders agent
/// installers put their programs in ([`installer_folders`]). `path` always wins, and a
/// relative fallback folder is never searched.
pub fn find_agent(command: &str, path: &OsStr, fallback: &[PathBuf]) -> Option<PathBuf> {
    let command = Path::new(command);
    if command.is_absolute() {
        return is_executable(command).then(|| command.to_owned());
    }
    if command.components().count() != 1 || command.as_os_str().is_empty() {
        return None;
    }
    std::env::split_paths(path)
        .chain(fallback.iter().cloned())
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(command))
        .find(|candidate| is_executable(candidate))
}

/// The folders agents' official installers put their programs in, for [`find_agent`] to
/// search after `PATH`: installers add them to `PATH` in shell startup files that an app
/// opened from the desktop may never read. `home` is the user's home folder. The order is
/// the order to search them in; folders that don't exist are listed all the same.
///
/// Every folder is under `home`. System folders such as Homebrew's are left out: a macOS
/// login shell puts them on `PATH` (`path_helper`, Homebrew's `shellenv` in `.zprofile`),
/// and Linux's default `PATH` has `/usr/local/bin`.
pub fn installer_folders(home: &Path) -> Vec<PathBuf> {
    // Searched before nvm's folders, then `after_nvm` after them.
    let before_nvm = [
        // Claude Code's native installer, pipx and uv tools.
        ".local/bin",
        // OpenCode's installer.
        ".opencode/bin",
        // Claude Code's older local install.
        ".claude/local",
        // npm's global packages, when its prefix is the one npm's docs suggest.
        ".npm-global/bin",
        ".volta/bin",
        ".bun/bin",
    ];
    let after_nvm = [
        ".local/share/fnm/aliases/default/bin",
        "Library/Application Support/fnm/aliases/default/bin",
        ".local/share/pnpm",
        "Library/pnpm",
    ];
    before_nvm
        .iter()
        .map(|folder| home.join(folder))
        .chain(nvm_folders(home))
        .chain(after_nvm.iter().map(|folder| home.join(folder)))
        .collect()
}

/// The `bin` folder of each Node.js version nvm installed under `home`, newest first, so
/// a package installed globally under several versions runs from the newest.
fn nvm_folders(home: &Path) -> Vec<PathBuf> {
    let versions = home.join(".nvm/versions/node");
    let Ok(entries) = fs::read_dir(&versions) else {
        return Vec::new();
    };
    let mut found: Vec<(Vec<u64>, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let version = node_version(name.to_str()?)?;
            Some((version, entry.path().join("bin")))
        })
        .collect();
    found.sort_by(|(a, _), (b, _)| b.cmp(a));
    found.into_iter().map(|(_, folder)| folder).collect()
}

/// The numbers of a Node.js version folder's name such as `v22.3.0`, or `None` when the
/// name isn't one.
fn node_version(name: &str) -> Option<Vec<u64>> {
    name.strip_prefix('v')?
        .split('.')
        .map(|part| part.parse().ok())
        .collect()
}

/// A file (or a link to one) that someone may execute.
fn is_executable(file: &Path) -> bool {
    fs::metadata(file)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}
