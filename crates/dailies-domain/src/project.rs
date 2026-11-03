//! Projects: git repositories added to Dailies (PR-1).

/// The store's id for a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectId(pub i64);
