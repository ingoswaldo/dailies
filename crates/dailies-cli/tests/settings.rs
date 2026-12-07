//! `dailies settings` (EN-7, RV-3): the browser and the editor, shown and changed. Which
//! known apps are detected comes from macOS's `LaunchServices`, or from the Linux desktop's
//! installed applications.

mod support;

use support::{Sandbox, assert_success, stderr, stdout};

/// The line of `output` that starts with `start`, its columns' spacing squeezed to one.
fn line_starting(output: &str, start: &str) -> String {
    let line = output
        .lines()
        .find(|line| line.trim_start_matches(['*', ' ']).starts_with(start))
        .unwrap_or_else(|| panic!("no line starting with {start} in:\n{output}"));
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn settings_port_changes_the_session_url_port_from_the_next_start() {
    let sandbox = Sandbox::new();
    let mut serve = sandbox.serve();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();

    let changed = sandbox.dailies(&["settings", "port", &port.to_string()]);

    assert_success(&changed);
    assert!(
        stdout(&changed).starts_with(&format!("Session URL port: {port} (from the next start")),
        "{}",
        stdout(&changed)
    );
    let shown = sandbox.dailies(&["settings", "port"]);
    assert_success(&shown);
    assert_eq!(stdout(&shown), stdout(&changed));
    serve.stop();
}

#[test]
fn settings_resolver_port_changes_the_port_the_clean_urls_resolver_answers_on() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();
    let port = std::net::UdpSocket::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();

    let changed = sandbox.dailies(&["settings", "resolver-port", &port.to_string()]);
    let shown = sandbox.dailies(&["settings", "resolver-port"]);

    assert_success(&changed);
    assert_eq!(stdout(&changed), format!("Resolver port: {port}\n"));
    assert_eq!(stdout(&shown), stdout(&changed));
}

#[test]
fn settings_port_refuses_a_port_only_an_admin_can_listen_on() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();

    let refused = sandbox.dailies(&["settings", "port", "443"]);

    assert!(!refused.status.success());
    assert!(stderr(&refused).contains("1024"), "{}", stderr(&refused));
}

#[test]
fn settings_clean_urls_shows_them_and_refuses_to_change_them_pointing_to_the_app() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();

    let shown = sandbox.dailies(&["settings", "clean-urls"]);
    let refused = sandbox.dailies(&["settings", "clean-urls", "on"]);

    assert_success(&shown);
    assert_eq!(stdout(&shown), "Clean URLs: Off\n");
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("Dailies app: Settings › Domains & HTTPS"),
        "{}",
        stderr(&refused)
    );
}

#[cfg(target_os = "macos")]
mod macos {
    use super::line_starting;
    use super::support::{FakeApps, Sandbox, assert_success, stderr, stdout};

    const CHROME: &str = "com.google.Chrome";
    const SAFARI: &str = "com.apple.Safari";
    const PHPSTORM: &str = "com.jetbrains.PhpStorm";
    const ZED: &str = "dev.zed.Zed";

    #[test]
    fn settings_shows_the_defaults_and_the_editor_first_detected_opens_in() {
        let sandbox = Sandbox::new();
        let apps = FakeApps::new(&sandbox, &[ZED, PHPSTORM]);
        let _serve = apps.serve(&sandbox, |_| {});

        let output = sandbox.dailies(&["settings"]);

        assert_success(&output);
        let text = stdout(&output);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[..2],
            [
                "Browser: System default",
                "Editor: First detected (PhpStorm)"
            ]
        );
        // `serve` here runs with `--proxy-port 0`, so the proxy isn't on the stored port.
        assert!(
            lines[2]
                .starts_with("Session URL port: 7443 (from the next start; the proxy listens on "),
            "{text}"
        );
        assert_eq!(lines[3..], ["Clean URLs: Off", "Resolver port: 7053"]);
    }

    #[test]
    fn settings_says_when_first_detected_finds_no_editor() {
        let sandbox = Sandbox::new();
        let apps = FakeApps::new(&sandbox, &[]);
        let _serve = apps.serve(&sandbox, |_| {});

        let output = sandbox.dailies(&["settings"]);

        assert_success(&output);
        assert!(
            stdout(&output).contains("Editor: First detected (no editor found)"),
            "{}",
            stdout(&output)
        );
    }

    #[test]
    fn settings_browser_lists_the_known_browsers_in_order_with_what_is_detected() {
        let sandbox = Sandbox::new();
        let apps = FakeApps::new(&sandbox, &[CHROME, SAFARI]);
        let _serve = apps.serve(&sandbox, |_| {});

        let output = sandbox.dailies(&["settings", "browser"]);

        assert_success(&output);
        let text = stdout(&output);
        let names: Vec<&str> = [
            "Google Chrome",
            "Firefox",
            "Safari",
            "Arc",
            "Brave",
            "Microsoft Edge",
        ]
        .into_iter()
        .filter(|name| text.contains(name))
        .collect();
        assert_eq!(names.len(), 6, "{text}");
        let order: Vec<usize> = names.iter().map(|name| text.find(name).unwrap()).collect();
        assert!(order.is_sorted(), "{text}");
        assert!(text.starts_with("Browser: System default\n"), "{text}");
        assert_eq!(
            line_starting(&text, "Google Chrome"),
            "Google Chrome chrome Detected"
        );
        assert_eq!(line_starting(&text, "Firefox"), "Firefox firefox Not found");
        assert_eq!(
            line_starting(&text, "Safari"),
            "Safari safari Detected needs clean URLs"
        );
        assert!(!text.contains('*'), "a browser is marked chosen:\n{text}");
    }

    #[test]
    fn choosing_a_browser_prints_it_marks_it_and_shows_in_settings() {
        let sandbox = Sandbox::new();
        let apps = FakeApps::new(&sandbox, &[CHROME]);
        let _serve = apps.serve(&sandbox, |_| {});

        let chose = sandbox.dailies(&["settings", "browser", "firefox"]);
        let listed = sandbox.dailies(&["settings", "browser"]);
        let settings = sandbox.dailies(&["settings"]);

        assert_success(&chose);
        assert_eq!(stdout(&chose), "Browser: Firefox\n");
        // Not installed, but chosen all the same: detection can miss an app.
        assert_eq!(
            line_starting(&stdout(&listed), "Firefox"),
            "* Firefox firefox Not found"
        );
        assert!(
            stdout(&settings).contains("Browser: Firefox\n"),
            "{}",
            stdout(&settings)
        );
    }

    #[test]
    fn choosing_safari_says_it_needs_clean_urls() {
        let sandbox = Sandbox::new();
        let apps = FakeApps::new(&sandbox, &[SAFARI]);
        let _serve = apps.serve(&sandbox, |_| {});

        let output = sandbox.dailies(&["settings", "browser", "safari"]);

        assert_success(&output);
        assert_eq!(stdout(&output), "Browser: Safari\n");
        assert!(
            stderr(&output).contains("clean URLs"),
            "{}",
            stderr(&output)
        );
    }

    #[test]
    fn choosing_an_editor_and_going_back_to_the_defaults() {
        let sandbox = Sandbox::new();
        let apps = FakeApps::new(&sandbox, &[ZED]);
        let _serve = apps.serve(&sandbox, |_| {});
        assert_success(&sandbox.dailies(&["settings", "browser", "arc"]));

        let chose = sandbox.dailies(&["settings", "editor", "phpstorm"]);
        let chosen = stdout(&sandbox.dailies(&["settings"]));
        let browser_back = sandbox.dailies(&["settings", "browser", "--default"]);
        let editor_back = sandbox.dailies(&["settings", "editor", "--default"]);
        let defaults = stdout(&sandbox.dailies(&["settings"]));

        assert_eq!(stdout(&chose), "Editor: PhpStorm\n");
        assert!(
            chosen.starts_with("Browser: Arc\nEditor: PhpStorm\nSession URL port: "),
            "{chosen}"
        );
        assert_eq!(stdout(&browser_back), "Browser: System default\n");
        assert_eq!(stdout(&editor_back), "Editor: First detected (Zed)\n");
        assert!(
            defaults.starts_with("Browser: System default\nEditor: First detected (Zed)\n"),
            "{defaults}"
        );
    }

    #[test]
    fn settings_editor_lists_the_editors_and_what_first_detected_opens_in() {
        let sandbox = Sandbox::new();
        let apps = FakeApps::new(&sandbox, &[ZED]);
        let _serve = apps.serve(&sandbox, |_| {});

        let first_detected = stdout(&sandbox.dailies(&["settings", "editor"]));
        // Detection runs on every list: an editor installed since shows up.
        apps.install(&[ZED, PHPSTORM]);
        let after_install = stdout(&sandbox.dailies(&["settings", "editor"]));

        assert!(
            first_detected.starts_with("Editor: First detected (Zed)\n"),
            "{first_detected}"
        );
        assert_eq!(
            line_starting(&first_detected, "Visual Studio Code"),
            "Visual Studio Code vscode Not found"
        );
        assert_eq!(line_starting(&first_detected, "Zed"), "Zed zed Detected");
        assert!(
            after_install.starts_with("Editor: First detected (PhpStorm)\n"),
            "{after_install}"
        );
    }

    #[test]
    fn an_unknown_key_is_refused_and_changes_nothing() {
        let sandbox = Sandbox::new();
        let apps = FakeApps::new(&sandbox, &[]);
        let _serve = apps.serve(&sandbox, |_| {});
        assert_success(&sandbox.dailies(&["settings", "editor", "zed"]));

        let output = sandbox.dailies(&["settings", "editor", "vim"]);

        assert!(!output.status.success());
        assert!(
            stderr(&output).contains("there is no editor `vim`"),
            "{}",
            stderr(&output)
        );
        assert!(
            stdout(&sandbox.dailies(&["settings"])).contains("Editor: Zed\n"),
            "the editor changed"
        );
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::line_starting;
    use super::support::{FakeDesktop, Sandbox, assert_success, stdout};

    #[test]
    fn settings_lists_exactly_the_known_apps_the_desktop_files_name() {
        let sandbox = Sandbox::new();
        let desktop = FakeDesktop::new(&sandbox);
        desktop.install("google-chrome.desktop");
        // Ubuntu's Firefox snap, and an app Dailies doesn't know.
        desktop.install("firefox_firefox.desktop");
        desktop.install("org.gnome.Nautilus.desktop");
        desktop.install_for_user("code.desktop", "");
        let _serve = desktop.serve(&sandbox, |_| {});

        let browsers = stdout(&sandbox.dailies(&["settings", "browser"]));
        let editors = stdout(&sandbox.dailies(&["settings", "editor"]));

        assert_eq!(
            line_starting(&browsers, "Google Chrome"),
            "Google Chrome chrome Detected"
        );
        assert_eq!(
            line_starting(&browsers, "Firefox"),
            "Firefox firefox Detected"
        );
        assert_eq!(
            line_starting(&browsers, "Brave Browser"),
            "Brave Browser brave Not found"
        );
        assert_eq!(
            line_starting(&browsers, "Microsoft Edge"),
            "Microsoft Edge edge Not found"
        );
        // macOS apps aren't listed on Linux.
        assert!(!browsers.contains("Safari"), "{browsers}");
        assert!(!browsers.contains("Arc"), "{browsers}");
        assert!(
            editors.starts_with("Editor: First detected (Visual Studio Code)\n"),
            "{editors}"
        );
        assert_eq!(
            line_starting(&editors, "Visual Studio Code"),
            "Visual Studio Code vscode Detected"
        );
        for name in ["Cursor", "PhpStorm", "Zed", "Sublime Text"] {
            assert!(
                line_starting(&editors, name).ends_with("Not found"),
                "{editors}"
            );
        }
    }

    #[test]
    fn detection_asks_the_desktop_every_time() {
        let sandbox = Sandbox::new();
        let desktop = FakeDesktop::new(&sandbox);
        let _serve = desktop.serve(&sandbox, |_| {});
        let before = stdout(&sandbox.dailies(&["settings"]));

        desktop.install("dev.zed.Zed.desktop");
        let after = stdout(&sandbox.dailies(&["settings"]));

        assert!(
            before.contains("Editor: First detected (no editor found)\n"),
            "{before}"
        );
        assert!(after.contains("Editor: First detected (Zed)\n"), "{after}");
    }

    #[test]
    fn a_hidden_desktop_file_of_the_users_hides_the_systems_app() {
        let sandbox = Sandbox::new();
        let desktop = FakeDesktop::new(&sandbox);
        desktop.install("google-chrome.desktop");
        desktop.install_for_user("google-chrome.desktop", "Hidden=true\n");
        let _serve = desktop.serve(&sandbox, |_| {});

        let output = sandbox.dailies(&["settings", "browser"]);

        assert_success(&output);
        assert_eq!(
            line_starting(&stdout(&output), "Google Chrome"),
            "Google Chrome chrome Not found"
        );
    }
}
