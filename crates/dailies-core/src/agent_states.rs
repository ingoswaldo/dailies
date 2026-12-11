//! Each session's agent state (AG-5) and hook token, for the last launch of its agent. Kept
//! in memory only: agents don't outlive the host.
//!
//! A launch starts in its launch state. Its hooks or its guesses change the state while it
//! runs. A launch whose state is guessed but that has hooks, as Codex's, is guessed until
//! its hooks first report a state: from then on they own it, with the source `Hooks`, and
//! guesses change nothing. When it exits on its own the state becomes `done` or `error`
//! and stays, and its hook token is refused. When Dailies stops it, the session has no
//! agent state and the token is refused too. Every change is published on the event bus, and only a change.
//!
//! A launch is registered as starting before its agent runs, so its hook token is taken
//! from the agent's first moment. What its hooks report while it starts is kept until it
//! is recorded as launched, which replaces the session's earlier launch, or dropped with
//! it when it never starts, leaving the earlier launch as it was.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use dailies_domain::agent::{AgentHooks, AgentState, ConversationId, SourcedState, StateSource};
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
    /// Each session's launch that is starting: its agent may run, but it isn't recorded as
    /// launched yet.
    starting: HashMap<SessionId, Starting>,
    next: u64,
}

impl Launches {
    /// `launch`, if it is the session `id`'s starting launch.
    fn starting_mut(&mut self, id: SessionId, launch: LaunchId) -> Option<&mut Starting> {
        self.starting
            .get_mut(&id)
            .filter(|starting| starting.id == launch)
    }

    /// Takes `launch` out of the launches starting, if it is the session `id`'s.
    fn take_starting(&mut self, id: SessionId, launch: LaunchId) -> Option<Starting> {
        self.starting_mut(id, launch)?;
        self.starting.remove(&id)
    }
}

#[derive(Debug)]
struct Starting {
    id: LaunchId,
    session: SessionRef,
    hooks: Option<LaunchHooks>,
    /// The last state its hooks reported while it started.
    reported: Option<AgentState>,
    /// The last conversation its hooks reported while it started.
    conversation: Option<ConversationId>,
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

    /// Registers a new launch of the agent of the session `id`, which `reference` names,
    /// with its `hooks` when it has some, before its agent runs: its hook token is taken
    /// from now on. The session's earlier launch stays as it is until this one is
    /// [`launched`](Self::launched), or [`abandoned`](Self::abandoned).
    pub(crate) fn starting(
        &self,
        id: SessionId,
        reference: &SessionRef,
        hooks: Option<LaunchHooks>,
    ) -> LaunchId {
        let mut launches = self.lock();
        let launch = LaunchId(launches.next);
        launches.next += 1;
        launches.starting.insert(
            id,
            Starting {
                id: launch,
                session: reference.clone(),
                hooks,
                reported: None,
                conversation: None,
            },
        );
        launch
    }

    /// Records that `launch`, starting for the session `id`, launched in `state`, or in
    /// the state its hooks reported since it started. It replaces the session's earlier
    /// launch. Nothing changes when it is no longer starting.
    pub(crate) fn launched(&self, id: SessionId, launch: LaunchId, state: SourcedState) {
        let mut launches = self.lock();
        let Some(starting) = launches.take_starting(id, launch) else {
            return;
        };
        let state = starting.reported.map_or(state, |state| SourcedState {
            state,
            source: StateSource::Hooks,
        });
        let (hooks, token) = starting
            .hooks
            .map(|hooks| (hooks.kind, hooks.token))
            .unzip();
        let earlier = launches.by_session.insert(
            id,
            Launch {
                id: launch,
                session: starting.session.clone(),
                state,
                since: Instant::now(),
                hooks,
                token,
            },
        );
        if earlier.is_none_or(|earlier| earlier.state != state) {
            self.publish(&starting.session, Some(state));
        }
    }

    /// `launch`, starting for the session `id`, never started: its hook token is refused,
    /// and the session's earlier launch stays as it was.
    pub(crate) fn abandoned(&self, id: SessionId, launch: LaunchId) {
        self.lock().take_starting(id, launch);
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
        if let Some(starting) = self.lock().starting_mut(id, launch) {
            starting.reported = Some(state);
            return;
        }
        self.change(id, launch, |_| {
            Some(SourcedState {
                state,
                source: StateSource::Hooks,
            })
        });
    }

    /// Keeps `conversation`, which the hooks of `launch`, starting for the session `id`,
    /// report its agent is in, so the store write that records its launch writes this
    /// conversation instead of the one it launched in. Call it inside the store call that
    /// writes `conversation`, so the two writes can't cross. Nothing is kept once `launch`
    /// is no longer starting.
    pub(crate) fn keep_starting_conversation(
        &self,
        id: SessionId,
        launch: LaunchId,
        conversation: &ConversationId,
    ) {
        if let Some(starting) = self.lock().starting_mut(id, launch) {
            starting.conversation = Some(conversation.clone());
        }
    }

    /// The conversation kept for `launch`, starting for the session `id`, if its hooks
    /// reported one since it started.
    pub(crate) fn kept_starting_conversation(
        &self,
        id: SessionId,
        launch: LaunchId,
    ) -> Option<ConversationId> {
        self.lock()
            .starting_mut(id, launch)
            .and_then(|starting| starting.conversation.clone())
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

    /// The running or starting launch of the agent of the session `reference` names, if
    /// `presented` is its hook token.
    pub(crate) fn hook_launch(
        &self,
        reference: &SessionRef,
        presented: &str,
    ) -> Option<HookLaunch> {
        let launches = self.lock();
        let starting = launches.starting.iter().find_map(|(session, starting)| {
            let hooks = starting.hooks.as_ref()?;
            (starting.session == *reference && hooks.token.matches(presented)).then_some(
                HookLaunch {
                    session: *session,
                    launch: starting.id,
                    hooks: hooks.kind,
                },
            )
        });
        starting.or_else(|| {
            launches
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
        })
    }

    /// `launch` is its session's last launch, and starts or still runs: Dailies hasn't
    /// stopped it, it hasn't exited, and the agent hasn't launched again since.
    pub(crate) fn is_running(&self, launch: HookLaunch) -> bool {
        let launches = self.lock();
        let is_starting = launches
            .starting
            .get(&launch.session)
            .is_some_and(|starting| starting.id == launch.launch);
        is_starting
            || launches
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

#[cfg(test)]
mod tests {
    use dailies_domain::events::Event;
    use tokio::sync::broadcast::Receiver;

    use super::*;

    const SESSION: SessionId = SessionId(1);

    fn reference() -> SessionRef {
        "shop/feat-x".parse().unwrap()
    }

    fn claude_code_hooks() -> (LaunchHooks, String) {
        let token = Token::generate().unwrap();
        let secret = token.secret().to_owned();
        (
            LaunchHooks {
                kind: AgentHooks::ClaudeCode,
                token,
            },
            secret,
        )
    }

    fn hooks(state: AgentState) -> SourcedState {
        SourcedState {
            state,
            source: StateSource::Hooks,
        }
    }

    /// The agent states published since the last call.
    fn published(events: &mut Receiver<Event>) -> Vec<Option<SourcedState>> {
        let mut states = Vec::new();
        while let Ok(event) = events.try_recv() {
            if let Event::Agent(AgentEvent {
                change: AgentChange::StateChanged(state),
                ..
            }) = event
            {
                states.push(state);
            }
        }
        states
    }

    /// A session whose agent launched and was told it is done, with the token it launched
    /// with.
    fn done_launch(states: &AgentStates) -> String {
        let (launch_hooks, secret) = claude_code_hooks();
        let launch = states.starting(SESSION, &reference(), Some(launch_hooks));
        states.launched(SESSION, launch, hooks(AgentState::Working));
        states.reported(SESSION, launch, AgentState::Done);
        secret
    }

    #[test]
    fn the_token_of_a_starting_launch_is_taken_before_it_is_recorded() {
        let states = AgentStates::new(EventBus::new());
        let (launch_hooks, secret) = claude_code_hooks();

        let launch = states.starting(SESSION, &reference(), Some(launch_hooks));

        let taken = states.hook_launch(&reference(), &secret).unwrap();
        assert_eq!(taken.launch, launch);
        assert!(states.is_running(taken));
    }

    #[test]
    fn a_launch_that_never_starts_leaves_the_earlier_one_as_it_was() {
        let events = EventBus::new();
        let states = AgentStates::new(events.clone());
        let earlier = done_launch(&states);
        let earlier_launch = states.hook_launch(&reference(), &earlier);
        let mut published_events = events.subscribe();
        let (launch_hooks, secret) = claude_code_hooks();

        let launch = states.starting(SESSION, &reference(), Some(launch_hooks));
        states.reported(SESSION, launch, AgentState::NeedsInput);
        states.abandoned(SESSION, launch);

        assert_eq!(states.state(SESSION), Some(hooks(AgentState::Done)));
        assert_eq!(states.hook_launch(&reference(), &earlier), earlier_launch);
        assert_eq!(states.hook_launch(&reference(), &secret), None);
        assert_eq!(published(&mut published_events), []);
    }

    #[test]
    fn a_state_reported_while_starting_is_published_once_the_launch_is_recorded() {
        let events = EventBus::new();
        let states = AgentStates::new(events.clone());
        done_launch(&states);
        let mut published_events = events.subscribe();
        let (launch_hooks, _) = claude_code_hooks();

        let launch = states.starting(SESSION, &reference(), Some(launch_hooks));
        states.reported(SESSION, launch, AgentState::Working);
        assert_eq!(states.state(SESSION), Some(hooks(AgentState::Done)));
        assert_eq!(published(&mut published_events), []);
        states.launched(SESSION, launch, hooks(AgentState::NeedsInput));

        assert_eq!(states.state(SESSION), Some(hooks(AgentState::Working)));
        assert_eq!(
            published(&mut published_events),
            [Some(hooks(AgentState::Working))]
        );
    }

    #[test]
    fn a_conversation_reported_while_starting_is_kept_for_its_launch_only() {
        let states = AgentStates::new(EventBus::new());
        let (launch_hooks, secret) = claude_code_hooks();
        let launch = states.starting(SESSION, &reference(), Some(launch_hooks));
        let taken = states.hook_launch(&reference(), &secret).unwrap();
        let conversation = ConversationId::from_random([7; 16]);

        states.keep_starting_conversation(taken.session, taken.launch, &conversation);

        assert_eq!(
            states.kept_starting_conversation(SESSION, launch),
            Some(conversation)
        );
        let (later_hooks, _) = claude_code_hooks();
        let later = states.starting(SESSION, &reference(), Some(later_hooks));
        assert_eq!(states.kept_starting_conversation(SESSION, later), None);
    }
}
