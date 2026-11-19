//! `dailies settings …` (EN-7, RV-3): the browser and the editor.

use dailies_core::view_models::SettingsView;

use crate::output;

/// `dailies settings`: the browser and the editor in use.
pub(crate) fn show() -> anyhow::Result<()> {
    let settings = super::client()?.settings()?;
    output::line(&browser_line(&settings))?;
    output::line(&editor_line(&settings))?;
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

fn chosen_mark(chosen: bool) -> String {
    if chosen { "*" } else { "" }.to_owned()
}

fn found(detected: bool) -> String {
    if detected { "Detected" } else { "Not found" }.to_owned()
}
