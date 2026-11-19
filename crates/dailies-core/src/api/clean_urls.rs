//! Clean URLs (EN-6, ADR-0014): their setup and undo, which the app drives, and what the
//! system does about them now.
//!
//! Turning them on: [`prepare_clean_urls`](Core::prepare_clean_urls) checks port 443 and
//! starts the resolver; the app registers its `LaunchAgent` and, when the view gives one, runs
//! the admin command that writes `/etc/resolver/localhost`; then
//! [`finish_clean_urls`](Core::finish_clean_urls) checks that names resolve and turns the
//! setting on. If the app's part fails or is cancelled,
//! [`cancel_clean_urls`](Core::cancel_clean_urls). Turning them off: the app runs the admin
//! command that removes the file, when there is one, and unregisters the agent; then
//! [`turn_off_clean_urls`](Core::turn_off_clean_urls). The setting changes only in `finish`
//! and `turn_off`, once the system is as they need.

use std::path::PathBuf;

use dailies_domain::session_url::https_url;
use dailies_domain::settings::CLEAN_URL_PORT;

use super::{ApiError, Core};
use crate::clean_urls::{CleanUrls, Port443};
use crate::view_models::{CleanUrlsView, Port443View};

/// How the pattern and the example name a session URL's host.
const PATTERN_HOST: &str = "<session>.<project>.localhost";
const EXAMPLE_HOST: &str = "feature-x.shop.localhost";

impl Core {
    /// Clean URLs as the setting says and the system is now: who answers on port 443,
    /// probed again, and whether names under `localhost` resolve. While they are on, starts
    /// the resolver if it isn't running.
    pub async fn clean_urls(&self) -> Result<CleanUrlsView, ApiError> {
        let clean_urls = &self.clean_urls;
        let mut resolver_error = None;
        if clean_urls.is_on()
            && let Err(error) = clean_urls.start_resolver().await
        {
            resolver_error = Some(resolver_failed(clean_urls, &error));
        }
        clean_urls.probe(&self.certificates, false).await;
        Ok(self.clean_urls_view(resolver_error).await)
    }

    /// The first part of turning clean URLs on: probes port 443 and starts the resolver.
    /// The view's `take_port_443` says whether the app should register its `LaunchAgent`:
    /// not while another program answers on port 443, or Valet's or Herd's config claims it.
    /// Resolution is set up either way, so names resolve while URLs keep the proxy's port
    /// (ADR-0014). The setting stays as it is.
    pub async fn prepare_clean_urls(&self) -> Result<CleanUrlsView, ApiError> {
        let clean_urls = &self.clean_urls;
        clean_urls.probe(&self.certificates, false).await;
        clean_urls
            .start_resolver()
            .await
            .map_err(|error| ApiError::conflict(resolver_failed(clean_urls, &error)))?;
        Ok(self.clean_urls_view(None).await)
    }

    /// The last part of turning clean URLs on, once the app has done its part: refuses, and
    /// stops the resolver, unless names under `localhost` now resolve; otherwise turns the
    /// setting on and checks that Dailies answers on port 443. Session URLs drop the port
    /// only if it does, and sessions pick that up when they next start.
    pub async fn finish_clean_urls(&self) -> Result<CleanUrlsView, ApiError> {
        let clean_urls = &self.clean_urls;
        if let Err(error) = clean_urls.start_resolver().await {
            return Err(ApiError::conflict(resolver_failed(clean_urls, &error)));
        }
        if !clean_urls.resolves().await {
            if !clean_urls.is_on() {
                clean_urls.stop_resolver();
            }
            return Err(ApiError::new(
                super::ErrorKind::Failed,
                "macOS still doesn't resolve *.localhost names, so clean URLs stay off",
            ));
        }
        clean_urls
            .point_relay_at(self.home.root())
            .await
            .map_err(|error| {
                ApiError::failed(
                    "could not tell the clean URLs agent where Dailies is",
                    &error,
                )
            })?;
        self.store.run(|store| store.set_clean_urls(true)).await?;
        clean_urls.set_on(true);
        clean_urls.probe(&self.certificates, true).await;
        Ok(self.clean_urls_view(None).await)
    }

    /// Gives up on turning clean URLs on, after the app's part failed or was cancelled:
    /// stops the resolver unless they are on.
    pub async fn cancel_clean_urls(&self) -> Result<CleanUrlsView, ApiError> {
        if !self.clean_urls.is_on() {
            self.clean_urls.stop_resolver();
        }
        Ok(self.clean_urls_view(None).await)
    }

    /// The last part of turning clean URLs off, once the app has removed what it installed:
    /// refuses while `/etc/resolver/localhost` is still there; otherwise turns the setting
    /// off and stops the resolver. Session URLs get the proxy's port back at once, and
    /// sessions pick it up when they next start.
    pub async fn turn_off_clean_urls(&self) -> Result<CleanUrlsView, ApiError> {
        let clean_urls = &self.clean_urls;
        if clean_urls.resolver_file_installed().await {
            return Err(ApiError::conflict(format!(
                "{} is still there, so clean URLs stay on; remove it with `sudo {}`, then turn \
                 clean URLs off again",
                clean_urls.options().resolver_file.display(),
                clean_urls.remove_command()
            )));
        }
        self.store.run(|store| store.set_clean_urls(false)).await?;
        if let Err(error) = clean_urls.forget_relay_home().await {
            tracing::warn!(%error, "could not remove the clean URLs agent's home pointer");
        }
        clean_urls.set_on(false);
        clean_urls.stop_resolver();
        Ok(self.clean_urls_view(None).await)
    }

    /// Turns clean URLs back on as the host starts with them set: starts the resolver and
    /// checks who answers on port 443. What fails is logged, and the view says it.
    pub(crate) async fn resume_clean_urls(&self) {
        let clean_urls = &self.clean_urls;
        clean_urls.set_on(true);
        if let Err(error) = clean_urls.point_relay_at(self.home.root()).await {
            tracing::warn!(%error, "could not tell the clean URLs agent where Dailies is");
        }
        if let Err(error) = clean_urls.start_resolver().await {
            tracing::warn!(error = %resolver_failed(clean_urls, &error), "clean URLs don't resolve");
        }
        let found = clean_urls.probe(&self.certificates, false).await;
        if found != Port443::Dailies {
            tracing::warn!(
                port_443 = ?found,
                port = clean_urls.proxy_port(),
                "Dailies doesn't answer on port 443, so session URLs keep the proxy's port"
            );
        }
    }

    async fn clean_urls_view(&self, resolver_error: Option<String>) -> CleanUrlsView {
        let clean_urls = &self.clean_urls;
        let on = clean_urls.is_on();
        let port_443 = clean_urls.port_443();
        let resolves = clean_urls.resolves().await;
        let resolver_port = clean_urls.resolver_addr().map(|addr| addr.port());
        let resolver_file_installed = clean_urls.resolver_file_installed().await;
        let claimed = clean_urls.claimed_443().await;
        let take_port_443 = match port_443 {
            Port443::Dailies => true,
            Port443::Other => false,
            Port443::Nothing | Port443::Unchecked => claimed.is_none(),
        };
        let problem = on
            .then(|| {
                problem(
                    clean_urls,
                    port_443,
                    claimed.as_ref(),
                    resolves,
                    resolver_error,
                )
            })
            .flatten();
        CleanUrlsView {
            on,
            port_443: match port_443 {
                Port443::Unchecked => Port443View::Unchecked,
                Port443::Dailies => Port443View::Dailies,
                Port443::Nothing => Port443View::Nothing,
                Port443::Other => Port443View::Other,
            },
            take_port_443,
            resolves,
            resolver_port,
            install_command: resolver_port
                .filter(|_| !resolves)
                .map(|port| clean_urls.install_command(port)),
            remove_command: resolver_file_installed.then(|| clean_urls.remove_command()),
            problem,
            url_pattern: https_url(PATTERN_HOST, self.url_port()),
            example_url: https_url(EXAMPLE_HOST, CLEAN_URL_PORT),
        }
    }
}

/// What keeps clean URLs from working while they are on, if anything.
fn problem(
    clean_urls: &CleanUrls,
    port_443: Port443,
    claimed: Option<&(String, PathBuf)>,
    resolves: bool,
    resolver_error: Option<String>,
) -> Option<String> {
    if !resolves {
        let why = resolver_error.unwrap_or_else(|| {
            format!(
                "{} is missing or doesn't point at Dailies' resolver",
                clean_urls.options().resolver_file.display()
            )
        });
        return Some(format!(
            "macOS doesn't resolve *.localhost names, so Safari, Node and PHP can't reach \
             session URLs: {why}. Set up clean URLs again, or turn them off."
        ));
    }
    let port = clean_urls.proxy_port();
    match (port_443, claimed) {
        (Port443::Dailies | Port443::Unchecked, _) => None,
        (Port443::Nothing, None) => Some(format!(
            "Nothing answers on port 443, so session URLs keep port {port}: Dailies' background \
             item is off in System Settings › General › Login Items & Extensions. Set up clean \
             URLs again, or turn them off."
        )),
        (Port443::Nothing, Some((tool, file))) => Some(format!(
            "{tool}'s nginx serves port 443 when it runs ({}), so Dailies leaves the port to it \
             and session URLs keep port {port}; Safari, Node and PHP still resolve them. Once \
             {tool} no longer uses port 443, set up clean URLs again.",
            file.display()
        )),
        (Port443::Other, claimed) => {
            let tool = claimed
                .map(|(tool, _)| format!(", probably {tool}'s nginx"))
                .unwrap_or_default();
            Some(format!(
                "Another program answers on port 443{tool}, so session URLs keep port {port}; \
                 Safari, Node and PHP still resolve them. Quit it, then set up clean URLs again."
            ))
        }
    }
}

/// Why the resolver couldn't start.
fn resolver_failed(clean_urls: &CleanUrls, error: &std::io::Error) -> String {
    format!(
        "the clean URLs resolver couldn't listen on 127.0.0.1:{} ({error}); choose another \
         resolver port, while clean URLs are off",
        clean_urls.resolver_port()
    )
}
