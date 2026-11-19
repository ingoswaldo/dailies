//! Settings (EN-6, EN-7, RV-3): the browser, the editor, the session URL port and clean
//! URLs, kept in the store so the CLI and the app use the same ones. Changing one publishes
//! no event. Clean URLs are turned on and off only by their setup (`api/clean_urls`).

use std::collections::HashSet;
use std::net::Ipv4Addr;

use dailies_domain::settings::{
    Browser, BrowserSetting, Editor, EditorSetting, resolver_port, session_url_port,
};

use super::{ApiError, Core, parse};
use crate::apps;
use crate::store::Settings;
use crate::view_models::{BrowserView, EditorView, KnownAppView, SettingsView};

impl Core {
    /// The browser and the editor in use, and the editor First detected opens in right now.
    pub async fn settings(&self) -> Result<SettingsView, ApiError> {
        let settings = self.stored_settings().await?;
        Ok(self.settings_view(settings).await)
    }

    /// Sets the browser to the known browser `key` names, or to System default when it is
    /// `None`. A browser that isn't detected is allowed, as detection can miss an app.
    pub async fn set_browser(&self, key: Option<&str>) -> Result<SettingsView, ApiError> {
        let browser = BrowserSetting::from(key.map(parse::<Browser>).transpose()?);
        let settings = self
            .store
            .run(move |store| {
                store.set_browser(browser)?;
                store.settings()
            })
            .await?;
        Ok(self.settings_view(settings).await)
    }

    /// Sets the editor to the known editor `key` names, or to First detected when it is
    /// `None`. An editor that isn't detected is allowed, as detection can miss an app.
    pub async fn set_editor(&self, key: Option<&str>) -> Result<SettingsView, ApiError> {
        let editor = EditorSetting::from(key.map(parse::<Editor>).transpose()?);
        let settings = self
            .store
            .run(move |store| {
                store.set_editor(editor)?;
                store.settings()
            })
            .await?;
        Ok(self.settings_view(settings).await)
    }

    /// Sets the session URL port, the port the proxy listens on from the next time the host
    /// starts. Refused for a port only an admin can listen on, or one another program
    /// listens on now.
    pub async fn set_session_url_port(&self, port: u16) -> Result<SettingsView, ApiError> {
        let port = session_url_port(port).map_err(|error| ApiError::invalid(error.to_string()))?;
        if port != self.clean_urls.proxy_port()
            && tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
                .await
                .is_err()
        {
            return Err(ApiError::conflict(format!(
                "another program listens on 127.0.0.1:{port}, so the proxy couldn't when \
                 Dailies next starts; choose another port"
            )));
        }
        let settings = self
            .store
            .run(move |store| {
                store.set_session_url_port(port)?;
                store.settings()
            })
            .await?;
        Ok(self.settings_view(settings).await)
    }

    /// Sets the resolver port, the UDP port on `127.0.0.1` the clean URLs resolver answers on
    /// from the next time it starts. Refused for a port only an admin can listen on, and
    /// while clean URLs are on, since `/etc/resolver/localhost` names the port.
    pub async fn set_resolver_port(&self, port: u16) -> Result<SettingsView, ApiError> {
        let port = resolver_port(port).map_err(|error| ApiError::invalid(error.to_string()))?;
        if self.clean_urls.is_on() {
            return Err(ApiError::conflict(
                "the resolver port can't change while clean URLs are on, as \
                 /etc/resolver/localhost names it; turn clean URLs off, change it, then set \
                 them up again",
            ));
        }
        let settings = self
            .store
            .run(move |store| {
                store.set_resolver_port(port)?;
                store.settings()
            })
            .await?;
        self.clean_urls.set_resolver_port(port);
        Ok(self.settings_view(settings).await)
    }

    /// Every known browser in list order, with whether it is detected and chosen.
    pub async fn browsers(&self) -> Result<Vec<BrowserView>, ApiError> {
        let settings = self.stored_settings().await?;
        let detected = apps::detected(&self.host_env, &Browser::ALL.map(Browser::bundle_id)).await;
        Ok(Browser::ALL
            .into_iter()
            .map(|browser| BrowserView {
                key: browser.key().to_owned(),
                name: browser.name().to_owned(),
                detected: detected.contains(browser.bundle_id()),
                chosen: settings.browser == BrowserSetting::Chosen(browser),
                needs_clean_urls: browser.needs_clean_urls() && !settings.clean_urls,
            })
            .collect())
    }

    /// Every known editor in list order, with whether it is detected and chosen.
    pub async fn editors(&self) -> Result<Vec<EditorView>, ApiError> {
        let settings = self.stored_settings().await?;
        let detected = self.detected_editors().await;
        Ok(Editor::ALL
            .into_iter()
            .map(|editor| EditorView {
                key: editor.key().to_owned(),
                name: editor.name().to_owned(),
                detected: detected.contains(editor.bundle_id()),
                chosen: settings.editor == EditorSetting::Chosen(editor),
            })
            .collect())
    }

    pub(crate) async fn stored_settings(&self) -> Result<Settings, ApiError> {
        Ok(self.store.run(|store| store.settings()).await?)
    }

    /// The editor First detected opens in right now, if any is detected.
    pub(crate) async fn first_detected_editor(&self) -> Option<Editor> {
        let detected = self.detected_editors().await;
        Editor::first_detected(|editor| detected.contains(editor.bundle_id()))
    }

    /// The bundle identifiers of the known editors macOS has an app installed for.
    async fn detected_editors(&self) -> HashSet<&'static str> {
        apps::detected(&self.host_env, &Editor::ALL.map(Editor::bundle_id)).await
    }

    async fn settings_view(&self, settings: Settings) -> SettingsView {
        SettingsView {
            browser: settings.browser.chosen().map(KnownAppView::from),
            editor: settings.editor.chosen().map(KnownAppView::from),
            first_detected_editor: self.first_detected_editor().await.map(KnownAppView::from),
            session_url_port: settings.session_url_port,
            proxy_port: self.clean_urls.proxy_port(),
            clean_urls: settings.clean_urls,
            resolver_port: settings.resolver_port,
        }
    }
}
