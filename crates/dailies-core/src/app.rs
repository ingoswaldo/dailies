//! Wiring (architecture §4.10): the [`Core`] the host builds at startup, holding the store,
//! the proxy's routes and certificates, the running environments, the sessions' agents
//! with their agent states, and their session shells.
//! Its public methods live in `api/`; `workflows/` use its parts.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use dailies_agents::runner::TerminalRunner;
use dailies_domain::session::SessionId;
use tokio::sync::{MutexGuard, watch};

use crate::DailiesHome;
use crate::agent_states::AgentStates;
use crate::api::{ApiError, ErrorKind};
use crate::clean_urls::CleanUrls;
use crate::events::EventBus;
use crate::host::env::HostEnv;
use crate::platform::Platform;
use crate::procs::ProcessGroup;
use crate::proxy::Routes;
use crate::proxy::ca::Certificates;
use crate::session_events::PublishedStatuses;
use crate::store::SharedStore;
use crate::watch::Watches;
use crate::workflows::shell::SessionShell;

/// What shells and the CLI (through the control endpoint) call to act on projects and
/// sessions. The host owns the only one.
#[derive(Debug)]
pub struct Core {
    pub(crate) home: DailiesHome,
    pub(crate) store: SharedStore,
    pub(crate) routes: Routes,
    /// The certificates the proxy serves, one per session host.
    pub(crate) certificates: Certificates,
    /// Clean URLs, and the port session URLs are built with.
    pub(crate) clean_urls: CleanUrls,
    /// Where the control endpoint listens, for agent hooks.
    pub(crate) control_addr: SocketAddr,
    /// The variables every program the core starts runs with.
    pub(crate) host_env: HostEnv,
    /// The system the host runs on, picked as the host starts: it trusts the certificate
    /// authority, detects and opens apps.
    pub(crate) platform: Platform,
    /// Where actors publish what happens, for [`subscribe`](Self::subscribe).
    pub(crate) events: EventBus,
    /// Held by every operation that creates or removes things, one at a time, so two of
    /// them never pick the same name or remove what the other just made. Taken through
    /// [`begin_workflow`](Self::begin_workflow).
    workflows: tokio::sync::Mutex<()>,
    /// The running processes of each session whose environment is up. Never held across
    /// an `.await`.
    environments: Mutex<HashMap<SessionId, ProcessGroup>>,
    /// Each session's agent since it last started, running or exited, with its agent
    /// terminal's scrollback. Never held across an `.await`.
    agents: Mutex<HashMap<SessionId, TerminalRunner>>,
    /// Each session's session shell since it last started in this host run, running or
    /// exited, with its scrollback. Never held across an `.await`; taken after `agents`
    /// when both are.
    shells: Mutex<HashMap<SessionId, SessionShell>>,
    /// Each session's agent state and hook token, for its agent's last launch.
    pub(crate) agent_states: AgentStates,
    /// The status each session was last published in, so only changes are.
    pub(crate) statuses: PublishedStatuses,
    /// The task watching each session's checkout for its changes (RV-1).
    pub(crate) watches: Watches,
    /// True once the host has started to stop.
    stopping: watch::Sender<bool>,
    /// The `Arc` the host holds this core in, for tasks that outlive the call that started
    /// them, such as a setup that goes on after its session was recorded.
    this: Weak<Core>,
}

impl Core {
    #[expect(
        clippy::too_many_arguments,
        reason = "each is one part the host wires the core from, at one call site"
    )]
    pub(crate) fn new(
        home: DailiesHome,
        store: SharedStore,
        routes: Routes,
        certificates: Certificates,
        clean_urls: CleanUrls,
        control_addr: SocketAddr,
        host_env: HostEnv,
        this: Weak<Core>,
    ) -> Self {
        let events = EventBus::new();
        Self {
            home,
            store,
            routes,
            certificates,
            clean_urls,
            control_addr,
            host_env,
            platform: Platform::this_build(),
            agent_states: AgentStates::new(events.clone()),
            events,
            workflows: tokio::sync::Mutex::new(()),
            environments: Mutex::new(HashMap::new()),
            agents: Mutex::new(HashMap::new()),
            shells: Mutex::new(HashMap::new()),
            statuses: PublishedStatuses::default(),
            watches: Watches::default(),
            stopping: watch::Sender::new(false),
            this,
        }
    }

    /// This core, shared, for a task that outlives the call that starts it. Fails only once
    /// the host has dropped it.
    pub(crate) fn shared(&self) -> Result<Arc<Core>, ApiError> {
        self.this
            .upgrade()
            .ok_or_else(|| ApiError::new(ErrorKind::Failed, "the Dailies host has stopped"))
    }

    /// Waits for any other workflow to finish, then lets this one run. Refuses once the host
    /// is stopping, so nothing new starts behind the shutdown.
    pub(crate) async fn begin_workflow(&self) -> Result<MutexGuard<'_, ()>, ApiError> {
        let workflow = self.workflows.lock().await;
        if self.is_stopping() {
            return Err(ApiError::new(
                ErrorKind::Failed,
                "the Dailies host is stopping",
            ));
        }
        Ok(workflow)
    }

    /// The port every session URL is built with now: 443 while clean URLs are on and
    /// Dailies answers there, otherwise the proxy's (EN-6).
    pub(crate) fn url_port(&self) -> u16 {
        self.clean_urls.url_port()
    }

    /// Whether the host has started to stop.
    pub(crate) fn is_stopping(&self) -> bool {
        *self.stopping.borrow()
    }

    /// Resolves once the host has started to stop. Setup steps that wait race this.
    pub(crate) async fn stopped(&self) {
        let mut stopping = self.stopping.subscribe();
        // Fails only once the sender, which `self` owns, is gone.
        let _ = stopping.wait_for(|stopping| *stopping).await;
    }

    /// The running environments, by session.
    pub(crate) fn environments(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<SessionId, ProcessGroup>> {
        self.environments
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Each session's agent, running or exited, by session.
    pub(crate) fn agent_runners(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<SessionId, TerminalRunner>> {
        self.agents.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stops the agent of `session`, if it runs, and forgets it with its scrollback and
    /// its agent state.
    pub(crate) async fn stop_agent_of(&self, session: SessionId) {
        self.agent_states.clear(session);
        let agent = self.agent_runners().remove(&session);
        if let Some(agent) = agent {
            agent.stop().await;
        }
    }

    /// Each session's session shell, running or exited, by session.
    pub(crate) fn shells(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, SessionShell>> {
        self.shells.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends the session shell of `session`, if it runs. Its scrollback stays, with how it
    /// exited.
    pub(crate) async fn end_shell_of(&self, session: SessionId) {
        let shell = self.shells().get(&session).cloned();
        if let Some(shell) = shell {
            shell.end().await;
        }
    }

    /// Ends the session shell of `session`, if it runs, and forgets it with its
    /// scrollback, as the session leaves Dailies.
    pub(crate) async fn remove_shell_of(&self, session: SessionId) {
        let shell = self.shells().remove(&session);
        if let Some(shell) = shell {
            shell.end().await;
        }
    }

    /// Stops the core for the host's shutdown: a setup in progress gives up and stops what
    /// it started, no checkout is watched any more, then every session's agent and session
    /// shell stop, then every session's processes, each all at once.
    pub(crate) async fn stop(&self) {
        self.stopping.send_replace(true);
        let _workflow = self.workflows.lock().await;
        self.clean_urls.stop_resolver();
        self.watches.stop_all();
        self.agent_states.clear_all();
        let agents: Vec<TerminalRunner> = self
            .agent_runners()
            .drain()
            .map(|(_, agent)| agent)
            .collect();
        let shells: Vec<SessionShell> = self.shells().drain().map(|(_, shell)| shell).collect();
        let mut stopping = tokio::task::JoinSet::new();
        for agent in agents {
            stopping.spawn(async move {
                agent.stop().await;
            });
        }
        for shell in shells {
            stopping.spawn(async move {
                shell.end().await;
            });
        }
        stopping.join_all().await;
        let environments: Vec<ProcessGroup> = self
            .environments()
            .drain()
            .map(|(_, group)| group)
            .collect();
        let mut stopping = tokio::task::JoinSet::new();
        for environment in environments {
            stopping.spawn(environment.stop());
        }
        stopping.join_all().await;
    }
}
