//! `dailies edit` (RV-3): a checkout, or a path inside it, in the editor the settings choose.
//! No real editor runs: on macOS `osascript` and `open` are stand-ins (see
//! [`FakeApps`](support::FakeApps)), on Linux the desktop's applications and `gio` are (see
//! [`FakeDesktop`](support::FakeDesktop)).

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

#[cfg(target_os = "macos")]
mod macos {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};

    use super::support::{self, FakeApps, Sandbox, Serve, assert_success, stderr, stdout};

    const PHPSTORM: &str = "com.jetbrains.PhpStorm";
    const ZED: &str = "dev.zed.Zed";
    const SUBLIME: &str = "com.sublimetext.4";

    /// A host with the apps `installed`, and the project `shop` with the worktree session
    /// `shop/feat-x`. Returns the host, the apps and the project's repository.
    fn shop_with_session(sandbox: &Sandbox, installed: &[&str]) -> (Serve, FakeApps, PathBuf) {
        let apps = FakeApps::new(sandbox, installed);
        let serve = apps.serve(sandbox, |_| {});
        let repo = sandbox.repo("shop");
        support::write(&repo, "src/app.php", "<?php\n");
        support::commit_all(&repo);
        assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
        assert_success(&sandbox.dailies(&["session", "create", "shop", "feat-x"]));
        (serve, apps, repo)
    }

    fn worktree(sandbox: &Sandbox) -> PathBuf {
        sandbox.home().join("worktrees/shop/feat-x")
    }

    /// What `open` was called with, its paths made canonical.
    fn opened(apps: &FakeApps) -> Vec<String> {
        apps.opened()
            .expect("open was never called")
            .into_iter()
            .map(|argument| match Path::new(&argument).canonicalize() {
                Ok(path) if argument.starts_with('/') => path.display().to_string(),
                _ => argument,
            })
            .collect()
    }

    fn canonical(path: &Path) -> String {
        path.canonicalize().unwrap().display().to_string()
    }

    #[test]
    fn edit_opens_a_sessions_worktree_in_the_chosen_editor() {
        let sandbox = Sandbox::new();
        let (_serve, apps, _repo) = shop_with_session(&sandbox, &[ZED, PHPSTORM]);
        assert_success(&sandbox.dailies(&["settings", "editor", "phpstorm"]));

        let output = sandbox.dailies(&["edit", "shop/feat-x"]);

        assert_success(&output);
        assert_eq!(
            opened(&apps),
            ["-b", PHPSTORM, &canonical(&worktree(&sandbox))]
        );
        let line = stdout(&output);
        assert!(line.starts_with("Opened "), "{line}");
        assert!(
            line.ends_with("worktrees/shop/feat-x in PhpStorm\n"),
            "{line}"
        );
    }

    #[test]
    fn edit_opens_a_projects_main_checkout() {
        let sandbox = Sandbox::new();
        let (_serve, apps, repo) = shop_with_session(&sandbox, &[ZED]);

        let output = sandbox.dailies(&["edit", "shop"]);

        assert_success(&output);
        assert_eq!(opened(&apps), ["-b", ZED, &canonical(&repo)]);
        assert!(
            stdout(&output).ends_with(" in Zed\n"),
            "{}",
            stdout(&output)
        );
    }

    #[test]
    fn edit_opens_a_file_inside_the_checkout_after_the_checkout() {
        let sandbox = Sandbox::new();
        let (_serve, apps, _repo) = shop_with_session(&sandbox, &[PHPSTORM]);
        assert_success(&sandbox.dailies(&["settings", "editor", "phpstorm"]));

        let output = sandbox.dailies(&["edit", "shop/feat-x", "src/app.php"]);

        assert_success(&output);
        let worktree = worktree(&sandbox);
        assert_eq!(
            opened(&apps),
            [
                "-b",
                PHPSTORM,
                &canonical(&worktree),
                &canonical(&worktree.join("src/app.php"))
            ]
        );
        assert!(
            stdout(&output).ends_with("worktrees/shop/feat-x/src/app.php in PhpStorm\n"),
            "{}",
            stdout(&output)
        );
    }

    #[test]
    fn first_detected_opens_in_the_first_detected_editor_in_list_order() {
        let sandbox = Sandbox::new();
        let (_serve, apps, _repo) = shop_with_session(&sandbox, &[SUBLIME, ZED]);

        assert_success(&sandbox.dailies(&["edit", "shop/feat-x"]));

        assert_eq!(opened(&apps)[1], ZED);
    }

    #[test]
    fn edit_opens_a_stopped_session() {
        let sandbox = Sandbox::new();
        let (_serve, apps, _repo) = shop_with_session(&sandbox, &[ZED]);
        assert_success(&sandbox.dailies(&["session", "stop", "shop/feat-x"]));

        assert_success(&sandbox.dailies(&["edit", "shop/feat-x"]));

        assert_eq!(opened(&apps)[2], canonical(&worktree(&sandbox)));
    }

    #[test]
    fn edit_opens_a_single_sessions_main_checkout() {
        let sandbox = Sandbox::new();
        let (_serve, apps, repo) = shop_with_session(&sandbox, &[ZED]);
        let agent = sandbox.path().join("bin/fake-agent");
        fs::create_dir_all(agent.parent().unwrap()).unwrap();
        fs::write(&agent, "#!/bin/sh\nexec sleep 600\n").unwrap();
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o755)).unwrap();
        assert_success(&sandbox.dailies(&["agent", "add", "Fake", "--", agent.to_str().unwrap()]));
        let created =
            sandbox.dailies(&["session", "create", "shop", "--single", "--agent", "fake"]);
        assert_success(&created);
        let single = sandbox
            .dailies(&["session", "list"])
            .stdout
            .split(|byte| *byte == b'\n')
            .map(|line| String::from_utf8_lossy(line).into_owned())
            .find_map(|line| {
                line.split_whitespace()
                    .find(|word| word.starts_with("shop/") && *word != "shop/feat-x")
                    .map(str::to_owned)
            })
            .expect("no single session listed");

        let output = sandbox.dailies(&["edit", &single, "src/app.php"]);

        assert_success(&output);
        assert_eq!(
            opened(&apps),
            [
                "-b",
                ZED,
                &canonical(&repo),
                &canonical(&repo.join("src/app.php"))
            ]
        );
    }

    #[test]
    fn a_chosen_editor_that_is_not_installed_fails_and_opens_nothing() {
        let sandbox = Sandbox::new();
        let (_serve, apps, _repo) = shop_with_session(&sandbox, &[ZED]);
        assert_success(&sandbox.dailies(&["settings", "editor", "sublime"]));

        let output = sandbox.dailies(&["edit", "shop/feat-x"]);

        assert!(!output.status.success());
        let message = stderr(&output);
        assert!(
            message.contains("Sublime Text isn't installed"),
            "{message}"
        );
        assert!(message.contains("`dailies settings editor`"), "{message}");
        assert_eq!(apps.opened(), None, "fell back to another editor");
    }

    #[test]
    fn a_chosen_editor_opens_when_detection_itself_fails() {
        let sandbox = Sandbox::new();
        let (_serve, apps, _repo) = shop_with_session(&sandbox, &[ZED]);
        assert_success(&sandbox.dailies(&["settings", "editor", "zed"]));
        apps.break_detection();

        let output = sandbox.dailies(&["edit", "shop/feat-x"]);

        // Detection can miss an app; `open -b` itself says when the app isn't there.
        assert_success(&output);
        assert_eq!(opened(&apps)[1], ZED);
    }

    #[test]
    fn first_detected_with_no_editor_detected_fails_and_opens_nothing() {
        let sandbox = Sandbox::new();
        let (_serve, apps, _repo) = shop_with_session(&sandbox, &[]);

        let output = sandbox.dailies(&["edit", "shop/feat-x"]);

        assert!(!output.status.success());
        let message = stderr(&output);
        assert!(message.contains("no editor found"), "{message}");
        assert!(
            message.contains("Visual Studio Code, Cursor, PhpStorm, Zed or Sublime Text"),
            "{message}"
        );
        assert!(message.contains("`dailies settings editor`"), "{message}");
        assert_eq!(apps.opened(), None);
    }

    #[test]
    fn edit_refuses_paths_that_leave_the_checkout_or_do_not_exist() {
        let sandbox = Sandbox::new();
        let (_serve, apps, _repo) = shop_with_session(&sandbox, &[ZED]);
        let outside = sandbox.path().join("outside.txt");
        fs::write(&outside, "secret\n").unwrap();
        symlink(&outside, worktree(&sandbox).join("leak.txt")).unwrap();
        symlink(sandbox.path(), worktree(&sandbox).join("up")).unwrap();

        for (path, refusal) in [
            ("../x", "goes up with `..`"),
            ("/etc/hosts", "is an absolute path"),
            ("missing.php", "doesn't exist"),
            ("src/app.php/x", "doesn't exist"),
            ("leak.txt", "leads out of the checkout"),
            ("up/outside.txt", "leads out of the checkout"),
        ] {
            let output = sandbox.dailies(&["edit", "shop/feat-x", path]);

            assert!(!output.status.success(), "{path} was opened");
            assert!(
                stderr(&output).contains(refusal),
                "{path}: {}",
                stderr(&output)
            );
        }
        assert_eq!(apps.opened(), None, "an editor was opened");
    }

    #[test]
    fn edit_refuses_a_session_whose_worktree_is_gone() {
        let sandbox = Sandbox::new();
        let (_serve, apps, _repo) = shop_with_session(&sandbox, &[ZED]);
        fs::remove_dir_all(worktree(&sandbox)).unwrap();

        let output = sandbox.dailies(&["edit", "shop/feat-x"]);

        assert!(!output.status.success());
        assert!(stderr(&output).contains("is gone"), "{}", stderr(&output));
        assert_eq!(apps.opened(), None);
    }

    #[test]
    fn edit_refuses_an_unknown_session_or_project() {
        let sandbox = Sandbox::new();
        let (_serve, apps, _repo) = shop_with_session(&sandbox, &[ZED]);

        let session = sandbox.dailies(&["edit", "shop/nope"]);
        let project = sandbox.dailies(&["edit", "nope"]);

        assert!(
            stderr(&session).contains("there is no session shop/nope"),
            "{}",
            stderr(&session)
        );
        assert!(
            stderr(&project).contains("there is no project nope"),
            "{}",
            stderr(&project)
        );
        assert_eq!(apps.opened(), None);
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};

    use super::support::{self, FakeDesktop, Sandbox, Serve, assert_success, stderr, stdout};

    /// A host with the desktop `desktop`, and the project `shop` with the worktree session
    /// `shop/feat-x`, whose agent changed `src/app.php`. Returns the host and the session's
    /// worktree.
    fn shop_with_session(sandbox: &Sandbox, desktop: &FakeDesktop) -> (Serve, PathBuf) {
        let serve = desktop.serve(sandbox, |_| {});
        let repo = sandbox.repo("shop");
        support::write(&repo, "src/app.php", "<?php\n");
        support::commit_all(&repo);
        assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
        assert_success(&sandbox.dailies(&["session", "create", "shop", "feat-x"]));
        let worktree = sandbox
            .home()
            .join("worktrees/shop/feat-x")
            .canonicalize()
            .unwrap();
        support::write(&worktree, "src/app.php", "<?php\necho 'changed';\n");
        (serve, worktree)
    }

    /// What `gio` was called with, its paths made canonical.
    fn launched(desktop: &FakeDesktop) -> Vec<String> {
        desktop
            .launched()
            .expect("gio was never called")
            .into_iter()
            .map(|argument| match Path::new(&argument).canonicalize() {
                Ok(path) if argument.starts_with('/') => path.display().to_string(),
                _ => argument,
            })
            .collect()
    }

    fn canonical(path: &Path) -> String {
        path.canonicalize().unwrap().display().to_string()
    }

    #[test]
    fn edit_starts_the_chosen_editor_with_the_checkout_and_then_the_changed_file() {
        let sandbox = Sandbox::new();
        let desktop = FakeDesktop::new(&sandbox);
        desktop.install("code.desktop");
        let phpstorm = desktop.install_for_user("jetbrains-phpstorm.desktop", "");
        let (_serve, worktree) = shop_with_session(&sandbox, &desktop);
        assert_success(&sandbox.dailies(&["settings", "editor", "phpstorm"]));

        let output = sandbox.dailies(&["edit", "shop/feat-x", "src/app.php"]);

        assert_success(&output);
        assert_eq!(
            launched(&desktop),
            [
                "launch",
                &canonical(&phpstorm),
                &canonical(&worktree),
                &canonical(&worktree.join("src/app.php")),
            ]
        );
        assert!(
            stdout(&output).ends_with("worktrees/shop/feat-x/src/app.php in PhpStorm\n"),
            "{}",
            stdout(&output)
        );
    }

    #[test]
    fn first_detected_starts_the_first_detected_editor_in_list_order() {
        let sandbox = Sandbox::new();
        let desktop = FakeDesktop::new(&sandbox);
        desktop.install("sublime_text.desktop");
        let zed = desktop.install("dev.zed.Zed.desktop");
        let (_serve, worktree) = shop_with_session(&sandbox, &desktop);

        let output = sandbox.dailies(&["edit", "shop/feat-x"]);

        assert_success(&output);
        assert_eq!(
            launched(&desktop),
            ["launch", &canonical(&zed), &canonical(&worktree)]
        );
        assert!(
            stdout(&output).ends_with(" in Zed\n"),
            "{}",
            stdout(&output)
        );
    }

    #[test]
    fn a_chosen_editor_that_is_not_installed_fails_and_opens_nothing() {
        let sandbox = Sandbox::new();
        let desktop = FakeDesktop::new(&sandbox);
        desktop.install("dev.zed.Zed.desktop");
        let (_serve, _worktree) = shop_with_session(&sandbox, &desktop);
        assert_success(&sandbox.dailies(&["settings", "editor", "sublime"]));

        let output = sandbox.dailies(&["edit", "shop/feat-x"]);

        assert!(!output.status.success());
        let message = stderr(&output);
        assert!(
            message.contains("Sublime Text isn't installed"),
            "{message}"
        );
        assert_eq!(desktop.launched(), None, "fell back to another editor");
    }
}
