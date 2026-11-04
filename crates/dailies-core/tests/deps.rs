//! Dependency pairs (EN-2): a worktree gets the main checkout's dependency folder as a
//! clone when its lockfile is the main checkout's byte for byte, and runs the pair's install
//! command otherwise.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use support::{TestHost, is_symlink, project, write};

const COMPOSER_LOCK: &str = "{\"packages\": [{\"name\": \"laravel/framework\"}]}\n";
const PACKAGE_LOCK: &str = "{\"lockfileVersion\": 3, \"packages\": {\"node_modules/vite\": {}}}\n";

/// One `[[install]]` table. The command is a TOML literal string, so it can hold `"`.
fn pair(lockfile: &str, dir: &str, command: &str) -> String {
    format!("[[install]]\nlockfile = \"{lockfile}\"\ndir = \"{dir}\"\ncommand = '{command}'\n")
}

/// A command that adds `name` to the file `log`, outside the worktree, so a test can tell
/// whether it ran.
fn record(log: &Path, name: &str) -> String {
    format!("echo {name} >> {}", log.display())
}

/// A project `name` whose `.dailies.toml` holds `config`, with `composer.lock` and
/// `package-lock.json` committed and `vendor` and `node_modules` ignored, added to `host`.
async fn dependency_project(host: &TestHost, name: &str, config: &str) -> PathBuf {
    let repo = project(host, name, &["/vendor", "/node_modules"], config).await;
    write(&repo.join("composer.lock"), COMPOSER_LOCK);
    write(&repo.join("package-lock.json"), PACKAGE_LOCK);
    support::commit_all(&repo, "add the lockfiles");
    repo
}

#[tokio::test]
async fn with_matching_lockfiles_the_folders_are_cloned_from_the_main_checkout_without_an_install()
{
    let host = TestHost::start().await;
    let spawned = host.dir.path().join("spawned.log");
    let repo = dependency_project(
        &host,
        "matching",
        &(pair("composer.lock", "vendor", &record(&spawned, "composer"))
            + &pair(
                "package-lock.json",
                "node_modules",
                &record(&spawned, "npm"),
            )),
    )
    .await;
    write(&repo.join("vendor/autoload.php"), "<?php // main\n");
    write(
        &repo.join("node_modules/vite/package.json"),
        "{\"name\": \"vite\"}\n",
    );

    let session = host
        .core()
        .create_session("matching", "feat-x")
        .await
        .unwrap();

    assert!(
        !spawned.exists(),
        "an install command ran: {}",
        fs::read_to_string(&spawned).unwrap_or_default()
    );
    let vendor = session.worktree.join("vendor");
    assert!(!is_symlink(&vendor), "{} is a symlink", vendor.display());
    assert_eq!(
        fs::read_to_string(vendor.join("autoload.php")).unwrap(),
        "<?php // main\n"
    );
    assert_eq!(
        fs::read_to_string(session.worktree.join("node_modules/vite/package.json")).unwrap(),
        "{\"name\": \"vite\"}\n"
    );
    fs::write(vendor.join("autoload.php"), "<?php // feat-x\n").unwrap();
    assert_eq!(
        fs::read_to_string(repo.join("vendor/autoload.php")).unwrap(),
        "<?php // main\n"
    );
    assert_eq!(support::status(&session.worktree), "## feat-x\n");
}
