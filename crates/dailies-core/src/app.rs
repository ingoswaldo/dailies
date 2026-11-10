//! Wiring (architecture §4.10): the [`Core`] the host builds at startup, holding the store,
//! the proxy's routes and certificates, the running environments and the sessions' agents.
//! Its public methods live in `api/`; `workflows/` use its parts.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use dailies_agents::runner::AgentRunner;
use dailies_domain::session::SessionId;
use tokio::sync::{MutexGuard, watch};

use crate::DailiesHome;
use crate::api::{ApiError, ErrorKind};
use crate::events::EventBus;
use crate::host::env::HostEnv;
use crate::procs::ProcessGroup;
use crate::proxy::Routes;
use crate::proxy::ca::Certificates;
use crate::store::SharedStore;

/// What shells and the CLI (through the control endpoint) call to act on projects and
/// sessions. The host owns the only one.
#[derive(Debug)]
pub struct Core {
    pub(crate) home: DailiesHome,
    pub(crate) store: SharedStore,
    pub(crate) routes: Routes,
    /// The certificates the proxy serves, one per session host.
    pub(crate) certificates: Certificates,
    /// The port the proxy listens on, for session URLs.
    pub(crate) proxy_port: u16,
    /// The variables every program the core starts runs with.
    pub(crate) host_env: HostEnv,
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
    agents: Mutex<HashMap<SessionId, AgentRunner>>,
    /// True once the host has started to stop.
    stopping: watch::Sender<bool>,
}

impl Core {
    pub(crate) fn new(
        home: DailiesHome,
        store: SharedStore,
        routes: Routes,
        certificates: Certificates,
        proxy_port: u16,
        host_env: HostEnv,
    ) -> Self {
        Self {
            home,
            store,
            routes,
            certificates,
            proxy_port,
            host_env,
            events: EventBus::new(),
            workflows: tokio::sync::Mutex::new(()),
            environments: Mutex::new(HashMap::new()),
            agents: Mutex::new(HashMap::new()),
            stopping: watch::Sender::new(false),
        }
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
    ) -> std::sync::MutexGuard<'_, HashMap<SessionId, AgentRunner>> {
        self.agents.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stops the agent of `session`, if it runs, and forgets it with its scrollback.
    pub(crate) async fn stop_agent_of(&self, session: SessionId) {
        let agent = self.agent_runners().remove(&session);
        if let Some(agent) = agent {
            agent.stop().await;
        }
    }

    /// Stops the core for the host's shutdown: a setup in progress gives up and stops what
    /// it started, then every session's agent stops, then every session's processes, each
    /// all at once.
    pub(crate) async fn stop(&self) {
        self.stopping.send_replace(true);
        let _workflow = self.workflows.lock().await;
        let agents: Vec<AgentRunner> = self
            .agent_runners()
            .drain()
            .map(|(_, agent)| agent)
            .collect();
        let mut stopping = tokio::task::JoinSet::new();
        for agent in agents {
            stopping.spawn(async move {
                agent.stop().await;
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
