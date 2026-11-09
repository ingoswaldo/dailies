//! Detecting agents (AG-1) against a temporary `PATH`.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use dailies_agents::detect::find;
use tempfile::TempDir;

/// Writes a script named `name` into `dir` with the permission bits `mode`.
fn program(dir: &Path, name: &str, mode: u32) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let file = dir.join(name);
    fs::write(&file, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
    file
}

fn path_of(dirs: &[&Path]) -> OsString {
    std::env::join_paths(dirs).unwrap()
}

#[test]
fn a_bare_name_is_found_in_the_first_path_folder_that_has_it() {
    let temp = TempDir::new().unwrap();
    let (empty, first, second) = (
        temp.path().join("empty"),
        temp.path().join("first"),
        temp.path().join("second"),
    );
    fs::create_dir_all(&empty).unwrap();
    let wanted = program(&first, "claude", 0o755);
    program(&second, "claude", 0o755);

    let found = find("claude", &path_of(&[&empty, &first, &second]));

    assert_eq!(found, Some(wanted));
}

#[test]
fn a_file_that_is_not_executable_is_not_detected_and_the_search_goes_on() {
    let temp = TempDir::new().unwrap();
    let (first, second) = (temp.path().join("first"), temp.path().join("second"));
    program(&first, "codex", 0o644);
    let wanted = program(&second, "codex", 0o755);

    assert_eq!(find("codex", &path_of(&[&first])), None);
    assert_eq!(find("codex", &path_of(&[&first, &second])), Some(wanted));
}

#[test]
fn a_folder_with_the_commands_name_is_not_detected() {
    let temp = TempDir::new().unwrap();
    fs::create_dir_all(temp.path().join("bin/gemini")).unwrap();

    assert_eq!(find("gemini", &path_of(&[&temp.path().join("bin")])), None);
}

#[test]
fn an_absolute_path_is_detected_only_when_it_exists_and_is_executable() {
    let temp = TempDir::new().unwrap();
    let executable = program(temp.path(), "agent", 0o755);
    let plain = program(temp.path(), "notes", 0o644);
    let missing = temp.path().join("missing");
    let empty_path = OsString::new();

    assert_eq!(
        find(executable.to_str().unwrap(), &empty_path),
        Some(executable.clone())
    );
    assert_eq!(find(plain.to_str().unwrap(), &empty_path), None);
    assert_eq!(find(missing.to_str().unwrap(), &empty_path), None);
}

#[test]
fn a_missing_command_is_not_detected() {
    let temp = TempDir::new().unwrap();
    program(&temp.path().join("bin"), "claude", 0o755);

    assert_eq!(
        find("opencode", &path_of(&[&temp.path().join("bin")])),
        None
    );
}

#[test]
fn a_relative_path_or_a_relative_path_folder_is_never_searched() {
    let temp = TempDir::new().unwrap();
    program(&temp.path().join("bin"), "agent", 0o755);

    // Relative to whatever folder the host runs in, so never meaningful.
    assert_eq!(find("bin/agent", &path_of(&[temp.path()])), None);
    assert_eq!(find("agent", &OsString::from("bin")), None);
}
