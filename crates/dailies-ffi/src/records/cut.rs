//! What the Cut dialog reads and what cutting a session returns (SE-8, NF-6), as `UniFFI`
//! records. The core's generic `ListingView` can't cross the boundary, so it crosses as one
//! enum per kind of item listed.

use dailies_core::{api, view_models};

use super::{DatabaseEngine, LeftView, OwnedView};

/// The exact list of what cutting a session loses, in the order the cut removes it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LossesView {
    pub session: String,
    /// Empty when Dailies created nothing for the session.
    pub losses: Vec<LossView>,
    /// The session's branch, which the cut leaves: Dailies didn't create it.
    pub kept_branch: Option<String>,
}

impl From<view_models::LossesView> for LossesView {
    fn from(view: view_models::LossesView) -> Self {
        Self {
            session: view.session,
            losses: view.losses.into_iter().map(Into::into).collect(),
            kept_branch: view.kept_branch,
        }
    }
}

/// One thing cutting a session loses.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum LossView {
    /// The session URL stops answering.
    SessionUrl { url: String },
    /// The session database is deleted (SQLite, `name` is its file) or dropped (MySQL,
    /// `name` is the database on `server`).
    Database {
        engine: DatabaseEngine,
        name: String,
        server: Option<String>,
    },
    /// The worktree is removed, with these files' uncommitted changes.
    Worktree {
        path: String,
        uncommitted: FileListingView,
    },
    /// The branch is deleted, with these commits that neither its base branch nor any
    /// remote branch has. The remote branches in `pushed` (`origin/feat-x`) stay on the
    /// remote, with any pull request.
    Branch {
        name: String,
        base_branch: String,
        lost: CommitListingView,
        pushed: Vec<String>,
    },
    /// An ownership record Dailies can't read; the cut tries to remove it all the same.
    Unreadable { resource: OwnedView },
}

impl From<view_models::LossView> for LossView {
    fn from(view: view_models::LossView) -> Self {
        use view_models::LossView as Core;
        match view {
            Core::SessionUrl { url } => Self::SessionUrl { url },
            Core::Database {
                engine,
                name,
                server,
            } => Self::Database {
                engine: engine.into(),
                name,
                server,
            },
            Core::Worktree { path, uncommitted } => Self::Worktree {
                path: path.display().to_string(),
                uncommitted: uncommitted.into(),
            },
            Core::Branch {
                name,
                base_branch,
                lost,
                pushed,
            } => Self::Branch {
                name,
                base_branch,
                lost: lost.into(),
                pushed,
            },
            Core::Unreadable { resource } => Self::Unreadable {
                resource: resource.into(),
            },
        }
    }
}

/// The files git could list, by path, or why it couldn't.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FileListingView {
    Listed {
        items: Vec<String>,
    },
    /// Git couldn't say, for this reason; the cut loses whatever is there all the same.
    Unknown {
        problem: String,
    },
}

impl From<view_models::ListingView<String>> for FileListingView {
    fn from(view: view_models::ListingView<String>) -> Self {
        match view {
            view_models::ListingView::Listed { items } => Self::Listed { items },
            view_models::ListingView::Unknown { problem } => Self::Unknown { problem },
        }
    }
}

/// The commits git could list, or why it couldn't.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum CommitListingView {
    Listed {
        items: Vec<CommitView>,
    },
    /// Git couldn't say, for this reason; the cut loses whatever is there all the same.
    Unknown {
        problem: String,
    },
}

impl From<view_models::ListingView<view_models::CommitView>> for CommitListingView {
    fn from(view: view_models::ListingView<view_models::CommitView>) -> Self {
        match view {
            view_models::ListingView::Listed { items } => Self::Listed {
                items: items.into_iter().map(Into::into).collect(),
            },
            view_models::ListingView::Unknown { problem } => Self::Unknown { problem },
        }
    }
}

/// A commit on a session's branch that a cut loses.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CommitView {
    /// The abbreviated hash.
    pub id: String,
    pub subject: String,
}

impl From<view_models::CommitView> for CommitView {
    fn from(view: view_models::CommitView) -> Self {
        Self {
            id: view.id,
            subject: view.subject,
        }
    }
}

/// What cutting a session removed, and what it couldn't.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CutView {
    pub session: String,
    pub removed: Vec<OwnedView>,
    /// Empty when the cut removed everything, and the session with it; otherwise the
    /// session stays, stopped and broken, and cutting it again retries these.
    pub left: Vec<LeftView>,
    /// The session's branch, which the cut left: Dailies didn't create it.
    pub kept_branch: Option<String>,
}

impl From<view_models::CutView> for CutView {
    fn from(view: view_models::CutView) -> Self {
        Self {
            session: view.session,
            removed: view.removed.into_iter().map(Into::into).collect(),
            left: view.left.into_iter().map(Into::into).collect(),
            kept_branch: view.kept_branch,
        }
    }
}

/// Whether a cut runs the session's `before_delete` hooks first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum BeforeDelete {
    Run,
    /// As when they failed and the user chose to cut anyway.
    Skip,
}

impl From<BeforeDelete> for api::BeforeDelete {
    fn from(before_delete: BeforeDelete) -> Self {
        match before_delete {
            BeforeDelete::Run => Self::Run,
            BeforeDelete::Skip => Self::Skip,
        }
    }
}
