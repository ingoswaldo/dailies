//! The settings in the store: the browser (EN-7) and the editor (RV-3), in the one row of
//! `settings`. A NULL key is the default.

use std::str::FromStr;

use dailies_domain::settings::{Browser, BrowserSetting, Editor, EditorSetting, UnknownApp};

use super::{Store, StoreError};

/// Every setting, as the store holds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Settings {
    pub(crate) browser: BrowserSetting,
    pub(crate) editor: EditorSetting,
}

impl Store {
    pub(crate) fn settings(&self) -> Result<Settings, StoreError> {
        let (browser, editor): (Option<String>, Option<String>) = self.connection.query_row(
            "SELECT browser, editor FROM settings WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(Settings {
            browser: browser.as_deref().map(parse_key).transpose()?.into(),
            editor: editor.as_deref().map(parse_key).transpose()?.into(),
        })
    }

    pub(crate) fn set_browser(&mut self, browser: BrowserSetting) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE settings SET browser = ?1 WHERE id = 1",
            [browser.chosen().map(Browser::key)],
        )?;
        Ok(())
    }

    pub(crate) fn set_editor(&mut self, editor: EditorSetting) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE settings SET editor = ?1 WHERE id = 1",
            [editor.chosen().map(Editor::key)],
        )?;
        Ok(())
    }
}

/// The known app a stored key names.
fn parse_key<T: FromStr<Err = UnknownApp>>(key: &str) -> Result<T, StoreError> {
    key.parse()
        .map_err(|error| StoreError::Corrupt(format!("settings: {error}")))
}
