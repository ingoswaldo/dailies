//! The event bus (architecture §4.10, §6): what happens in the host as it runs, for every
//! shell and test that subscribes. A subscriber that falls behind misses the oldest events
//! instead of holding up the actors that publish them.

use dailies_domain::events::ProcessEvent;
use tokio::sync::broadcast;

/// Events kept for a subscriber that hasn't read them yet.
const BACKLOG: usize = 256;

/// Where actors publish what happened.
#[derive(Debug, Clone)]
pub(crate) struct EventBus(broadcast::Sender<ProcessEvent>);

impl EventBus {
    pub(crate) fn new() -> Self {
        Self(broadcast::Sender::new(BACKLOG))
    }

    pub(crate) fn publish(&self, event: ProcessEvent) {
        // Fails only when nobody subscribes, and then nobody misses it.
        let _ = self.0.send(event);
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<ProcessEvent> {
        self.0.subscribe()
    }
}
