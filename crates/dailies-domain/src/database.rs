//! Session databases (EN-3, ADR-0007).

use serde::Deserialize;

/// How a worktree session gets its database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DatabaseMode {
    /// The session uses the main checkout's database.
    Shared,
    /// The session database starts as a copy of the main checkout's database.
    Clone,
    /// The session database starts empty.
    Empty,
}

impl DatabaseMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Clone => "clone",
            Self::Empty => "empty",
        }
    }
}
