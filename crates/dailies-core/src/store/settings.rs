//! The settings in the store: the browser (EN-7), the editor (RV-3), the session URL port,
//! clean URLs and their resolver's port (EN-6), in the one row of `settings`. A NULL is the
//! default.

use std::str::FromStr;

use dailies_domain::settings::{
    Browser, BrowserSetting, DEFAULT_RESOLVER_PORT, DEFAULT_SESSION_URL_PORT, Editor,
    EditorSetting, UnknownApp,
};

use super::{Store, StoreError};

/// Every setting, as the store holds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Settings {
    pub(crate) browser: BrowserSetting,
    pub(crate) editor: EditorSetting,
    /// The port the proxy binds when the host starts.
    pub(crate) session_url_port: u16,
    /// Clean URLs are set up, so session URLs have no port while Dailies holds port 443.
    pub(crate) clean_urls: bool,
    /// The UDP port the clean URLs resolver answers on.
    pub(crate) resolver_port: u16,
}

impl Store {
    pub(crate) fn settings(&self) -> Result<Settings, StoreError> {
        let (browser, editor, port, clean_urls, resolver_port): (
            Option<String>,
            Option<String>,
            Option<u16>,
            bool,
            Option<u16>,
        ) = self.connection.query_row(
            "SELECT browser, editor, session_url_port, clean_urls, resolver_port FROM settings \
             WHERE id = 1",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )?;
        Ok(Settings {
            browser: browser.as_deref().map(parse_key).transpose()?.into(),
            editor: editor.as_deref().map(parse_key).transpose()?.into(),
            session_url_port: port.unwrap_or(DEFAULT_SESSION_URL_PORT),
            clean_urls,
            resolver_port: resolver_port.unwrap_or(DEFAULT_RESOLVER_PORT),
        })
    }

    /// Stores `port` as the session URL port; the default is stored as NULL, so a later
    /// default would apply to it.
    pub(crate) fn set_session_url_port(&mut self, port: u16) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE settings SET session_url_port = ?1 WHERE id = 1",
            [(port != DEFAULT_SESSION_URL_PORT).then_some(port)],
        )?;
        Ok(())
    }

    /// Stores `port` as the resolver port; the default as NULL.
    pub(crate) fn set_resolver_port(&mut self, port: u16) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE settings SET resolver_port = ?1 WHERE id = 1",
            [(port != DEFAULT_RESOLVER_PORT).then_some(port)],
        )?;
        Ok(())
    }

    pub(crate) fn set_clean_urls(&mut self, on: bool) -> Result<(), StoreError> {
        self.connection
            .execute("UPDATE settings SET clean_urls = ?1 WHERE id = 1", [on])?;
        Ok(())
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
