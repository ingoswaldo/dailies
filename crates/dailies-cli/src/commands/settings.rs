//! `dailies settings …` (EN-6, EN-7, RV-3): the browser, the editor, the session URL port
//! and clean URLs.

use anyhow::bail;
use dailies_core::view_models::SettingsView;

use crate::output;

/// Where clean URLs are set up and turned off.
const CLEAN_URLS_IN_THE_APP: &str =
    "clean URLs are set up and turned off in the Dailies app: Settings › Domains & HTTPS";

/// `dailies settings`: the browser, the editor, the session URL port and clean URLs.
pub(crate) fn show() -> anyhow::Result<()> {
    let settings = super::client()?.settings()?;
    output::line(&browser_line(&settings))?;
    output::line(&editor_line(&settings))?;
    output::line(&port_line(&settings))?;
    output::line(&clean_urls_line(&settings))?;
    output::line(&resolver_port_line(&settings))?;
    Ok(())
}

/// `dailies settings resolver-port [<port>]`: shows the resolver port, or changes it.
pub(crate) fn resolver_port(port: Option<u16>) -> anyhow::Result<()> {
    let client = super::client()?;
    let settings = match port {
        Some(port) => client.set_resolver_port(port)?,
        None => client.settings()?,
    };
    output::line(&resolver_port_line(&settings))?;
    Ok(())
}

/// `dailies settings port [<port>]`: shows the session URL port, or changes it.
pub(crate) fn port(port: Option<u16>) -> anyhow::Result<()> {
    let client = super::client()?;
    let Some(port) = port else {
        output::line(&port_line(&client.settings()?))?;
        return Ok(());
    };
    let settings = client.set_session_url_port(port)?;
    output::line(&port_line(&settings))?;
    Ok(())
}

/// `dailies settings clean-urls [on | off]`: shows clean URLs; changing them is refused.
pub(crate) fn clean_urls(state: Option<&str>) -> anyhow::Result<()> {
    if state.is_some() {
        bail!("{CLEAN_URLS_IN_THE_APP}");
    }
    let settings = super::client()?.settings()?;
    output::line(&clean_urls_line(&settings))?;
    output::note(&format!("note: {CLEAN_URLS_IN_THE_APP}"))?;
    Ok(())
}

/// `dailies settings browser [<key> | --default]`: lists the browsers, or chooses one.
pub(crate) fn browser(key: Option<&str>, default: bool) -> anyhow::Result<()> {
    let client = super::client()?;
    if key.is_some() || default {
        let settings = client.set_browser(key)?;
        output::line(&browser_line(&settings))?;
        if let Some(chosen) = client
            .browsers()?
            .into_iter()
            .find(|browser| browser.chosen && browser.needs_clean_urls)
        {
            output::note(&format!(
                "note: {} doesn't open *.localhost session URLs until clean URLs are set up",
                chosen.name
            ))?;
        }
        return Ok(());
    }
    let browsers = client.browsers()?;
    output::line(&browser_line(&client.settings()?))?;
    output::line("")?;
    let rows: Vec<[String; 5]> = browsers
        .iter()
        .map(|browser| {
            [
                chosen_mark(browser.chosen),
                browser.name.clone(),
                browser.key.clone(),
                found(browser.detected),
                if browser.needs_clean_urls {
                    "needs clean URLs".to_owned()
                } else {
                    String::new()
                },
            ]
        })
        .collect();
    for line in output::table(["", "NAME", "KEY", "FOUND", "NOTE"], &rows) {
        output::line(&line)?;
    }
    Ok(())
}

/// `dailies settings editor [<key> | --default]`: lists the editors, or chooses one.
pub(crate) fn editor(key: Option<&str>, default: bool) -> anyhow::Result<()> {
    let client = super::client()?;
    if key.is_some() || default {
        let settings = client.set_editor(key)?;
        output::line(&editor_line(&settings))?;
        return Ok(());
    }
    let editors = client.editors()?;
    output::line(&editor_line(&client.settings()?))?;
    output::line("")?;
    let rows: Vec<[String; 4]> = editors
        .iter()
        .map(|editor| {
            [
                chosen_mark(editor.chosen),
                editor.name.clone(),
                editor.key.clone(),
                found(editor.detected),
            ]
        })
        .collect();
    for line in output::table(["", "NAME", "KEY", "FOUND"], &rows) {
        output::line(&line)?;
    }
    Ok(())
}

/// `Browser: Firefox`, or `Browser: System default`.
fn browser_line(settings: &SettingsView) -> String {
    let browser = settings
        .browser
        .as_ref()
        .map_or("System default", |browser| browser.name.as_str());
    format!("Browser: {browser}")
}

/// `Editor: Zed`, or `Editor: First detected (Zed)` with the editor it opens in now.
fn editor_line(settings: &SettingsView) -> String {
    match (&settings.editor, &settings.first_detected_editor) {
        (Some(editor), _) => format!("Editor: {}", editor.name),
        (None, Some(first)) => format!("Editor: First detected ({})", first.name),
        (None, None) => "Editor: First detected (no editor found)".to_owned(),
    }
}

/// `Session URL port: 7443`, with the port the proxy listens on until the host starts
/// again when that differs.
fn port_line(settings: &SettingsView) -> String {
    let port = settings.session_url_port;
    if port == settings.proxy_port {
        format!("Session URL port: {port}")
    } else {
        format!(
            "Session URL port: {port} (from the next start; the proxy listens on {} now)",
            settings.proxy_port
        )
    }
}

/// `Resolver port: 7053`.
fn resolver_port_line(settings: &SettingsView) -> String {
    format!("Resolver port: {}", settings.resolver_port)
}

/// `Clean URLs: On` or `Clean URLs: Off`.
fn clean_urls_line(settings: &SettingsView) -> String {
    format!(
        "Clean URLs: {}",
        if settings.clean_urls { "On" } else { "Off" }
    )
}

fn chosen_mark(chosen: bool) -> String {
    if chosen { "*" } else { "" }.to_owned()
}

fn found(detected: bool) -> String {
    if detected { "Detected" } else { "Not found" }.to_owned()
}
