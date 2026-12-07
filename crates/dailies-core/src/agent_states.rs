//! Each session's agent state (AG-5) and hook token, for the last launch of its agent. Kept
//! in memory only: agents don't outlive the host.
//!
//! A launch starts in its launch state. Its hooks or its guesses change the state while it
//! runs; when it exits on its own the state becomes `done` or `error` and stays, and its
//! hook token is refused. When Dailies stops it, the session has no agent state and the
//! token is refused too. Every change is published on the event bus, and only a change.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use dailies_domain::agent::{AgentState, SourcedState};
use dailies_domain::events::{AgentChange, AgentEvent};
use dailies_domain::naming::SessionRef;
use dailies_domain::session::SessionId;
use dailies_domain::terminal::TerminalExit;

use crate::events::EventBus;
use crate::proxy::auth::Token;

/// One launch of a session's agent, told apart from the session's earlier and later ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LaunchId(u64);

/// The launch whose hook token a hook request presented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HookLaunch {
    pub(crate) session: SessionId,
    pub(crate) launch: LaunchId,
}

/// Every session's agent state. Cheap to clone; clones share the states.
#[derive(Debug, Clone)]
pub(crate) struct AgentStates {
    launches: Arc<Mutex<Launches>>,
    events: EventBus,
}

#[derive(Debug, Default)]
struct Launches {
    by_session: HashMap<SessionId, Launch>,
    next: u64,
}

#[derive(Debug)]
struct Launch {
    id: LaunchId,
    session: SessionRef,
    state: SourcedState,
    /// When it entered `state`.
    since: Instant,
    /// The hook token, while the launch runs and has hooks.
    token: Option<Token>,
}

impl AgentStates {
    pub(crate) fn new(events: EventBus) -> Self {
        Self {
            launches: Arc::default(),
            events,
        }
    }

    /// Records a new launch of the agent of the session `id`, which `reference` names, in
    /// `state`, with `token` when it has hooks. It replaces the session's earlier launch.
    pub(crate) fn launched(
        &self,
        id: SessionId,
        reference: &SessionRef,
        state: SourcedState,
        token: Option<Token>,
    ) -> LaunchId {
        let mut launches = self.lock();
        let launch = LaunchId(launches.next);
        launches.next += 1;
        let earlier = launches.by_session.insert(
            id,
            Launch {
                id: launch,
                session: reference.clone(),
                state,
                since: Instant::now(),
                token,
            },
        );
        if earlier.is_none_or(|earlier| earlier.state != state) {
            self.publish(reference, Some(state));
        }
        launch
    }

    /// The agent of `launch` is in `state` now, from the same source.
    pub(crate) fn update(&self, id: SessionId, launch: LaunchId, state: AgentState) {
        let mut launches = self.lock();
        let Some(current) = launches.by_session.get_mut(&id) else {
            return;
        };
        if current.id != launch || current.state.state == state {
            return;
        }
        current.state.state = state;
        current.since = Instant::now();
        let (session, changed) = (current.session.clone(), current.state);
        self.publish(&session, Some(changed));
    }

    /// The agent of `launch` exited on its own: it is done or in error, and its hook token
    /// is refused from now on. Nothing changes when Dailies stopped it, or it launched
    /// again since.
    pub(crate) fn exited(&self, id: SessionId, launch: LaunchId, exit: &TerminalExit) {
        if let Some(current) = self.lock().by_session.get_mut(&id)
            && current.id == launch
        {
            current.token = None;
        }
        self.update(id, launch, AgentState::after_exit(exit));
    }

    /// Dailies is stopping the agent of the session `id`: it has no agent state any more.
    pub(crate) fn clear(&self, id: SessionId) {
        let cleared = self.lock().by_session.remove(&id);
        if let Some(cleared) = cleared {
            self.publish(&cleared.session, None);
        }
    }

    /// The host is stopping every agent.
    pub(crate) fn clear_all(&self) {
        let cleared: Vec<Launch> = self
            .lock()
            .by_session
            .drain()
            .map(|(_, launch)| launch)
            .collect();
        for launch in cleared {
            self.publish(&launch.session, None);
        }
    }

    /// The agent state of the session `id`, if it has one.
    pub(crate) fn state(&self, id: SessionId) -> Option<SourcedState> {
        self.lock().by_session.get(&id).map(|launch| launch.state)
    }

    /// Each session whose agent needs input, oldest first by when it entered that state.
    pub(crate) fn needing_input(&self) -> Vec<SessionId> {
        let mut waiting: Vec<(Instant, SessionId)> = self
            .lock()
            .by_session
            .iter()
            .filter(|(_, launch)| launch.state.state == AgentState::NeedsInput)
            .map(|(session, launch)| (launch.since, *session))
            .collect();
        waiting.sort_unstable();
        waiting.into_iter().map(|(_, session)| session).collect()
    }

    /// The running launch of the agent of the session `reference` names, if `presented` is
    /// its hook token.
    pub(crate) fn hook_launch(
        &self,
        reference: &SessionRef,
        presented: &str,
    ) -> Option<HookLaunch> {
        self.lock()
            .by_session
            .iter()
            .find(|(_, launch)| launch.session == *reference)
            .filter(|(_, launch)| {
                launch
                    .token
                    .as_ref()
                    .is_some_and(|token| token.matches(presented))
            })
            .map(|(session, launch)| HookLaunch {
                session: *session,
                launch: launch.id,
            })
    }

    /// `launch` is its session's last launch, and still runs: Dailies hasn't stopped it, it
    /// hasn't exited, and the agent hasn't launched again since.
    pub(crate) fn is_running(&self, launch: HookLaunch) -> bool {
        self.lock()
            .by_session
            .get(&launch.session)
            .is_some_and(|current| current.id == launch.launch && current.token.is_some())
    }

    fn publish(&self, session: &SessionRef, state: Option<SourcedState>) {
        self.events.publish(AgentEvent {
            session: session.clone(),
            change: AgentChange::StateChanged(state),
        });
    }

    fn lock(&self) -> MutexGuard<'_, Launches> {
        self.launches.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
