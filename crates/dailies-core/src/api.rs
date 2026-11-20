//! The core's public surface (architecture §4.10): [`Core`]'s public methods, which parse
//! what callers send, run a workflow or read the store, and return view models. The host
//! serves it to clients over the control endpoint; nothing outside the core reaches the
//! feature modules directly.

mod agents;
mod clean_urls;
mod environments;
mod host;
mod launch;
mod overview;
mod projects;
mod review;
mod sessions;
mod settings;
mod terminals;
mod trust;

use std::error::Error;
use std::fmt::{self, Display};
use std::str::FromStr;

use serde::{Deserialize, Serialize};

pub(crate) use agents::all_agents;
pub use agents::{AgentEdit, NewAgent};
pub use environments::{Events, LogStream};
pub(crate) use environments::{no_process, not_running};
pub use projects::ProjectChoices;
pub use review::NewPullRequest;
pub(crate) use sessions::WorktreeCall;
pub use sessions::{BeforeDelete, KeepChoices, SessionChoices};
pub use terminals::{Terminal, TerminalInput, TerminalKind};

pub use crate::app::Core;
use crate::store::StoreError;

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
    /// A lifecycle hook failed before the request changed anything, so the caller can ask
    /// whether to go on without it (EN-8).
    HookFailed,
    /// Another single session of the project is active in the main checkout (SE-5), so the
    /// caller can ask whether to start one anyway.
    SingleSessionActive,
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

/// Parses what a caller sent, or says why it isn't valid.
fn parse<T>(text: &str) -> Result<T, ApiError>
where
    T: FromStr,
    T::Err: Display,
{
    text.parse()
        .map_err(|error: T::Err| ApiError::invalid(error.to_string()))
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        Self::new(ErrorKind::Failed, Chain(&error).to_string())
    }
}

/// Shows an error followed by each of its sources, separated by `: `. Public so the shells
/// show errors the way the core does.
#[derive(Debug)]
pub struct Chain<'a>(pub &'a (dyn Error + 'static));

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
