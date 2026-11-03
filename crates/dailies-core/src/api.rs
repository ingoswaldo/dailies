//! The core's public surface (architecture §4.10). The host serves it to clients over the
//! control endpoint; nothing outside the core reaches the feature modules directly.

mod projects;
pub(crate) mod sessions;

use std::collections::HashMap;
use std::error::Error;
use std::fmt::{self, Display};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dailies_domain::session::SessionId;

use serde::{Deserialize, Serialize};

use crate::DailiesHome;
use crate::procs::ProcessGroup;
use crate::proxy::Routes;
use crate::store::{SharedStore, StoreError};

/// What shells and the CLI (through the control endpoint) call to act on projects and
/// sessions. The host owns the only one.
#[derive(Debug)]
pub struct Core {
    pub(crate) home: DailiesHome,
    pub(crate) store: SharedStore,
    pub(crate) routes: Routes,
    /// The port the proxy listens on, for session URLs.
    pub(crate) proxy_port: u16,
    /// Held by every operation that creates or removes things, one at a time, so two of
    /// them never pick the same name or remove what the other just made.
    pub(crate) workflows: tokio::sync::Mutex<()>,
    /// The running processes of each session whose environment is up. Never held across
    /// an `.await`.
    environments: Mutex<HashMap<SessionId, ProcessGroup>>,
}

impl Core {
    pub(crate) fn new(
        home: DailiesHome,
        store: SharedStore,
        routes: Routes,
        proxy_port: u16,
    ) -> Self {
        Self {
            home,
            store,
            routes,
            proxy_port,
            workflows: tokio::sync::Mutex::new(()),
            environments: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn environments(&self) -> MutexGuard<'_, HashMap<SessionId, ProcessGroup>> {
        self.environments
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Stops every session's processes at once, for when the host stops.
    pub(crate) async fn stop_environments(&self) {
        let environments: Vec<ProcessGroup> = self
            .environments()
            .drain()
            .map(|(_, group)| group)
            .collect();
        let mut stopping = tokio::task::JoinSet::new();
        for environment in environments {
            stopping.spawn(environment.stop());
        }
        stopping.join_all().await;
    }
}

/// Why an API call failed, in words for the person who made it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct ApiError {
    pub kind: ErrorKind,
    pub message: String,
}

/// What kind of failure an [`ApiError`] is, so callers can react without reading the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// The project or session doesn't exist.
    NotFound,
    /// It clashes with something that exists, such as a branch Dailies didn't create.
    Conflict,
    /// The request itself is wrong, such as a folder that isn't a git repository.
    Invalid,
    /// The control endpoint's token was missing or wrong.
    Unauthorized,
    /// Something went wrong while carrying the request out.
    Failed,
}

impl ApiError {
    pub(crate) fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub(crate) fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotFound, message)
    }

    pub(crate) fn conflict(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Conflict, message)
    }

    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Invalid, message)
    }

    /// `context: error: its source: …`.
    pub(crate) fn failed(context: impl Display, error: &(dyn Error + 'static)) -> Self {
        Self::new(ErrorKind::Failed, format!("{context}: {}", Chain(error)))
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        Self::new(ErrorKind::Failed, Chain(&error).to_string())
    }
}

/// Shows an error followed by each of its sources, separated by `: `.
pub(crate) struct Chain<'a>(pub(crate) &'a (dyn Error + 'static));

impl Display for Chain<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)?;
        let mut source = self.0.source();
        while let Some(error) = source {
            write!(f, ": {error}")?;
            source = error.source();
        }
        Ok(())
    }
}
