//! The proxy's routing table: session host → the port of the session's routed process.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use dailies_domain::session_url::SessionHost;

/// Which port serves each session host. Cloning shares the table: workflows add and remove
/// routes while the proxy reads them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Routes(Arc<RwLock<HashMap<String, u16>>>);

impl Routes {
    pub(crate) fn insert(&self, host: &SessionHost, port: u16) {
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(host.as_str().to_owned(), port);
    }

    /// Removes the route for `host`, if there is one.
    pub(crate) fn remove(&self, host: &str) {
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(host);
    }

    /// The port for a request to `authority` (a `Host` header value, such as
    /// `feat-x.fixture.localhost:7080`).
    pub(crate) fn port_for(&self, authority: &str) -> Option<u16> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&host_of(authority))
            .copied()
    }
}

/// The host part of `authority`, lowercased, without a port or a trailing dot.
pub(crate) fn host_of(authority: &str) -> String {
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => authority,
    };
    host.trim_end_matches('.').to_ascii_lowercase()
}
