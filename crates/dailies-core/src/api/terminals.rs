//! A session's agent and its agent terminal (SE-10, AG-2): starting and stopping the agent,
//! viewers that read the terminal's output, type into it and resize it, and the hook events
//! that report the agent's state (AG-5). Viewers are for shells in the host's process
//! only; the control endpoint serves start and stop, and the agent's hooks.

use dailies_agents::hooks;
use dailies_agents::pty::TerminalSize;
use dailies_agents::runner::{TerminalChunk, TerminalRunner, Viewer};
use dailies_domain::naming::SessionRef;

use super::{ApiError, Core, ErrorKind, parse};
use crate::agent_states::HookLaunch;
use crate::view_models::{SessionView, TerminalOutputView};
use crate::workflows::agent;

impl Core {
    /// Starts the agent of the session `reference` (`<project>/<slug>`) names, with its
    /// agent definition as it is now. Its first launch gets the session's first prompt;
    /// later ones get none. Refused while its agent runs, when it has none, and when its
    /// agent definition was removed or its command isn't found; and while a worktree
    /// session is being set up, stopped or broken. A worktree session whose setup failed
    /// starts it anyway; a single session starts it whenever it isn't running.
    pub async fn start_agent(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let entry = agent::start(self, &reference).await?;
        Ok(self.entry_view(&entry))
    }

    /// Stops the agent of the session `reference` names: SIGHUP, then SIGKILL after a
    /// grace period. A worktree session's environment keeps running, a single session
    /// stays until it is ended, and the agent terminal keeps its output; the agent has no
    /// agent state any more. Refused when the agent isn't running.
    pub async fn stop_agent(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let entry = self.entry(&reference).await?;
        let runner = self.agent_runners().get(&entry.id()).cloned();
        match runner {
            Some(runner) if runner.exit().is_none() => {
                self.agent_states.clear(entry.id());
                runner.stop().await;
            }
            _ if entry.agent().is_none() => {
                return Err(ApiError::conflict(format!("{reference} has no agent")));
            }
            _ => {
                return Err(ApiError::conflict(format!(
                    "the agent of {reference} isn't running"
                )));
            }
        }
        Ok(self.entry_view(&entry))
    }

    /// A new viewer of the agent terminal of the session `reference` names: its output so
    /// far, then its live output, then the agent's exit. Refused when its agent hasn't
    /// started since the session's environment last started.
    pub async fn attach_terminal(&self, reference: &str) -> Result<Terminal, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let entry = self.entry(&reference).await?;
        let runner = self.agent_runners().get(&entry.id()).cloned();
        let Some(runner) = runner else {
            return Err(ApiError::conflict(if entry.agent().is_none() {
                format!("{reference} has no agent")
            } else {
                format!("the agent of {reference} hasn't started")
            }));
        };
        Ok(Terminal {
            viewer: runner.attach(),
            input: TerminalInput { runner },
        })
    }
}

impl Core {
    /// The running launch of the agent of the session `reference` names, if `presented`
    /// is its hook token. Refused as unauthorized otherwise, whatever the reason, so a
    /// caller learns nothing about the session.
    pub(crate) fn hook_launch(
        &self,
        reference: &str,
        presented: &str,
    ) -> Result<HookLaunch, ApiError> {
        reference
            .parse::<SessionRef>()
            .ok()
            .and_then(|reference| self.agent_states.hook_launch(&reference, presented))
            .ok_or_else(|| {
                ApiError::new(
                    ErrorKind::Unauthorized,
                    "the hook token is missing or wrong, or its agent isn't running",
                )
            })
    }

    /// Takes a Claude Code hook event's JSON `input` from the agent of `launch` (AG-5): the
    /// events that say what the agent is doing change its agent state. Anything else,
    /// input that isn't a hook event included, changes nothing.
    pub(crate) fn report_agent_hook(&self, launch: HookLaunch, input: &[u8]) {
        if let Some(state) = hooks::state_after(input) {
            self.agent_states
                .update(launch.session, launch.launch, state);
        }
    }
}

/// One viewer of an agent terminal. Dropping it detaches.
#[derive(Debug)]
pub struct Terminal {
    viewer: Viewer,
    input: TerminalInput,
}

impl Terminal {
    /// The next output, or the agent's exit. The first is the output kept so far, unless
    /// there is none. A viewer that fell far behind is sent a terminal reset and the kept
    /// output again. `None` after the exit.
    pub async fn next(&mut self) -> Option<TerminalOutputView> {
        self.viewer.next().await.map(|chunk| match chunk {
            TerminalChunk::Bytes(bytes) => TerminalOutputView::Bytes(bytes),
            TerminalChunk::Exited(exit) => TerminalOutputView::Exited {
                code: exit.code,
                status: exit.to_string(),
            },
        })
    }

    /// What types into the terminal and resizes it, which can be held apart from it.
    pub fn input(&self) -> TerminalInput {
        self.input.clone()
    }
}

/// Types into an agent terminal and resizes it.
#[derive(Debug, Clone)]
pub struct TerminalInput {
    runner: TerminalRunner,
}

impl TerminalInput {
    /// Sends `bytes` to the agent as typed input. Fails once the agent has exited.
    pub async fn write(&self, bytes: &[u8]) -> Result<(), ApiError> {
        self.runner
            .write(bytes.to_vec())
            .await
            .map_err(|exited| ApiError::conflict(exited.to_string()))
    }

    /// Resizes the terminal to `cols` × `rows` cells. The last resize wins.
    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), ApiError> {
        if cols == 0 || rows == 0 {
            return Err(ApiError::invalid(format!(
                "a terminal can't be {cols} × {rows}"
            )));
        }
        self.runner
            .resize(TerminalSize { cols, rows })
            .map_err(|error| ApiError::failed("could not resize the agent terminal", &error))
    }
}
