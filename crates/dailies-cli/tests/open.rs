//! `dailies open` (EN-7): a session's URL in the browser. A chosen browser opens by its
//! bundle identifier on macOS and through its desktop file on Linux.

mod support;

use support::{Sandbox, assert_success, recording_browser, stderr, stdout};

#[test]
fn open_opens_the_session_url_in_the_browser() {
    let sandbox = Sandbox::new();
    let repo = support::php_fixture(&sandbox);
    let (browser, opened) = recording_browser(&sandbox);
    let _serve = sandbox.serve_with(|command| {
        command.env("BROWSER", &browser);
    });
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "fixture", "feat-x"]));

    let output = sandbox.dailies(&["open", "fixture/feat-x"]);

    assert_success(&output);
    let url = support::wait_for_file(&opened);
    assert!(
        url.strip_prefix("https://feat-x.fixture.localhost:")
            .is_some_and(|port| port.parse::<u16>().is_ok()),
        "{url}"
    );
    assert!(stdout(&output).contains(&url), "{}", stdout(&output));
    // The URL the browser got serves the session's page.
    assert_eq!(stdout(&sandbox.curl(&url)), "Hello from feat-x");
}

#[test]
fn open_refuses_a_session_without_a_session_url() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("no-url");
    let (browser, opened) = recording_browser(&sandbox);
    let _serve = sandbox.serve_with(|command| {
        command.env("BROWSER", &browser);
    });
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "no-url", "feat-x"]));

    let output = sandbox.dailies(&["open", "no-url/feat-x"]);

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("no-url/feat-x has no session URL"),
        "{}",
        stderr(&output)
    );
    assert!(!opened.exists(), "the browser was opened");
}

#[test]
fn open_refuses_a_session_that_is_not_running() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("halfway");
    support::write(&repo, ".dailies.toml", "[processes]\nweb = \"exit 3\"\n");
    support::commit_all(&repo);
    let (browser, opened) = recording_browser(&sandbox);
    let _serve = sandbox.serve_with(|command| {
        command.env("BROWSER", &browser);
    });
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    // Its setup fails once web exits, after its route was recorded.
    assert!(
        !sandbox
            .dailies(&["session", "create", "halfway", "feat-x"])
            .status
            .success()
    );

    let output = sandbox.dailies(&["open", "halfway/feat-x"]);

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("halfway/feat-x isn't running"),
        "{}",
        stderr(&output)
    );
    assert!(!opened.exists(), "the browser was opened");
}

#[test]
fn open_with_a_project_opens_its_main_checkout_url_in_the_browser() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("shop");
    let (browser, opened) = recording_browser(&sandbox);
    let _serve = sandbox.serve_with(|command| {
        command.env("BROWSER", &browser);
    });
    assert_success(&sandbox.dailies(&[
        "project",
        "add",
        repo.to_str().unwrap(),
        "--url",
        "http://shop.test:8080",
    ]));

    let output = sandbox.dailies(&["open", "shop"]);

    assert_success(&output);
    assert_eq!(support::wait_for_file(&opened), "http://shop.test:8080");
    assert!(
        stdout(&output).contains("Opened http://shop.test:8080"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn open_with_a_project_without_a_main_checkout_url_fails_and_says_how_to_set_one() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("shop");
    let (browser, opened) = recording_browser(&sandbox);
    let _serve = sandbox.serve_with(|command| {
        command.env("BROWSER", &browser);
    });
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));

    let output = sandbox.dailies(&["open", "shop"]);

    assert!(!output.status.success());
    let message = stderr(&output);
    assert!(
        message.contains("shop has no main checkout URL"),
        "{message}"
    );
    assert!(
        message.contains("`dailies project url shop <url>`"),
        "{message}"
    );
    assert!(!opened.exists(), "the browser was opened");
}

#[cfg(target_os = "macos")]
mod macos {
    use super::support::{self, FakeApps, Sandbox, assert_success, recording_browser, stderr};

    #[test]
    fn open_opens_a_chosen_browser_by_its_bundle_identifier_and_ignores_browser() {
        let sandbox = Sandbox::new();
        let repo = support::php_fixture(&sandbox);
        let (browser, opened_by_browser) = recording_browser(&sandbox);
        let apps = FakeApps::new(&sandbox, &["com.google.Chrome"]);
        let _serve = apps.serve(&sandbox, |command| {
            command.env("BROWSER", &browser);
        });
        assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
        // A slug of its own: session ports come from the project and slug, and other tests'
        // hosts run fixture/feat-x at the same time.
        assert_success(&sandbox.dailies(&["session", "create", "fixture", "chrome-x"]));
        assert_success(&sandbox.dailies(&["settings", "browser", "chrome"]));

        let output = sandbox.dailies(&["open", "fixture/chrome-x"]);

        assert_success(&output);
        let opened = apps.opened().expect("open was never called");
        assert_eq!(opened[..2], ["-b", "com.google.Chrome"], "{opened:?}");
        assert!(
            opened[2].starts_with("https://chrome-x.fixture.localhost:"),
            "{opened:?}"
        );
        assert_eq!(opened.len(), 3, "{opened:?}");
        assert!(!opened_by_browser.exists(), "$BROWSER was used");
    }

    #[test]
    fn open_with_a_chosen_browser_that_is_not_installed_fails_and_opens_nothing() {
        let sandbox = Sandbox::new();
        let repo = support::php_fixture(&sandbox);
        let (browser, opened_by_browser) = recording_browser(&sandbox);
        let apps = FakeApps::new(&sandbox, &["com.google.Chrome"]);
        let _serve = apps.serve(&sandbox, |command| {
            command.env("BROWSER", &browser);
        });
        assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
        // A slug of its own: session ports come from the project and slug, and other tests'
        // hosts run fixture/feat-x at the same time.
        assert_success(&sandbox.dailies(&["session", "create", "fixture", "firefox-x"]));
        assert_success(&sandbox.dailies(&["settings", "browser", "firefox"]));

        let output = sandbox.dailies(&["open", "fixture/firefox-x"]);

        assert!(!output.status.success());
        let message = stderr(&output);
        assert!(message.contains("Firefox isn't installed"), "{message}");
        assert!(message.contains("`dailies settings browser`"), "{message}");
        assert_eq!(apps.opened(), None, "an app was opened");
        assert!(!opened_by_browser.exists(), "fell back to $BROWSER");
    }
}

#[cfg(target_os = "linux")]
#[allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]
mod linux {
    use super::support::{FakeDesktop, Sandbox, assert_success, recording_browser, stderr};

    const URL: &str = "http://shop.test:8080";

    /// Adds the project `shop`, whose main checkout URL is [`URL`].
    fn shop(sandbox: &Sandbox) {
        let repo = sandbox.repo("shop");
        assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap(), "--url", URL]));
    }

    #[test]
    fn open_starts_a_chosen_browser_through_its_desktop_file_and_ignores_browser() {
        let sandbox = Sandbox::new();
        let desktop = FakeDesktop::new(&sandbox);
        desktop.install("google-chrome.desktop");
        let firefox = desktop.install("firefox.desktop");
        let (browser, opened_by_browser) = recording_browser(&sandbox);
        let _serve = desktop.serve(&sandbox, |command| {
            command.env("BROWSER", &browser);
        });
        shop(&sandbox);
        assert_success(&sandbox.dailies(&["settings", "browser", "firefox"]));

        let output = sandbox.dailies(&["open", "shop"]);

        assert_success(&output);
        assert_eq!(
            desktop.launched().expect("gio was never called"),
            ["launch", firefox.to_str().unwrap(), URL]
        );
        assert!(!opened_by_browser.exists(), "$BROWSER was used");
        assert_eq!(desktop.xdg_opened(), None, "xdg-open was used");
    }

    #[test]
    fn open_without_a_chosen_browser_uses_browser() {
        let sandbox = Sandbox::new();
        let desktop = FakeDesktop::new(&sandbox);
        desktop.install("firefox.desktop");
        let (browser, opened_by_browser) = recording_browser(&sandbox);
        let _serve = desktop.serve(&sandbox, |command| {
            command.env("BROWSER", &browser);
        });
        shop(&sandbox);

        let output = sandbox.dailies(&["open", "shop"]);

        assert_success(&output);
        assert_eq!(super::support::wait_for_file(&opened_by_browser), URL);
        assert_eq!(desktop.launched(), None, "a desktop file was launched");
        assert_eq!(desktop.xdg_opened(), None, "xdg-open was used");
    }

    #[test]
    fn open_without_a_chosen_browser_or_browser_uses_xdg_open() {
        let sandbox = Sandbox::new();
        let desktop = FakeDesktop::new(&sandbox);
        desktop.install("firefox.desktop");
        let _serve = desktop.serve(&sandbox, |_| {});
        shop(&sandbox);

        let output = sandbox.dailies(&["open", "shop"]);

        assert_success(&output);
        assert_eq!(
            desktop.xdg_opened().expect("xdg-open was never called"),
            [URL]
        );
        assert_eq!(desktop.launched(), None, "a desktop file was launched");
    }

    #[test]
    fn open_with_a_chosen_browser_that_is_not_installed_fails_and_opens_nothing() {
        let sandbox = Sandbox::new();
        let desktop = FakeDesktop::new(&sandbox);
        desktop.install("firefox.desktop");
        let (browser, opened_by_browser) = recording_browser(&sandbox);
        let _serve = desktop.serve(&sandbox, |command| {
            command.env("BROWSER", &browser);
        });
        shop(&sandbox);
        assert_success(&sandbox.dailies(&["settings", "browser", "brave"]));

        let output = sandbox.dailies(&["open", "shop"]);

        assert!(!output.status.success());
        let message = stderr(&output);
        assert!(
            message.contains("Brave Browser isn't installed"),
            "{message}"
        );
        assert_eq!(desktop.launched(), None, "an app was opened");
        assert_eq!(desktop.xdg_opened(), None, "fell back to xdg-open");
        assert!(!opened_by_browser.exists(), "fell back to $BROWSER");
    }
}
