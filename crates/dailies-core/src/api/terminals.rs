//! A session's terminals: its agent's agent terminal (SE-10, AG-2) and its session shell
//! (TN-1). Starting and stopping the agent, opening and ending the shell, viewers that read
//! a terminal's output, type into it and resize it, and the hook events that report the
//! agent's state (AG-5) or its conversation (AG-7). Viewers and the session shell are for
//! shells in the host's process only; the control endpoint serves the agent's start and
//! stop, and its hooks.

use dailies_agents::pty::TerminalSize;
use dailies_agents::runner::{TerminalChunk, TerminalRunner, Viewer};
use dailies_agents::{codex_hooks, hooks};
use dailies_domain::agent::AgentHooks;
use dailies_domain::naming::SessionRef;
use tracing::warn;

use super::{ApiError, Core, ErrorKind, parse};
use crate::agent_states::HookLaunch;
use crate::view_models::{SessionView, TerminalOutputView};
use crate::workflows::agent;
use crate::workflows::shell::{self, Opening};

/// One of a session's terminals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKind {
    /// The agent terminal, where its agent runs.
    Agent,
    /// The session shell.
    Shell,
}

impl Core {
    /// Starts the agent of the session `reference` (`<project>/<slug>`) names, with its
    /// agent definition as it is now. Its first launch gets the session's first prompt;
    /// later ones get none, and resume its current conversation (AG-7) when the agent
    /// definition has a resume argument. Refused while its agent runs, when it has none,
    /// and when its agent definition was removed or its command isn't found; and while a
    /// worktree session is being set up, stopped or broken. A worktree session whose setup
    /// failed starts it anyway; a single session starts it whenever it isn't running.
    pub async fn start_agent(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let entry = agent::start(self, &reference, agent::Start::CurrentConversation).await?;
        Ok(self.entry_view(&entry))
    }

    /// Starts the agent of the session `reference` names in a new conversation, without
    /// resuming, and makes it the session's current one (AG-7). Refused as
    /// [`start_agent`](Self::start_agent) is, so while the agent runs.
    pub async fn start_new_conversation(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let entry = agent::start(self, &reference, agent::Start::NewConversation).await?;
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

    /// Starts the session shell of the session `reference` names, in its checkout, unless
    /// it runs already, which changes nothing. A shell that exited is replaced by a fresh
    /// one, with an empty scrollback. Refused while a worktree session is being set up,
    /// when it is broken, and when its checkout folder is missing.
    pub async fn start_shell(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let entry = shell::open(self, &reference, Opening::KeepRunning).await?;
        Ok(self.entry_view(&entry))
    }

    /// Ends the session shell of the session `reference` names, if it runs, then starts a
    /// fresh one with an empty scrollback. Refused as [`start_shell`](Self::start_shell)
    /// is, and then the running shell is left as it is.
    pub async fn new_shell(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let entry = shell::open(self, &reference, Opening::Fresh).await?;
        Ok(self.entry_view(&entry))
    }

    /// Ends the session shell of the session `reference` names and everything it started:
    /// SIGHUP, then SIGKILL after a grace period. Its output stays. Ending a shell that
    /// isn't running changes nothing.
    pub async fn end_shell(&self, reference: &str) -> Result<SessionView, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let entry = self.entry(&reference).await?;
        self.end_shell_of(entry.id()).await;
        Ok(self.entry_view(&entry))
    }

    /// A new viewer of the terminal `kind` of the session `reference` names: its output so
    /// far, then its live output, then its program's exit. Refused when its agent hasn't
    /// started since the session's environment last started, or its shell since the host
    /// did.
    pub async fn attach_terminal(
        &self,
        reference: &str,
        kind: TerminalKind,
    ) -> Result<Terminal, ApiError> {
        let reference: SessionRef = parse(reference)?;
        let entry = self.entry(&reference).await?;
        let runner = match kind {
            TerminalKind::Agent => self.agent_runners().get(&entry.id()).cloned(),
            TerminalKind::Shell => self
                .shells()
                .get(&entry.id())
                .map(|shell| shell.runner().clone()),
        };
        let Some(runner) = runner else {
            return Err(ApiError::conflict(match kind {
                TerminalKind::Agent if entry.agent().is_none() => {
                    format!("{reference} has no agent")
                }
                TerminalKind::Agent => format!("the agent of {reference} hasn't started"),
                TerminalKind::Shell => format!("the shell of {reference} hasn't started"),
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

    /// Takes a hook event's JSON `input` from the agent of `launch`: the events that say
    /// what the agent is doing, as its own hooks mean them, report its agent state (AG-5),
    /// which its hooks own from then on, and one that reports the
    /// conversation the agent started or resumed makes it the session's current one
    /// (AG-7). Anything else, input that isn't a hook event included, changes nothing.
    pub(crate) async fn report_agent_hook(&self, launch: HookLaunch, input: &[u8]) {
        let state = match launch.hooks {
            AgentHooks::ClaudeCode => hooks::state_after(input),
            AgentHooks::Codex => codex_hooks::state_after(input),
        };
        if let Some(state) = state {
            self.agent_states
                .reported(launch.session, launch.launch, state);
        }
        if let Some(conversation) = hooks::conversation_after(input) {
            // Checked again where the store writes, one call at a time: a launch that ended
            // since its token was checked must not undo its successor's conversation.
            let states = self.agent_states.clone();
            let recorded = self
                .store
                .run(move |store| {
                    if !states.is_running(launch) {
                        return Ok(());
                    }
                    states.keep_starting_conversation(launch.session, launch.launch, &conversation);
                    store.set_agent_conversation(launch.session, &conversation)
                })
                .await;
            if let Err(error) = recorded {
                warn!(
                    session = ?launch.session,
                    %error,
                    "could not record the conversation an agent reported"
                );
            }
        }
    }
}

/// One viewer of a session's terminal. Dropping it detaches.
#[derive(Debug)]
pub struct Terminal {
    viewer: Viewer,
    input: TerminalInput,
}

impl Terminal {
    /// The next output, or its program's exit. The first is the output kept so far, unless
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

/// Types into a session's terminal and resizes it.
#[derive(Debug, Clone)]
pub struct TerminalInput {
    runner: TerminalRunner,
}

impl TerminalInput {
    /// Sends `bytes` to the terminal's program as typed input. Fails once it has exited.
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
            .map_err(|error| ApiError::failed("could not resize the terminal", &error))
    }
}
