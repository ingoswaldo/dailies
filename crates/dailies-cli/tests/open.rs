//! `dailies open` (EN-7): a session's URL in the browser.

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
        stderr(&output).contains("halfway/feat-x isn't running (failed)"),
        "{}",
        stderr(&output)
    );
    assert!(!opened.exists(), "the browser was opened");
}
