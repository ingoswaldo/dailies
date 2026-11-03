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

    /// The session URL when the proxy listens on `port`. Plain HTTP for now; HTTPS comes
    /// with the local certificate authority.
    pub fn url(&self, port: u16) -> String {
        if port == 80 {
            format!("http://{}", self.0)
        } else {
            format!("http://{}:{port}", self.0)
        }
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
    fn a_session_url_names_the_proxy_port() {
        assert_eq!(host().url(7080), "http://feat-x.fixture.localhost:7080");
    }

    #[test]
    fn a_session_url_on_the_default_http_port_leaves_the_port_out() {
        assert_eq!(host().url(80), "http://feat-x.fixture.localhost");
    }
}
