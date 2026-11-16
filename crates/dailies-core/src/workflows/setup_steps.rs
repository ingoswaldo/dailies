//! Setup steps (EN-9): each step of a worktree session's setup, recorded in the store as it
//! starts and ends, so the steps survive a host restart, and published on the event bus, so
//! the Environment tab fills in while the session is `creating`. No label or detail holds a
//! credential: commands are shown as the config writes them, never filled in.

use std::time::SystemTime;

use dailies_domain::events::{SetupStepChange, SetupStepEvent};
use dailies_domain::naming::SessionRef;
use dailies_domain::session::SessionId;
use tracing::warn;

use crate::app::Core;

/// The steps of one session's setup, one running at a time.
#[derive(Debug)]
pub(crate) struct SetupSteps {
    session: SessionId,
    reference: SessionRef,
    next: u32,
    running: Option<Running>,
}

/// The step in progress.
#[derive(Debug)]
struct Running {
    position: u32,
    label: String,
    detail: String,
    started_at: SystemTime,
}

impl SetupSteps {
    pub(crate) fn new(session: SessionId, reference: SessionRef) -> Self {
        Self {
            session,
            reference,
            next: 0,
            running: None,
        }
    }

    /// Starts the next step, labelled `label`, doing what `detail` says. The step before
    /// it has to have ended.
    pub(crate) async fn start(&mut self, core: &Core, label: &str, detail: &str) {
        debug_assert!(self.running.is_none(), "a setup step is still running");
        let running = Running {
            position: self.next,
            label: label.to_owned(),
            detail: detail.to_owned(),
            started_at: SystemTime::now(),
        };
        self.next += 1;
        let (session, position, at) = (self.session, running.position, running.started_at);
        let (label, detail) = (label.to_owned(), detail.to_owned());
        let stored = core
            .store
            .run(move |store| store.start_setup_step(session, position, &label, &detail, at))
            .await;
        if let Err(error) = stored {
            warn!(session = %self.reference, %error, "could not record a setup step");
        }
        self.publish(
            core,
            &running,
            SetupStepChange::Started {
                detail: running.detail.clone(),
            },
        );
        self.running = Some(running);
    }

    /// Ends the running step as done, now labelled `label` and saying what it did in
    /// `detail`.
    pub(crate) async fn done(&mut self, core: &Core, label: &str, detail: &str) {
        let Some(mut running) = self.running.take() else {
            return;
        };
        running.label = label.to_owned();
        running.detail = detail.to_owned();
        let finished = SystemTime::now();
        self.store_end(core, &running, finished, None).await;
        let took = finished
            .duration_since(running.started_at)
            .unwrap_or_default();
        self.publish(
            core,
            &running,
            SetupStepChange::Finished {
                detail: running.detail.clone(),
                took,
            },
        );
    }

    /// Ends the running step as failed with `error`. When setup failed between steps, so
    /// none is running, records a failed step of its own, so the failure shows among them.
    pub(crate) async fn fail(&mut self, core: &Core, error: &str) {
        if self.running.is_none() {
            self.start(core, "Setup stopped", "").await;
        }
        let Some(running) = self.running.take() else {
            return;
        };
        self.store_end(core, &running, SystemTime::now(), Some(error))
            .await;
        self.publish(
            core,
            &running,
            SetupStepChange::Failed {
                error: error.to_owned(),
            },
        );
    }

    async fn store_end(&self, core: &Core, running: &Running, at: SystemTime, error: Option<&str>) {
        let (session, position) = (self.session, running.position);
        let (label, detail) = (running.label.clone(), running.detail.clone());
        let error = error.map(str::to_owned);
        let stored = core
            .store
            .run(move |store| {
                store.finish_setup_step(session, position, &label, &detail, at, error.as_deref())
            })
            .await;
        if let Err(error) = stored {
            warn!(session = %self.reference, %error, "could not record a setup step's end");
        }
    }

    fn publish(&self, core: &Core, running: &Running, change: SetupStepChange) {
        core.events.publish(SetupStepEvent {
            session: self.reference.clone(),
            position: running.position,
            label: running.label.clone(),
            change,
        });
    }
}
