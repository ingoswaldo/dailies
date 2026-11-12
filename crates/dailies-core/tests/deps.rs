//! Dependency pairs (EN-2): a worktree gets the main checkout's dependency folder as a
//! clone when its lockfile is the main checkout's byte for byte, and runs the pair's install
//! command otherwise.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use dailies_core::api::{ErrorKind, ProjectChoices, SessionChoices};
use dailies_core::view_models::SessionStatus;
use support::{TestHost, is_symlink, project, write};

const COMPOSER_LOCK: &str = "{\"packages\": [{\"name\": \"laravel/framework\"}]}\n";
const PACKAGE_LOCK: &str = "{\"lockfileVersion\": 3, \"packages\": {\"node_modules/vite\": {}}}\n";

/// One `[[install]]` table. The command is a TOML literal string, so it can hold `"`.
fn pair(lockfile: &str, dir: &str, command: &str) -> String {
    format!("[[install]]\nlockfile = \"{lockfile}\"\ndir = \"{dir}\"\ncommand = '{command}'\n")
}

/// One `[[install]]` table with an `after_clone` command, both TOML literal strings.
fn pair_with_after_clone(lockfile: &str, dir: &str, command: &str, after_clone: &str) -> String {
    format!(
        "{}after_clone = '{after_clone}'\n",
        pair(lockfile, dir, command)
    )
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
        .create_session("matching", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert!(
        !spawned.exists(),
        "an install command ran: {}",
        fs::read_to_string(&spawned).unwrap_or_default()
    );
    let vendor = session.worktree.as_deref().unwrap().join("vendor");
    assert!(!is_symlink(&vendor), "{} is a symlink", vendor.display());
    assert_eq!(
        fs::read_to_string(vendor.join("autoload.php")).unwrap(),
        "<?php // main\n"
    );
    assert_eq!(
        fs::read_to_string(
            session
                .worktree
                .as_deref()
                .unwrap()
                .join("node_modules/vite/package.json")
        )
        .unwrap(),
        "{\"name\": \"vite\"}\n"
    );
    fs::write(vendor.join("autoload.php"), "<?php // feat-x\n").unwrap();
    assert_eq!(
        fs::read_to_string(repo.join("vendor/autoload.php")).unwrap(),
        "<?php // main\n"
    );
    assert_eq!(
        support::status(session.worktree.as_deref().unwrap()),
        "## feat-x\n"
    );
}

#[tokio::test]
async fn after_a_clone_the_pairs_after_clone_command_runs_in_the_worktree() {
    let host = TestHost::start().await;
    let spawned = host.dir.path().join("spawned.log");
    let repo = dependency_project(
        &host,
        "after-clone",
        &pair_with_after_clone(
            "composer.lock",
            "vendor",
            &record(&spawned, "install"),
            "mkdir -p public/css && echo dumped > public/css/app.css",
        ),
    )
    .await;
    write(&repo.join("vendor/autoload.php"), "<?php // main\n");

    let session = host
        .core()
        .create_session("after-clone", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert!(!spawned.exists(), "the install command ran");
    assert_eq!(
        fs::read_to_string(
            session
                .worktree
                .as_deref()
                .unwrap()
                .join("public/css/app.css")
        )
        .unwrap(),
        "dumped\n"
    );
    assert!(!repo.join("public/css/app.css").exists());
}

#[tokio::test]
async fn after_an_install_the_pairs_after_clone_command_does_not_run() {
    let host = TestHost::start().await;
    let spawned = host.dir.path().join("spawned.log");
    let repo = dependency_project(
        &host,
        "installed",
        &pair_with_after_clone(
            "composer.lock",
            "vendor",
            "mkdir vendor",
            &record(&spawned, "after_clone"),
        ),
    )
    .await;
    write(&repo.join("vendor/autoload.php"), "<?php // main\n");
    // Not committed, so the session's branch has the lockfile from before.
    write(&repo.join("composer.lock"), "{\"packages\": []}\n");

    let session = host
        .core()
        .create_session("installed", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert!(session.worktree.as_deref().unwrap().join("vendor").is_dir());
    assert!(!spawned.exists(), "the after_clone command ran");
}

#[tokio::test]
async fn a_left_out_pairs_after_clone_command_does_not_run() {
    let host = TestHost::start().await;
    let spawned = host.dir.path().join("spawned.log");
    project(
        &host,
        "left-out",
        &["/node_modules"],
        &pair_with_after_clone(
            "yarn.lock",
            "node_modules",
            "exit 1",
            &record(&spawned, "after_clone"),
        ),
    )
    .await;

    let session = host
        .core()
        .create_session("left-out", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(session.status, Some(SessionStatus::NoProcesses));
    assert!(!spawned.exists(), "the after_clone command ran");
}

#[tokio::test]
async fn a_failing_after_clone_command_fails_setup_naming_the_folder() {
    let host = TestHost::start().await;
    let repo = dependency_project(
        &host,
        "after-clone-fails",
        &pair_with_after_clone(
            "composer.lock",
            "vendor",
            "exit 1",
            "echo \"Class Filament\\\\Upgrade not found\" >&2; exit 4",
        ),
    )
    .await;
    write(&repo.join("vendor/autoload.php"), "<?php // main\n");

    let error = host
        .core()
        .create_session("after-clone-fails", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(
        error
            .message
            .contains("the after_clone command of vendor failed"),
        "{error}"
    );
    assert!(error.message.contains("exit status: 4"), "{error}");
    assert!(error.message.contains("not found"), "{error}");
    let [session] = host.core().sessions().await.unwrap().try_into().unwrap();
    assert_eq!(session.status, Some(SessionStatus::Failed));
}

#[tokio::test]
async fn an_after_clone_command_with_a_placeholder_fails_setup_as_it_runs_before_they_have_values()
{
    let host = TestHost::start().await;
    let spawned = host.dir.path().join("spawned.log");
    let repo = dependency_project(
        &host,
        "after-clone-placeholder",
        &pair_with_after_clone(
            "composer.lock",
            "vendor",
            "exit 1",
            &format!("{} {{{{session}}}}", record(&spawned, "after_clone")),
        ),
    )
    .await;
    write(&repo.join("vendor/autoload.php"), "<?php // main\n");

    let error = host
        .core()
        .create_session(
            "after-clone-placeholder",
            "feat-x",
            &SessionChoices::default(),
        )
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(
        error.message.contains("the after_clone command of vendor"),
        "{error}"
    );
    assert!(error.message.contains("{{session}}"), "{error}");
    assert!(!spawned.exists(), "the after_clone command ran");
}

#[tokio::test]
async fn with_a_lockfile_that_differs_from_the_main_checkouts_the_install_command_makes_the_folder()
{
    let host = TestHost::start().await;
    let repo = dependency_project(
        &host,
        "differs",
        &pair(
            "composer.lock",
            "vendor",
            "mkdir vendor && echo installed > vendor/autoload.php",
        ),
    )
    .await;
    write(&repo.join("vendor/autoload.php"), "<?php // main\n");
    // Not committed, so the session's branch has the lockfile from before.
    write(&repo.join("composer.lock"), "{\"packages\": []}\n");

    let session = host
        .core()
        .create_session("differs", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(
        fs::read_to_string(
            session
                .worktree
                .as_deref()
                .unwrap()
                .join("vendor/autoload.php")
        )
        .unwrap(),
        "installed\n"
    );
    assert_eq!(
        fs::read_to_string(repo.join("vendor/autoload.php")).unwrap(),
        "<?php // main\n"
    );
}

#[tokio::test]
async fn when_the_main_checkout_has_no_folder_the_install_command_makes_it() {
    let host = TestHost::start().await;
    dependency_project(
        &host,
        "no-folder",
        &pair(
            "package-lock.json",
            "node_modules",
            "mkdir node_modules && echo installed > node_modules/.installed",
        ),
    )
    .await;

    let session = host
        .core()
        .create_session("no-folder", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(
        fs::read_to_string(
            session
                .worktree
                .as_deref()
                .unwrap()
                .join("node_modules/.installed")
        )
        .unwrap(),
        "installed\n"
    );
}

#[tokio::test]
async fn a_failing_install_command_fails_setup_and_shows_its_last_output_lines() {
    let host = TestHost::start().await;
    dependency_project(
        &host,
        "install-fails",
        &pair(
            "composer.lock",
            "vendor",
            "for n in $(seq 1 50); do echo line $n; done; sleep 0.2; \
             echo \"Your lock file is out of date\" >&2; exit 3",
        ),
    )
    .await;

    let error = host
        .core()
        .create_session("install-fails", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(
        error
            .message
            .contains("the install command of vendor failed"),
        "{error}"
    );
    assert!(error.message.contains("exit status: 3"), "{error}");
    assert!(
        error.message.contains("Your lock file is out of date"),
        "{error}"
    );
    assert!(error.message.contains("line 50"), "{error}");
    assert!(
        !error.message.contains("line 1\n"),
        "only the last lines: {error}"
    );
    let [session] = host.core().sessions().await.unwrap().try_into().unwrap();
    assert_eq!(session.status, Some(SessionStatus::Failed));
    let kinds: Vec<String> = support::owned(&session)
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(kinds, ["branch", "worktree"]);
}

#[tokio::test]
async fn an_install_command_with_a_placeholder_fails_setup_as_it_runs_before_they_have_values() {
    let host = TestHost::start().await;
    let spawned = host.dir.path().join("spawned.log");
    dependency_project(
        &host,
        "placeholder",
        &pair(
            "composer.lock",
            "vendor",
            &format!("{} {{{{session}}}}", record(&spawned, "composer")),
        ),
    )
    .await;

    let error = host
        .core()
        .create_session("placeholder", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(
        error.message.contains("the install command of vendor"),
        "{error}"
    );
    assert!(error.message.contains("{{session}}"), "{error}");
    assert!(!spawned.exists(), "the install command ran");
}

#[tokio::test]
async fn a_pair_whose_lockfile_the_worktree_lacks_is_left_out_and_setup_goes_on() {
    let host = TestHost::start().await;
    let spawned = host.dir.path().join("spawned.log");
    let repo = project(
        &host,
        "no-lockfile",
        &["/node_modules"],
        &pair("yarn.lock", "node_modules", &record(&spawned, "yarn")),
    )
    .await;
    // Only the main checkout has one, and it is ignored, so the branch doesn't.
    write(&repo.join("yarn.lock"), "# yarn lockfile v1\n");
    write(&repo.join("node_modules/vite/package.json"), "{}\n");

    let session = host
        .core()
        .create_session("no-lockfile", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(session.status, Some(SessionStatus::NoProcesses));
    assert!(!spawned.exists(), "the install command ran");
    assert!(
        fs::symlink_metadata(session.worktree.as_deref().unwrap().join("node_modules")).is_err()
    );
}

#[tokio::test]
async fn symlinks_in_node_modules_bin_still_work_after_cloning() {
    use std::os::unix::fs::PermissionsExt;

    let host = TestHost::start().await;
    let repo = dependency_project(
        &host,
        "bin-links",
        &pair("package-lock.json", "node_modules", "exit 1"),
    )
    .await;
    let script = repo.join("node_modules/vite/bin/vite.js");
    write(&script, "#!/bin/sh\necho vite 6.0.0\n");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    fs::create_dir_all(repo.join("node_modules/.bin")).unwrap();
    std::os::unix::fs::symlink("../vite/bin/vite.js", repo.join("node_modules/.bin/vite")).unwrap();

    let session = host
        .core()
        .create_session("bin-links", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let link = session
        .worktree
        .as_deref()
        .unwrap()
        .join("node_modules/.bin/vite");
    assert!(is_symlink(&link), "{} is not a symlink", link.display());
    assert_eq!(
        fs::canonicalize(&link).unwrap(),
        session
            .worktree
            .as_deref()
            .unwrap()
            .join("node_modules/vite/bin/vite.js")
            .canonicalize()
            .unwrap(),
        "the link leads out of the worktree"
    );
    let output = std::process::Command::new(&link).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "vite 6.0.0\n");
}

#[tokio::test]
async fn a_folder_the_worktree_already_has_is_kept_and_nothing_is_installed_into_it() {
    let host = TestHost::start().await;
    let spawned = host.dir.path().join("spawned.log");
    let repo = dependency_project(
        &host,
        "linked",
        &format!(
            "[copy]\nlink = [\"node_modules\"]\n\n{}",
            pair(
                "package-lock.json",
                "node_modules",
                &format!("{}; touch node_modules/installed", record(&spawned, "npm"))
            )
        ),
    )
    .await;
    write(&repo.join("node_modules/vite/package.json"), "{}\n");
    // Not committed, so without the link an install would run.
    write(
        &repo.join("package-lock.json"),
        "{\"lockfileVersion\": 3}\n",
    );

    let session = host
        .core()
        .create_session("linked", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert!(!spawned.exists(), "the install command ran");
    assert!(is_symlink(
        &session.worktree.as_deref().unwrap().join("node_modules")
    ));
    assert!(!repo.join("node_modules/installed").exists());
}

#[tokio::test]
async fn a_folder_that_leads_out_of_the_worktree_through_a_symlink_on_the_branch_is_refused() {
    let host = TestHost::start().await;
    let outside = host.dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    let repo = host.repo("escape");
    write(&repo.join("package-lock.json"), PACKAGE_LOCK);
    std::os::unix::fs::symlink(&outside, repo.join("frontend")).unwrap();
    support::commit_config(
        &repo,
        &pair("package-lock.json", "frontend/node_modules", "exit 1"),
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    // The main checkout has a real folder there instead, so there is one to clone.
    fs::remove_file(repo.join("frontend")).unwrap();
    write(
        &repo.join("frontend/node_modules/vite/package.json"),
        "{}\n",
    );

    let error = host
        .core()
        .create_session("escape", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(error.message.contains("frontend/node_modules"), "{error}");
    assert!(error.message.contains("out of the worktree"), "{error}");
    assert!(fs::symlink_metadata(outside.join("node_modules")).is_err());
}

#[tokio::test]
async fn a_folder_inside_a_linked_folder_is_neither_cloned_nor_installed_into_the_main_checkout() {
    let host = TestHost::start().await;
    let repo = project(
        &host,
        "linked-parent",
        &["/frontend"],
        &format!(
            "[copy]\nlink = [\"frontend\"]\n\n{}",
            pair(
                "frontend/package-lock.json",
                "frontend/node_modules",
                "cd frontend && mkdir node_modules"
            )
        ),
    )
    .await;
    // Through the link, the worktree's lockfile is the main checkout's own file.
    write(&repo.join("frontend/package-lock.json"), PACKAGE_LOCK);

    let error = host
        .core()
        .create_session("linked-parent", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(error.message.contains("frontend/node_modules"), "{error}");
    assert!(error.message.contains("out of the worktree"), "{error}");
    assert!(fs::symlink_metadata(repo.join("frontend/node_modules")).is_err());
}
