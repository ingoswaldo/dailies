//! Start a session's agent in its agent terminal (SE-10, SE-12, AG-2): with its agent
//! definition as it is now, in the session's worktree, with the host's variables and an
//! xterm's. Only the first launch gets the first prompt.

use std::path::PathBuf;

use dailies_agents::detect;
use dailies_agents::pty::PtyCommand;
use dailies_agents::runner::AgentRunner;
use dailies_domain::agent::{AgentDefinition, AgentKey};
use dailies_domain::events::{AgentChange, AgentEvent};
use dailies_domain::naming::SessionRef;
use dailies_domain::session::SetupState;
use tracing::info;

use crate::api::{ApiError, all_agents};
use crate::app::Core;
use crate::store::SessionRecord;
use crate::view_models::SessionStatus;

/// What an agent's terminal tells it about itself, on top of the host's variables.
const TERMINAL_VARIABLES: [(&str, &str); 2] =
    [("TERM", "xterm-256color"), ("COLORTERM", "truecolor")];

/// Starts the agent of the session `reference` names, and returns the session.
pub(crate) async fn start(core: &Core, reference: &SessionRef) -> Result<SessionRecord, ApiError> {
    // Refused before waiting for the workflow lock, which the setup holds until it ends.
    if core.record(reference).await?.row.setup == SetupState::Creating {
        return Err(still_creating(reference));
    }
    let _workflow = core.begin_workflow().await?;
    let record = core.record(reference).await?;
    launch(core, reference, &record).await?;
    core.record(reference).await
}

/// Starts the agent of the session `record` holds, while the caller holds the workflow
/// lock. Refuses unless the session has an agent that isn't running, whose definition
/// still exists and whose command is found, and its status lets an agent run: running,
/// crashing, without processes, or failed, which starts it anyway.
pub(crate) async fn launch(
    core: &Core,
    reference: &SessionRef,
    record: &SessionRecord,
) -> Result<(), ApiError> {
    let session = &record.row;
    let Some(agent) = &session.agent else {
        return Err(ApiError::conflict(format!("{reference} has no agent")));
    };
    match core.status(record) {
        SessionStatus::Running
        | SessionStatus::Crashing
        | SessionStatus::NoProcesses
        | SessionStatus::Failed => {}
        SessionStatus::Creating => return Err(still_creating(reference)),
        SessionStatus::Stopped => {
            return Err(ApiError::conflict(format!(
                "{reference} is stopped; start it first, then its agent"
            )));
        }
        SessionStatus::Broken => {
            return Err(ApiError::conflict(format!(
                "{reference} is broken, so its agent can't start"
            )));
        }
    }
    let is_running = core
        .agent_runners()
        .get(&session.id)
        .is_some_and(|runner| runner.exit().is_none());
    if is_running {
        return Err(ApiError::conflict(format!(
            "the agent of {reference} is already running"
        )));
    }
    let Some(definition) = definition(core, &agent.key).await? else {
        return Err(ApiError::not_found(format!(
            "the agent {} that {reference} uses was removed, so it can't start",
            agent.key
        )));
    };
    let program = find_command(core, &definition).await?;

    let first_prompt = if agent.launched {
        None
    } else {
        agent.first_prompt.as_deref()
    };
    let mut env = core.host_env.vars();
    for (name, value) in TERMINAL_VARIABLES {
        env.insert(name.into(), value.into());
    }
    let command = PtyCommand {
        program,
        arguments: definition
            .launch_arguments(&[], first_prompt)
            .into_iter()
            .skip(1)
            .collect(),
        dir: session.worktree.clone(),
        env,
    };
    let runner = AgentRunner::start(&command).map_err(|error| {
        ApiError::failed(format!("could not start the agent of {reference}"), &error)
    })?;
    if !agent.launched {
        let id = session.id;
        if let Err(error) = core
            .store
            .run(move |store| store.set_agent_launched(id))
            .await
        {
            runner.stop().await;
            return Err(error.into());
        }
    }
    core.agent_runners().insert(session.id, runner.clone());
    info!(session = %reference, agent = %agent.key, "started a session's agent");
    core.events.publish(AgentEvent {
        session: reference.clone(),
        change: AgentChange::Started { pid: runner.pid() },
    });
    let (events, reference) = (core.events.clone(), reference.clone());
    tokio::spawn(async move {
        let exit = runner.exited().await;
        events.publish(AgentEvent {
            session: reference,
            change: AgentChange::Exited(exit),
        });
    });
    Ok(())
}

/// Fails unless `key` names an agent definition whose command is found.
pub(crate) async fn check_detected(core: &Core, key: &AgentKey) -> Result<(), ApiError> {
    let definition = definition(core, key)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("there is no agent {key}")))?;
    find_command(core, &definition).await.map(drop)
}

/// The agent definition `key` names, built in or custom, as it is now.
pub(crate) async fn definition(
    core: &Core,
    key: &AgentKey,
) -> Result<Option<AgentDefinition>, ApiError> {
    let agents = core.store.run(|store| all_agents(store)).await?;
    Ok(agents.into_iter().find(|agent| agent.key == *key))
}

/// Where the agent's command is on the host's `PATH`, or why it can't run.
pub(crate) async fn find_command(
    core: &Core,
    agent: &AgentDefinition,
) -> Result<PathBuf, ApiError> {
    let (command, path) = (agent.command.clone(), core.host_env.path());
    let found = tokio::task::spawn_blocking(move || detect::find(&command, &path))
        .await
        .map_err(|error| ApiError::failed("could not look for the agent", &error))?;
    found.ok_or_else(|| {
        ApiError::conflict(format!(
            "{} isn't detected: its command `{}` isn't found on the PATH the Dailies host \
             runs with",
            agent.name, agent.command
        ))
    })
}

fn still_creating(reference: &SessionRef) -> ApiError {
    ApiError::conflict(format!(
        "{reference} is still being set up; its agent starts once setup is done"
    ))
}
