//! The foreign callback the core pushes its events through (architecture §4.11).

use std::sync::Arc;

use dailies_core::api::Events;
use tokio::task::AbortHandle;

use crate::records::EventView;

/// Receives the host's events.
#[uniffi::export(with_foreign)]
pub trait EventListener: Send + Sync {
    fn on_event(&self, event: EventView);
}

/// A registered [`EventListener`]. Events stop once it is cancelled or dropped, or the host
/// shuts down.
#[derive(Debug, uniffi::Object)]
pub struct Subscription {
    pub(crate) task: AbortHandle,
}

#[uniffi::export]
impl Subscription {
    pub fn cancel(&self) {
        self.task.abort();
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Spawns, on the current runtime, the task that hands each of `events` to `listener`.
pub(crate) fn forward(mut events: Events, listener: Arc<dyn EventListener>) -> AbortHandle {
    tokio::spawn(async move {
        while let Some(event) = events.next().await {
            listener.on_event(event.into());
        }
    })
    .abort_handle()
}
