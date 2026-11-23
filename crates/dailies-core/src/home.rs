//! `$DAILIES_HOME`: the one directory Dailies writes to at run time, `~/.dailies` unless
//! `DAILIES_HOME` says otherwise (architecture §3).

use std::ffi::OsString;
use std::fs::DirBuilder;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::{env, io};

use dailies_domain::naming::{ProjectName, SessionSlug};

/// Where the store, the host lock, the control token, the certificate authority and the
/// worktrees live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailiesHome {
    root: PathBuf,
}

impl DailiesHome {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `$DAILIES_HOME` if it is set, otherwise `~/.dailies`. A relative `DAILIES_HOME` is
    /// taken from the current directory, so a host and its clients started in different
    /// directories still agree on it.
    pub fn from_env() -> Result<Self, HomeError> {
        Self::from_vars(|name| env::var_os(name))
    }

    /// [`from_env`](Self::from_env), with the variables `var` reads, such as the host's
    /// (see `HostEnv`). Without `HOME` among them, the home directory is the user's.
    pub(crate) fn from_vars(var: impl Fn(&str) -> Option<OsString>) -> Result<Self, HomeError> {
        let set = |name| var(name).filter(|value: &OsString| !value.is_empty());
        if let Some(root) = set("DAILIES_HOME") {
            let root = std::path::absolute(PathBuf::from(root)).map_err(HomeError::Resolve)?;
            return Ok(Self::new(root));
        }
        let home = set("HOME")
            .map(PathBuf::from)
            .or_else(env::home_dir)
            .ok_or(HomeError::NoHomeDirectory)?;
        Ok(Self::new(home.join(".dailies")))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Held by the running host; also tells clients where its control endpoint is.
    pub(crate) fn lock_file(&self) -> PathBuf {
        self.root.join("host.lock")
    }

    /// The per-install token clients send to the control endpoint (NF-7).
    pub(crate) fn token_file(&self) -> PathBuf {
        self.root.join("token")
    }

    /// The local certificate authority's certificate and private key (EN-6).
    pub(crate) fn ca_dir(&self) -> PathBuf {
        self.root.join("ca")
    }

    /// Session hosts' certificates and private keys, for dev servers (EN-6).
    pub(crate) fn certs_dir(&self) -> PathBuf {
        self.root.join("certs")
    }

    /// Dailies' router for PHP's built-in server, `{{laravel.router}}` (EN-15).
    pub(crate) fn laravel_router(&self) -> PathBuf {
        self.root.join("laravel").join("router.php")
    }

    pub(crate) fn store_file(&self) -> PathBuf {
        self.root.join("dailies.db")
    }

    /// Where a worktree session's worktree goes (SE-11).
    pub(crate) fn worktree(&self, project: &ProjectName, slug: &SessionSlug) -> PathBuf {
        self.project_worktrees(project).join(slug.as_str())
    }

    /// The folder holding `project`'s worktrees.
    pub(crate) fn project_worktrees(&self, project: &ProjectName) -> PathBuf {
        self.root.join("worktrees").join(project.as_str())
    }

    /// The same home with its path resolved: no symbolic links, `.` or `..`. It has to
    /// exist.
    pub(crate) fn canonical(&self) -> io::Result<Self> {
        self.root.canonicalize().map(Self::new)
    }

    /// Creates the directory, readable by its owner only, if it doesn't exist yet.
    pub(crate) fn create(&self) -> io::Result<()> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.root)
    }
}

/// Why `DAILIES_HOME` couldn't be worked out.
#[derive(Debug, thiserror::Error)]
pub enum HomeError {
    #[error("could not resolve DAILIES_HOME")]
    Resolve(#[source] io::Error),
    #[error("could not find the home directory: set HOME or DAILIES_HOME")]
    NoHomeDirectory,
}
