//! Sessions and the resources Dailies creates for them (SE-*, NF-6).

use std::error::Error;
use std::fmt;
use std::str::FromStr;

use serde::Deserialize;

/// The store's id for a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId(pub i64);

/// The two kinds of session (SE-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionMode {
    /// A worktree session: its own branch, worktree and environment.
    Worktree,
    /// A single session: the agent works in the main checkout.
    Single,
}

impl SessionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Worktree => "worktree",
            Self::Single => "single",
        }
    }
}

impl FromStr for SessionMode {
    type Err = UnknownSessionMode;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "worktree" => Ok(Self::Worktree),
            "single" => Ok(Self::Single),
            _ => Err(UnknownSessionMode(text.to_owned())),
        }
    }
}

/// Text that names neither session mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownSessionMode(String);

impl fmt::Display for UnknownSessionMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "there is no session mode `{}`; the session modes are: worktree, single",
            self.0
        )
    }
}

impl Error for UnknownSessionMode {}

/// How far a worktree session's setup got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SetupState {
    /// Dailies is still creating the session's resources and starting its processes.
    Creating,
    /// Every setup step finished.
    Ready,
    /// A setup step failed. The resources created before it stay until the session is cut.
    Failed,
}

/// Where a worktree session is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionStatus {
    /// Setup is still running.
    Creating,
    /// Set up, with its processes started.
    Running,
    /// Set up and started, but at least one of its processes crashed and hasn't run for 10
    /// seconds since, or was given up on as starting it again can't help.
    Crashing,
    /// Set up, but its environment has no processes: its config names none.
    NoProcesses,
    /// Set up, but its environment isn't up: the user stopped it, or the host hasn't
    /// restored it yet.
    Stopped,
    /// Set up, but its environment can't start, as when its worktree was deleted by hand.
    Broken,
    /// Setup failed.
    Failed,
}

/// The kinds of owned resource: things Dailies created for a session, and therefore the
/// only things it may remove (NF-6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ResourceKind {
    /// A git branch, by name.
    Branch,
    /// A git worktree, by absolute path.
    Worktree,
    /// A proxy route, by session host.
    Route,
    /// A session database: a SQLite file, by absolute path (EN-3).
    Database,
}

impl ResourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Branch => "branch",
            Self::Worktree => "worktree",
            Self::Route => "route",
            Self::Database => "database",
        }
    }
}

impl FromStr for ResourceKind {
    type Err = UnknownResourceKind;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "branch" => Ok(Self::Branch),
            "worktree" => Ok(Self::Worktree),
            "route" => Ok(Self::Route),
            "database" => Ok(Self::Database),
            _ => Err(UnknownResourceKind(text.to_owned())),
        }
    }
}

impl fmt::Display for ResourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A resource kind name that [`ResourceKind`] doesn't know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownResourceKind(String);

impl fmt::Display for UnknownResourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown resource kind `{}`", self.0)
    }
}

impl Error for UnknownResourceKind {}

/// One resource Dailies created for a session and recorded the moment it existed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OwnedResource {
    pub kind: ResourceKind,
    /// The branch name, worktree path, session host or database file path.
    pub name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_kinds_round_trip_through_their_names() {
        for kind in [
            ResourceKind::Branch,
            ResourceKind::Worktree,
            ResourceKind::Route,
            ResourceKind::Database,
        ] {
            assert_eq!(kind.as_str().parse::<ResourceKind>(), Ok(kind));
        }
        assert!("volume".parse::<ResourceKind>().is_err());
    }
}
