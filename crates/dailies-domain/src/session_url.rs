//! Session URLs: where the proxy serves a worktree session's app (EN-6, ADR-0003).

use std::fmt;

use crate::naming::{ProjectName, SessionSlug};

/// The host name of a session URL, `<slug>.<project>.localhost`. The proxy routes requests
/// for it to the session's app.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionHost(String);

impl SessionHost {
    pub fn new(project: &ProjectName, slug: &SessionSlug) -> Self {
        Self(format!("{slug}.{project}.localhost"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The session URL when the proxy serves HTTPS on `port`.
    pub fn url(&self, port: u16) -> String {
        https_url(&self.0, port)
    }
}

/// `https://<host>`, with `:<port>` unless it is 443, HTTPS's own: the one rule every
/// session URL is built with (ADR-0003).
pub fn https_url(host: &str, port: u16) -> String {
    if port == 443 {
        format!("https://{host}")
    } else {
        format!("https://{host}:{port}")
    }
}

impl fmt::Display for SessionHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::naming::{ProjectName, SessionSlug};

    fn host() -> SessionHost {
        let project: ProjectName = "fixture".parse().unwrap();
        let slug: SessionSlug = "feat-x".parse().unwrap();
        SessionHost::new(&project, &slug)
    }

    #[test]
    fn a_session_host_is_slug_dot_project_dot_localhost() {
        assert_eq!(host().as_str(), "feat-x.fixture.localhost");
    }

    #[test]
    fn a_session_url_is_https_and_names_the_proxy_port() {
        assert_eq!(host().url(7443), "https://feat-x.fixture.localhost:7443");
    }

    #[test]
    fn a_session_url_on_the_default_https_port_leaves_the_port_out() {
        assert_eq!(host().url(443), "https://feat-x.fixture.localhost");
    }
}
