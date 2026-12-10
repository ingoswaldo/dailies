//! Each session's agent state (AG-5) and hook token, for the last launch of its agent. Kept
//! in memory only: agents don't outlive the host.
//!
//! A launch starts in its launch state. Its hooks or its guesses change the state while it
//! runs. A launch whose state is guessed but that has hooks, as Codex's, is guessed until
//! its hooks first report a state: from then on they own it, with the source `Hooks`, and
//! guesses change nothing. When it exits on its own the state becomes `done` or `error`
//! and stays, and its hook token is refused. When Dailies stops it, the session has no
//! agent state and the token is refused too. Every change is published on the event bus, and only a change.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use dailies_domain::agent::{AgentHooks, AgentState, SourcedState, StateSource};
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
    /// The hooks it was launched with, which say what its hook events mean.
    pub(crate) hooks: AgentHooks,
}

/// The hooks a launch was given, and its hook token.
#[derive(Debug)]
pub(crate) struct LaunchHooks {
    pub(crate) kind: AgentHooks,
    pub(crate) token: Token,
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
    /// The hooks it was launched with, if any.
    hooks: Option<AgentHooks>,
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
    /// `state`, with its `hooks` when it has some. It replaces the session's earlier
    /// launch.
    pub(crate) fn launched(
        &self,
        id: SessionId,
        reference: &SessionRef,
        state: SourcedState,
        hooks: Option<LaunchHooks>,
    ) -> LaunchId {
        let (hooks, token) = hooks.map(|hooks| (hooks.kind, hooks.token)).unzip();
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
                hooks,
                token,
            },
        );
        if earlier.is_none_or(|earlier| earlier.state != state) {
            self.publish(reference, Some(state));
        }
        launch
    }

    /// The heuristics guess the agent of `launch` is in `state` now. Nothing changes once
    /// its hooks have reported.
    pub(crate) fn guessed(&self, id: SessionId, launch: LaunchId, state: AgentState) {
        self.change(id, launch, |current| {
            (current.source == StateSource::Guess).then_some(SourcedState { state, ..current })
        });
    }

    /// The hooks of `launch` report its agent is in `state` now: they own its state from
    /// now on.
    pub(crate) fn reported(&self, id: SessionId, launch: LaunchId, state: AgentState) {
        self.change(id, launch, |_| {
            Some(SourcedState {
                state,
                source: StateSource::Hooks,
            })
        });
    }

    /// Whether the hooks of `launch` own its state: it launched with them, or they
    /// reported since. A launch that is no longer its session's last counts as owned, so
    /// whoever guesses for it stops.
    pub(crate) fn is_owned_by_hooks(&self, id: SessionId, launch: LaunchId) -> bool {
        self.lock().by_session.get(&id).is_none_or(|current| {
            current.id != launch || current.state.source == StateSource::Hooks
        })
    }

    /// Changes the state of `launch` to what `next` makes of the current one, if it is
    /// still its session's last and `next` makes a different one.
    fn change(
        &self,
        id: SessionId,
        launch: LaunchId,
        next: impl FnOnce(SourcedState) -> Option<SourcedState>,
    ) {
        let mut launches = self.lock();
        let Some(current) = launches.by_session.get_mut(&id) else {
            return;
        };
        if current.id != launch {
            return;
        }
        let Some(changed) = next(current.state).filter(|changed| *changed != current.state) else {
            return;
        };
        if changed.state != current.state.state {
            current.since = Instant::now();
        }
        current.state = changed;
        let session = current.session.clone();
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
        let state = AgentState::after_exit(exit);
        self.change(id, launch, |current| {
            Some(SourcedState { state, ..current })
        });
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
            .and_then(|(session, launch)| {
                Some(HookLaunch {
                    session: *session,
                    launch: launch.id,
                    hooks: launch.hooks?,
                })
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
