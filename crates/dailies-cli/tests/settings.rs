//! `dailies settings` (EN-7, RV-3): the browser and the editor, shown and changed.

mod support;

use support::{FakeApps, Sandbox, assert_success, stderr, stdout};

const CHROME: &str = "com.google.Chrome";
const SAFARI: &str = "com.apple.Safari";
const PHPSTORM: &str = "com.jetbrains.PhpStorm";
const ZED: &str = "dev.zed.Zed";

/// The line of `output` that starts with `start`, its columns' spacing squeezed to one.
fn line_starting(output: &str, start: &str) -> String {
    let line = output
        .lines()
        .find(|line| line.trim_start_matches(['*', ' ']).starts_with(start))
        .unwrap_or_else(|| panic!("no line starting with {start} in:\n{output}"));
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn settings_shows_the_defaults_and_the_editor_first_detected_opens_in() {
    let sandbox = Sandbox::new();
    let apps = FakeApps::new(&sandbox, &[ZED, PHPSTORM]);
    let _serve = apps.serve(&sandbox, |_| {});

    let output = sandbox.dailies(&["settings"]);

    assert_success(&output);
    assert_eq!(
        stdout(&output),
        "Browser: System default\nEditor: First detected (PhpStorm)\n"
    );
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
    assert_eq!(chosen, "Browser: Arc\nEditor: PhpStorm\n");
    assert_eq!(stdout(&browser_back), "Browser: System default\n");
    assert_eq!(stdout(&editor_back), "Editor: First detected (Zed)\n");
    assert_eq!(
        defaults,
        "Browser: System default\nEditor: First detected (Zed)\n"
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
