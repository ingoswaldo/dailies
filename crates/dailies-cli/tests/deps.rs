//! Dependency pairs (EN-2) seen from `dailies serve`: its log says how each folder came into
//! the worktree and carries the install command's output, and stopping it ends an install.

mod support;

use std::process::Stdio;
use std::thread;
use std::time::{Duration, Instant};

use support::{Sandbox, assert_success, commit_all, write};

/// One `[[install]]` table. The command is a TOML literal string, so it can hold `"`.
fn pair(lockfile: &str, dir: &str, command: &str) -> String {
    format!("[[install]]\nlockfile = \"{lockfile}\"\ndir = \"{dir}\"\ncommand = '{command}'\n")
}

/// The line of `log` that holds `message`.
fn line_with<'a>(log: &'a str, message: &str) -> &'a str {
    log.lines()
        .find(|line| line.contains(message))
        .unwrap_or_else(|| panic!("no line says {message:?}:\n{log}"))
}

#[test]
fn serve_logs_how_each_dependency_folder_came_and_the_install_output() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("deps");
    write(&repo, ".gitignore", "/vendor\n/node_modules\n");
    write(&repo, "composer.lock", "{\"packages\": []}\n");
    write(&repo, "package-lock.json", "{\"lockfileVersion\": 3}\n");
    write(
        &repo,
        ".dailies.toml",
        &(pair("composer.lock", "vendor", "exit 1")
            + &pair(
                "package-lock.json",
                "node_modules",
                "echo \"added 42 packages\"; mkdir node_modules",
            )
            + &pair("yarn.lock", "node_modules", "exit 1")),
    );
    commit_all(&repo);
    write(&repo, "vendor/autoload.php", "<?php\n");
    let mut serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));

    assert_success(&sandbox.dailies(&["session", "create", "deps", "feat-x"]));

    serve.stop();
    let log = serve.log();
    let cloned = line_with(&log, "cloned a dependency folder from the main checkout");
    assert!(cloned.contains("session=deps/feat-x"), "{cloned}");
    assert!(cloned.contains("dir=vendor"), "{cloned}");
    let installing = line_with(&log, "installing a dependency folder");
    assert!(installing.contains("dir=node_modules"), "{installing}");
    assert!(
        installing.contains("the main checkout has no such folder"),
        "{installing}"
    );
    let output = line_with(&log, "added 42 packages");
    assert!(output.contains("session=deps/feat-x"), "{output}");
    assert!(output.contains("dir=node_modules"), "{output}");
    line_with(&log, "installed a dependency folder");
    let left_out = line_with(&log, "left out a dependency pair");
    assert!(left_out.contains("lockfile=yarn.lock"), "{left_out}");
}

#[test]
fn stopping_serve_during_an_install_ends_the_install_and_what_it_started() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("slow");
    write(&repo, "composer.lock", "{\"packages\": []}\n");
    write(
        &repo,
        ".dailies.toml",
        &pair(
            "composer.lock",
            "vendor",
            "sleep 60 & echo $! > sleep.pid; wait",
        ),
    );
    commit_all(&repo);
    let mut serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    let create = sandbox
        .command(&["session", "create", "slow", "feat-x"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let worktree = sandbox
        .home()
        .canonicalize()
        .unwrap()
        .join("worktrees/slow/feat-x");
    let sleep: i32 = support::wait_for_file(&worktree.join("sleep.pid"))
        .trim()
        .parse()
        .unwrap();

    let status = serve.stop();

    assert!(status.success(), "{status}\n{}", serve.log());
    let deadline = Instant::now() + Duration::from_secs(5);
    while support::process_exists(sleep) {
        assert!(
            Instant::now() < deadline,
            "what the install started outlived serve"
        );
        thread::sleep(Duration::from_millis(50));
    }
    let created = create.wait_with_output().unwrap();
    assert!(!created.status.success(), "the session was created");
}
