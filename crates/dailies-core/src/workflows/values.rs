//! What a session's placeholders and `DAILIES_*` variables stand for (EN-4, ADR-0005),
//! shared by the workflows that fill in its env file and run its commands.

use std::collections::BTreeMap;
use std::path::Path;

use dailies_domain::config::placeholders::Placeholder;
use dailies_domain::environment::{PortVariableClash, ProcessName, dailies_variables};
use dailies_domain::session_url::SessionHost;

use crate::DailiesHome;
use crate::proxy::ca::TlsFiles;
use crate::store::SessionRow;

/// What a session's placeholders stand for, once its ports are allocated and its route
/// prepared.
pub(super) struct SessionValues<'a> {
    pub(super) home: &'a DailiesHome,
    pub(super) session: &'a SessionRow,
    pub(super) host: &'a SessionHost,
    /// The port session URLs have now, which `{{url}}` and `{{proxy_port}}` stand for.
    pub(super) url_port: u16,
    pub(super) ports: &'a BTreeMap<ProcessName, u16>,
    /// The session host's certificate, when the session has a route.
    pub(super) tls: Option<&'a TlsFiles>,
    /// What `{{database}}` stands for, when the session has a database.
    pub(super) database: Option<&'a str>,
}

impl SessionValues<'_> {
    /// The value of `placeholder` in the env file. `{{database}}` has none when the session
    /// has no database, and `{{database_url}}` none yet, as SQLite databases have no URL
    /// (EN-3).
    pub(super) fn env_value(&self, placeholder: &Placeholder) -> Option<String> {
        match placeholder {
            Placeholder::Url => Some(self.host.url(self.url_port)),
            Placeholder::Domain => Some(self.host.to_string()),
            Placeholder::Session => Some(self.session.slug.to_string()),
            Placeholder::Branch => Some(self.session.branch.clone()),
            Placeholder::Port(name) => self.ports.get(name).map(u16::to_string),
            Placeholder::ProxyPort => Some(self.url_port.to_string()),
            Placeholder::TlsCert => self.tls.map(|files| path_name(&files.certificate)),
            Placeholder::TlsKey => self.tls.map(|files| path_name(&files.key)),
            Placeholder::LaravelRouter => Some(path_name(&self.home.laravel_router())),
            Placeholder::Database => self.database.map(str::to_owned),
            Placeholder::DatabaseUrl => None,
        }
    }

    /// The value of `placeholder` in a command. `{{branch}}` has none on purpose: a branch
    /// name may hold shell syntax, and commands run through a shell.
    pub(super) fn command_value(&self, placeholder: &Placeholder) -> Option<String> {
        match placeholder {
            Placeholder::Branch => None,
            other => self.env_value(other),
        }
    }

    /// The `DAILIES_*` variables every process and hook of the session gets (ADR-0005).
    pub(super) fn variables(&self) -> Result<BTreeMap<String, String>, PortVariableClash> {
        dailies_variables(
            &self.host.url(self.url_port),
            &self.session.slug,
            self.env_value(&Placeholder::Database).as_deref(),
            self.ports,
        )
    }
}

pub(super) fn path_name(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
