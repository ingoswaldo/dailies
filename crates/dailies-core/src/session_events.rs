//! The session events shells keep their lists current with (architecture §6): a session
//! created, a worktree session changing status, cut or kept, and a single session ended. Workflows publish them as they change a session; a
//! session's status also changes as its processes crash and get over it, which
//! [`watch`] follows from the process events.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use dailies_domain::environment::STABLE_RUN;
use dailies_domain::events::{Event, ProcessChange, SessionChange, SessionEvent};
use dailies_domain::naming::SessionRef;
use dailies_domain::session::{SessionId, SessionStatus};
use tokio::sync::broadcast;
use tokio::task::JoinSet;
use tracing::{debug, warn};

use crate::api::ErrorKind;
use crate::app::Core;
use crate::store::{SessionEntry, SessionRecord, SessionRow};
use crate::view_models::session_status;

/// How long after a process starts its session's status is read again: by then, a process
/// that crashed before counts as over it if it still runs.
const RECOVERY_CHECK: Duration = STABLE_RUN.saturating_add(Duration::from_millis(100));

/// The status each session was last published in, and the sessions removed since, so a
/// status read before a cut and published after it is dropped. Each method publishes through its
/// `publish` while it holds the lock, so events about one session go out in order.
#[derive(Debug, Default)]
pub(crate) struct PublishedStatuses(Mutex<Published>);

#[derive(Debug, Default)]
struct Published {
    statuses: HashMap<SessionId, SessionStatus>,
    removed: HashSet<SessionId>,
}

impl PublishedStatuses {
    /// The session `id` was just created, in `status` when it is a worktree session; calls
    /// `publish`.
    fn created(&self, id: SessionId, status: Option<SessionStatus>, publish: impl FnOnce()) {
        let mut published = self.lock();
        published.removed.remove(&id);
        match status {
            Some(status) => published.statuses.insert(id, status),
            None => published.statuses.remove(&id),
        };
        publish();
    }

    /// The session `id` is in `status` now; calls `publish` when that is a change and the
    /// session wasn't cut.
    fn changed(&self, id: SessionId, status: SessionStatus, publish: impl FnOnce()) {
        let mut published = self.lock();
        if !published.removed.contains(&id) && published.statuses.insert(id, status) != Some(status)
        {
            publish();
        }
    }

    /// The session `id` was cut or ended; calls `publish`.
    fn removed(&self, id: SessionId, publish: impl FnOnce()) {
        let mut published = self.lock();
        published.statuses.remove(&id);
        published.removed.insert(id);
        publish();
    }

    fn lock(&self) -> MutexGuard<'_, Published> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Core {
    /// Publishes that the session `row` holds was just created, while its setup runs.
    pub(crate) fn publish_created(&self, row: &SessionRow) {
        self.statuses
            .created(row.id, Some(SessionStatus::Creating), || {
                self.publish_session(row.reference(), SessionChange::Created);
            });
    }

    /// Publishes that the single session `id`, which `reference` names, was just created.
    pub(crate) fn publish_single_created(&self, id: SessionId, reference: &SessionRef) {
        self.statuses.created(id, None, || {
            self.publish_session(reference.clone(), SessionChange::Created);
        });
    }

    /// Publishes the status of the session `record` holds, if it changed since it was last
    /// published. `record` must be fresh from the store.
    pub(crate) fn publish_status(&self, record: &SessionRecord) {
        let status = session_status(record, self.environments().get(&record.row.id));
        self.statuses.changed(record.row.id, status, || {
            self.publish_session(record.row.reference(), SessionChange::StatusChanged(status));
        });
    }

    /// Reads the session `reference` names again and publishes its status if it changed.
    /// A session that is gone, or a single session, which has no status, publishes nothing.
    pub(crate) async fn refresh_status(&self, reference: &SessionRef) {
        match self.entry(reference).await {
            Ok(SessionEntry::Worktree(record)) => self.publish_status(&record),
            Ok(SessionEntry::Single(_)) => {}
            Err(error) if error.kind == ErrorKind::NotFound => {
                debug!(session = %reference, "the session is gone, so it has no status to publish");
            }
            Err(error) => {
                warn!(session = %reference, %error, "could not read a session to publish its status");
            }
        }
    }

    /// Publishes that the session `id`, which `reference` named, was cut and is gone.
    pub(crate) fn publish_cut(&self, id: SessionId, reference: &SessionRef) {
        self.statuses.removed(id, || {
            self.publish_session(reference.clone(), SessionChange::Cut);
        });
    }

    /// Publishes that the session `id`, which `reference` named, was kept and is gone.
    pub(crate) fn publish_kept(&self, id: SessionId, reference: &SessionRef) {
        self.statuses.removed(id, || {
            self.publish_session(reference.clone(), SessionChange::Kept);
        });
    }

    /// Publishes that the single session `id`, which `reference` named, was ended and is
    /// gone.
    pub(crate) fn publish_ended(&self, id: SessionId, reference: &SessionRef) {
        self.statuses.removed(id, || {
            self.publish_session(reference.clone(), SessionChange::Ended);
        });
    }

    fn publish_session(&self, session: SessionRef, change: SessionChange) {
        self.events.publish(SessionEvent { session, change });
    }
}

/// Follows the process events on `core`'s event bus and publishes the status changes they
/// cause: a crash, a process given up on or stopped, a start, and, [`RECOVERY_CHECK`] after
/// a start, getting over a crash. Runs until its task is aborted.
pub(crate) async fn watch(core: Arc<Core>) {
    let mut events = core.events.subscribe();
    let mut later = JoinSet::new();
    loop {
        while later.try_join_next().is_some() {}
        let event = match events.recv().await {
            Ok(event) => event,
            Err(broadcast::error::RecvError::Lagged(missed)) => {
                warn!(
                    missed,
                    "the session status watcher fell behind; statuses update with the next event"
                );
                continue;
            }
            Err(broadcast::error::RecvError::Closed) => return,
        };
        let Event::Process(event) = event else {
            continue;
        };
        core.refresh_status(&event.session).await;
        if let ProcessChange::Started { .. } = event.change {
            let core = Arc::clone(&core);
            later.spawn(async move {
                tokio::time::sleep(RECOVERY_CHECK).await;
                core.refresh_status(&event.session).await;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `changed` published.
    fn publishes(statuses: &PublishedStatuses, status: SessionStatus) -> bool {
        let mut published = false;
        statuses.changed(SessionId(1), status, || published = true);
        published
    }

    #[test]
    fn only_a_change_of_status_is_published() {
        let statuses = PublishedStatuses::default();
        statuses.created(SessionId(1), Some(SessionStatus::Creating), || {});

        assert!(!publishes(&statuses, SessionStatus::Creating));
        assert!(publishes(&statuses, SessionStatus::Running));
        assert!(!publishes(&statuses, SessionStatus::Running));
    }

    /// A status read just before the cut, published just after it, mustn't bring the
    /// session back.
    #[test]
    fn a_cut_session_publishes_no_status_until_its_id_is_created_again() {
        let statuses = PublishedStatuses::default();
        statuses.created(SessionId(1), Some(SessionStatus::Creating), || {});
        statuses.removed(SessionId(1), || {});

        assert!(!publishes(&statuses, SessionStatus::Stopped));

        // SQLite can give a new session the id of the last one deleted.
        statuses.created(SessionId(1), Some(SessionStatus::Creating), || {});
        assert!(publishes(&statuses, SessionStatus::Running));
    }
}
