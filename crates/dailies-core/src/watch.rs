//! Watching folders for changed files (RV-1), with the `notify` crate: `FSEvents` on macOS,
//! inotify on Linux. It reports which paths changed, a burst at a time; deciding which
//! changes matter is the caller's.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use dailies_domain::session::SessionId;
use notify::event::EventKind;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use tokio::time::Instant;
use tracing::debug;

/// How long without a change ends a burst.
const QUIET: Duration = Duration::from_millis(250);

/// Changes waiting to be read. More than this while a burst is read are dropped: the burst
/// is reported all the same, and it is only the paths that are lost.
const BACKLOG: usize = 1024;

/// The longest a burst lasts, so changes that never stop are still reported about twice a
/// second.
const LONGEST_BURST: Duration = Duration::from_millis(500);

/// Folders being watched. Dropping it stops watching.
#[derive(Debug)]
pub(crate) struct FolderWatch {
    /// Kept for as long as the watch: dropping it stops the OS's watch.
    _watcher: RecommendedWatcher,
    changes: mpsc::Receiver<Vec<PathBuf>>,
}

impl FolderWatch {
    /// Watches each of `folders`, with what is in its subfolders too when it is recursive.
    /// Fails when the OS refuses one.
    pub(crate) fn start(folders: &[(&Path, Recursion)]) -> Result<Self, notify::Error> {
        let (sender, changes) = mpsc::channel(BACKLOG);
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| match event {
                // Reading a file changes nothing.
                Ok(event) if matches!(event.kind, EventKind::Access(_)) => {}
                Ok(event) => {
                    // Fails when the backlog is full, which the burst being read covers, or
                    // once the watch is being dropped.
                    let _ = sender.try_send(event.paths);
                }
                Err(error) => debug!(%error, "the file watcher reported an error"),
            })?;
        for (folder, recursion) in folders {
            let mode = match recursion {
                Recursion::Recursive => RecursiveMode::Recursive,
                Recursion::Flat => RecursiveMode::NonRecursive,
            };
            watcher.watch(folder, mode)?;
        }
        Ok(Self {
            _watcher: watcher,
            changes,
        })
    }

    /// The paths that changed in the next burst: waits for a change, then until changes
    /// stop for a moment, or have gone on for half a second. Paths may repeat.
    pub(crate) async fn next_burst(&mut self) -> Option<Vec<PathBuf>> {
        let mut paths = self.changes.recv().await?;
        let longest = Instant::now() + LONGEST_BURST;
        loop {
            let until = (Instant::now() + QUIET).min(longest);
            match tokio::time::timeout_at(until, self.changes.recv()).await {
                Ok(Some(more)) => paths.extend(more),
                Ok(None) | Err(_) => return Some(paths),
            }
        }
    }
}

/// Whether a watched folder's subfolders are watched too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Recursion {
    Recursive,
    Flat,
}

/// The task watching each session's checkout. Never held across an `.await`.
#[derive(Debug, Default)]
pub(crate) struct Watches(Mutex<HashMap<SessionId, AbortHandle>>);

impl Watches {
    /// `task` watches the checkout of `session` from now on, in place of any before it.
    pub(crate) fn insert(&self, session: SessionId, task: AbortHandle) {
        if let Some(before) = self.lock().insert(session, task) {
            before.abort();
        }
    }

    /// Stops watching the checkout of `session`.
    pub(crate) fn stop(&self, session: SessionId) {
        if let Some(task) = self.lock().remove(&session) {
            task.abort();
        }
    }

    /// Stops watching every checkout.
    pub(crate) fn stop_all(&self) {
        for (_, task) in self.lock().drain() {
            task.abort();
        }
    }

    /// Whether the checkout of `session` is watched.
    pub(crate) fn is_watching(&self, session: SessionId) -> bool {
        self.lock()
            .get(&session)
            .is_some_and(|task| !task.is_finished())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, AbortHandle>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
