//! Settings against a fake core, with settings view models built by hand: the browsers and
//! editors it lists, what choosing one sends the core, the session URLs and their port, why
//! clean URLs aren't available, and trusting the certificate authority.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;

use dailies_core::view_models::{TrustOutcome, TrustStoreView};

use dailies_linux_model::{Dialog, HostModel, KnownAppPicker, Setting, Settings};

use crate::fake::{FakeCore, invalid, project, settings_of, trusted_in_nss};

/// A model running on a core with the project `shop`.
async fn running() -> (Rc<FakeCore>, HostModel) {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    (core, model)
}

/// Opens Settings, and returns it once it has read the core.
async fn open(model: &HostModel) -> Settings {
    model.open_settings().await;
    assert_eq!(model.dialog(), Dialog::Settings);
    model.settings().expect("Settings is open")
}

/// What `picker` offers, with the selected option marked.
fn offered(picker: &KnownAppPicker) -> Vec<String> {
    picker
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            let mark = if index == picker.selected { "* " } else { "" };
            format!("{mark}{}", option.title)
        })
        .collect()
}

#[glib::async_test]
async fn settings_lists_system_default_then_each_detected_browser() {
    let (_core, model) = running().await;

    let settings = open(&model).await;

    let apps = settings.known_apps().expect("the settings were read");
    assert_eq!(apps.browser.label, "Open sessions in");
    assert_eq!(
        offered(&apps.browser),
        ["* System default", "Google Chrome", "Firefox"]
    );
}

#[glib::async_test]
async fn settings_lists_first_detected_with_its_editor_then_each_detected_editor() {
    let (_core, model) = running().await;

    let settings = open(&model).await;

    let apps = settings.known_apps().expect("the settings were read");
    assert_eq!(apps.editor.label, "Open files in");
    assert_eq!(
        offered(&apps.editor),
        [
            "* First detected (Visual Studio Code)",
            "Visual Studio Code",
            "Zed"
        ]
    );
}

#[glib::async_test]
async fn first_detected_says_when_no_editor_is_found() {
    let (core, model) = running().await;
    core.detect_editors(&[]);

    let settings = open(&model).await;

    let apps = settings.known_apps().expect("the settings were read");
    assert_eq!(
        offered(&apps.editor),
        ["* First detected \u{2014} none found"]
    );
}

#[glib::async_test]
async fn a_chosen_app_no_longer_detected_stays_selected_and_says_so() {
    let (core, model) = running().await;
    core.settings.replace(settings_of(
        Some(("edge", "Microsoft Edge")),
        Some(("phpstorm", "PhpStorm")),
    ));

    let settings = open(&model).await;

    let apps = settings.known_apps().expect("the settings were read");
    assert_eq!(
        offered(&apps.browser),
        [
            "System default",
            "Google Chrome",
            "Firefox",
            "* Microsoft Edge \u{2014} not found",
        ]
    );
    assert_eq!(
        offered(&apps.editor),
        [
            "First detected (Visual Studio Code)",
            "Visual Studio Code",
            "* PhpStorm \u{2014} not found",
            "Zed",
        ]
    );
}

#[glib::async_test]
async fn choosing_a_browser_saves_it_and_selects_it() {
    let (core, model) = running().await;
    let settings = open(&model).await;

    settings.choose(Setting::Browser, 2).await;

    assert_eq!(*core.calls.borrow(), ["set-browser firefox"]);
    let apps = settings.known_apps().expect("the settings were read");
    assert_eq!(
        offered(&apps.browser),
        ["System default", "Google Chrome", "* Firefox"]
    );
}

#[glib::async_test]
async fn choosing_the_default_editor_saves_first_detected() {
    let (core, model) = running().await;
    core.settings
        .replace(settings_of(None, Some(("zed", "Zed"))));
    let settings = open(&model).await;

    settings.choose(Setting::Editor, 0).await;

    assert_eq!(*core.calls.borrow(), ["set-editor default"]);
    let apps = settings.known_apps().expect("the settings were read");
    assert_eq!(apps.editor.selected, 0);
}

#[glib::async_test]
async fn choosing_what_is_selected_already_sends_nothing() {
    let (core, model) = running().await;
    let settings = open(&model).await;

    settings.choose(Setting::Browser, 0).await;

    assert!(core.calls.borrow().is_empty());
}

#[glib::async_test]
async fn a_refused_choice_shows_why_under_its_picker_and_keeps_the_setting() {
    let (core, model) = running().await;
    let settings = open(&model).await;
    core.setting_refusal
        .replace(Some(invalid("the store couldn't be written")));

    settings.choose(Setting::Browser, 1).await;

    let apps = settings.known_apps().expect("the settings were read");
    assert_eq!(apps.browser.selected, 0);
    assert_eq!(
        apps.browser.problem.as_deref(),
        Some("the store couldn't be written")
    );
    assert_eq!(apps.editor.problem, None);

    core.setting_refusal.replace(None);
    settings.choose(Setting::Browser, 1).await;

    let apps = settings.known_apps().expect("the settings were read");
    assert_eq!(apps.browser.selected, 1);
    assert_eq!(apps.browser.problem, None);
}

#[glib::async_test]
async fn settings_says_why_the_core_could_not_read_them() {
    let (core, model) = running().await;
    core.settings_problem
        .replace(Some(invalid("the store is locked")));

    let settings = open(&model).await;

    assert_eq!(settings.known_apps(), None);
    assert_eq!(settings.problem().as_deref(), Some("the store is locked"));
}

#[glib::async_test]
async fn closing_settings_closes_its_dialog() {
    let (_core, model) = running().await;
    open(&model).await;

    model.close_dialog();

    assert_eq!(model.dialog(), Dialog::None);
    assert_eq!(model.settings(), None);
}

#[glib::async_test]
async fn session_urls_keep_the_proxys_port_and_clean_urls_say_why_they_are_not_available() {
    let (_core, model) = running().await;

    let settings = open(&model).await;

    let domains = settings.domains().expect("the settings were read");
    assert_eq!(
        domains.session_urls,
        "https://<session>.<project>.localhost:7443"
    );
    assert_eq!(domains.session_urls_note, None);
    assert_eq!(domains.clean_urls, "Not available on Linux");
    assert_eq!(
        domains.clean_urls_reason,
        "Clean URLs drop the port from session URLs. They are macOS only for now, so \
         session URLs keep the proxy's port, 7443."
    );
}

#[glib::async_test]
async fn a_session_url_port_changed_since_the_host_started_applies_when_dailies_next_starts() {
    let (core, model) = running().await;
    core.settings.borrow_mut().session_url_port = 8443;

    let settings = open(&model).await;

    let domains = settings.domains().expect("the settings were read");
    assert_eq!(
        domains.session_urls,
        "https://<session>.<project>.localhost:7443"
    );
    assert_eq!(
        domains.session_urls_note.as_deref(),
        Some("Port 8443 from when Dailies next starts.")
    );
}

#[glib::async_test]
async fn settings_shows_the_saved_session_url_port() {
    let (core, model) = running().await;
    core.settings.borrow_mut().session_url_port = 8443;

    let settings = open(&model).await;

    let domains = settings.domains().expect("the settings were read");
    assert_eq!(domains.session_url_port, 8443);
    assert_eq!(settings.port_problem(), None);
}

#[glib::async_test]
async fn a_new_port_saves_through_the_core_and_applies_when_dailies_next_starts() {
    let (core, model) = running().await;
    let settings = open(&model).await;

    settings.set_session_url_port(" 8443 ").await;

    assert_eq!(*core.calls.borrow(), ["set-session-url-port 8443"]);
    let domains = settings.domains().expect("the settings were read");
    assert_eq!(domains.session_url_port, 8443);
    assert_eq!(
        domains.session_urls_note.as_deref(),
        Some("Port 8443 from when Dailies next starts.")
    );
    assert_eq!(settings.port_problem(), None);
}

#[glib::async_test]
async fn a_port_that_is_not_a_number_asks_for_one_and_sends_nothing() {
    let (core, model) = running().await;
    let settings = open(&model).await;

    for typed in ["", "web", "-1", "70000", "84.43"] {
        settings.set_session_url_port(typed).await;

        assert_eq!(
            settings.port_problem().as_deref(),
            Some("Enter a port number."),
            "{typed:?}"
        );
    }
    assert!(core.calls.borrow().is_empty());
}

#[glib::async_test]
async fn the_saved_port_sends_nothing() {
    let (core, model) = running().await;
    let settings = open(&model).await;

    settings.set_session_url_port("7443").await;

    assert!(core.calls.borrow().is_empty());
    assert_eq!(settings.port_problem(), None);
}

#[glib::async_test]
async fn a_refused_port_shows_why_until_one_goes_through() {
    let (core, model) = running().await;
    let settings = open(&model).await;
    core.setting_refusal.replace(Some(invalid(
        "another program listens on 127.0.0.1:8080, so the proxy couldn't when Dailies next \
         starts; choose another port",
    )));

    settings.set_session_url_port("8080").await;

    assert_eq!(
        settings.port_problem().as_deref(),
        Some(
            "another program listens on 127.0.0.1:8080, so the proxy couldn't when Dailies \
             next starts; choose another port"
        )
    );
    let domains = settings.domains().expect("the settings were read");
    assert_eq!(domains.session_url_port, 7443);

    core.setting_refusal.replace(None);
    settings.set_session_url_port("8443").await;

    assert_eq!(settings.port_problem(), None);
}

#[glib::async_test]
async fn trusting_shows_where_the_core_trusted_it_and_the_system_wide_command() {
    let (core, model) = running().await;
    let settings = open(&model).await;
    let answer = core.hold_trust();

    let trusting = settings.clone();
    let trusted = glib::spawn_future_local(async move {
        trusting.trust_certificate_authority().await;
    });
    glib::timeout_future(std::time::Duration::from_millis(10)).await;
    assert!(settings.is_trusting());
    answer.send(()).await.expect("the trust waits");
    trusted.await.expect("trusting ends");

    assert!(!settings.is_trusting());
    assert_eq!(*core.calls.borrow(), ["trust"]);
    let shown = settings.trusted().expect("the core trusted it");
    assert_eq!(
        shown.message,
        "Trusted the Dailies certificate authority in your NSS databases, so browsers \
         accept session URLs."
    );
    assert_eq!(shown.certificate, "/home/dev/.dailies/ca/root.crt");
    assert_eq!(
        shown.databases,
        [
            "/home/dev/.pki/nssdb",
            "/home/dev/.mozilla/firefox/abc.default-release"
        ]
    );
    assert_eq!(
        shown.system_command.as_deref(),
        Some(
            "sudo cp /home/dev/.dailies/ca/root.crt /usr/local/share/ca-certificates/dailies.crt \
             && sudo update-ca-certificates"
        )
    );
    assert_eq!(settings.trust_problem(), None);
}

#[glib::async_test]
async fn trusting_what_is_trusted_already_says_so() {
    let (core, model) = running().await;
    *core.trust.borrow_mut() = Ok(trusted_in_nss(TrustOutcome::AlreadyTrusted));
    let settings = open(&model).await;

    settings.trust_certificate_authority().await;

    let shown = settings.trusted().expect("the core answered");
    assert_eq!(
        shown.message,
        "The Dailies certificate authority is already trusted in your NSS databases."
    );
}

#[glib::async_test]
async fn trusting_in_the_login_keychain_lists_no_databases_or_command() {
    let (core, model) = running().await;
    let mut view = trusted_in_nss(TrustOutcome::Trusted);
    view.store = TrustStoreView::LoginKeychain;
    view.system_command = None;
    *core.trust.borrow_mut() = Ok(view);
    let settings = open(&model).await;

    settings.trust_certificate_authority().await;

    let shown = settings.trusted().expect("the core answered");
    assert_eq!(
        shown.message,
        "Trusted the Dailies certificate authority in your login keychain, so browsers \
         accept session URLs."
    );
    assert_eq!(shown.databases, Vec::<String>::new());
    assert_eq!(shown.system_command, None);
}

#[glib::async_test]
async fn a_failed_trust_shows_the_cores_error_until_trusting_goes_through() {
    let (core, model) = running().await;
    *core.trust.borrow_mut() = Err(invalid(
        "could not trust the Dailies certificate authority: certutil isn't installed; \
         install libnss3-tools",
    ));
    let settings = open(&model).await;

    settings.trust_certificate_authority().await;

    assert_eq!(settings.trusted(), None);
    assert_eq!(
        settings.trust_problem().as_deref(),
        Some(
            "could not trust the Dailies certificate authority: certutil isn't installed; \
             install libnss3-tools"
        )
    );

    *core.trust.borrow_mut() = Ok(trusted_in_nss(TrustOutcome::Trusted));
    settings.trust_certificate_authority().await;

    assert_eq!(settings.trust_problem(), None);
    assert!(settings.trusted().is_some());
}

#[glib::async_test]
async fn trusting_again_while_it_trusts_asks_the_core_once() {
    let (core, model) = running().await;
    let settings = open(&model).await;
    let answer = core.hold_trust();

    let trusting = settings.clone();
    let first = glib::spawn_future_local(async move {
        trusting.trust_certificate_authority().await;
    });
    glib::timeout_future(std::time::Duration::from_millis(10)).await;
    settings.trust_certificate_authority().await;
    answer.send(()).await.expect("the trust waits");
    first.await.expect("trusting ends");

    assert_eq!(*core.calls.borrow(), ["trust"]);
}
