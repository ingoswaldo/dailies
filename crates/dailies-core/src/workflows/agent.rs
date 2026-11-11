//! Start a session's agent in its agent terminal (SE-10, SE-12, AG-2): with its agent
//! definition as it is now, in the session's worktree, with the host's variables and an
//! xterm's. Only the first launch gets the first prompt.
//!
//! Then follow its agent state (AG-5): an agent with hooks gets the `--settings` that
//! point them at the session's hook route, and a fresh hook token in its environment; every
//! other agent's state is guessed from its terminal as it runs. Either way its exit makes
//! it done or in error.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::time::Instant;

use dailies_agents::heuristics::{Heuristics, Thresholds};
use dailies_agents::pty::PtyCommand;
use dailies_agents::runner::{Activity, AgentRunner};
use dailies_agents::{detect, hooks};
use dailies_domain::agent::{
    AgentDefinition, AgentExit, AgentKey, AgentState, SourcedState, StateSource,
};
use dailies_domain::events::{AgentChange, AgentEvent};
use dailies_domain::naming::SessionRef;
use dailies_domain::session::{SessionId, SetupState};
use tracing::info;

use crate::agent_states::{AgentStates, LaunchId};
use crate::api::{ApiError, all_agents};
use crate::app::Core;
use crate::events::EventBus;
use crate::proxy::auth::Token;
use crate::proxy::control;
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
    let (token, extra) = match definition.state_source {
        StateSource::Hooks => {
            let (token, arguments) = hooks_for(core, reference)?;
            env.insert(hooks::TOKEN_VARIABLE.into(), token.secret().into());
            (Some(token), arguments)
        }
        StateSource::Guess => {
            // One the host inherited, as from a Dailies agent terminal, isn't this agent's.
            env.remove(OsStr::new(hooks::TOKEN_VARIABLE));
            (None, Vec::new())
        }
    };
    let command = PtyCommand {
        program,
        arguments: definition
            .launch_arguments(&extra, first_prompt)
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
    let launch_state = SourcedState {
        state: definition.state_at_launch(first_prompt),
        source: definition.state_source,
    };
    follow_state(core, reference, session.id, launch_state, token, runner);
    Ok(())
}

/// Records a new launch of the agent of the session `id`, which `reference` names, in
/// `launch_state`, with `token` when it has hooks, and follows its state until it exits.
fn follow_state(
    core: &Core,
    reference: &SessionRef,
    id: SessionId,
    launch_state: SourcedState,
    token: Option<Token>,
    runner: AgentRunner,
) {
    let launch = core
        .agent_states
        .launched(id, reference, launch_state, token);
    let heuristics = (launch_state.source == StateSource::Guess)
        .then(|| Heuristics::new(launch_state.state, Instant::now(), Thresholds::default()));
    tokio::spawn(follow(
        Following {
            events: core.events.clone(),
            states: core.agent_states.clone(),
            reference: reference.clone(),
            session: id,
            launch,
            runner,
        },
        heuristics,
    ));
}

/// A fresh hook token for a launch of the agent of the session `reference` names, and the
/// arguments that point its hooks at the session's hook route.
fn hooks_for(core: &Core, reference: &SessionRef) -> Result<(Token, Vec<String>), ApiError> {
    let token = Token::generate().map_err(|error| {
        ApiError::failed(
            format!("could not make a hook token for {reference}"),
            &error,
        )
    })?;
    let url = control::hook_url(
        core.control_addr,
        reference.project.as_str(),
        reference.slug.as_str(),
    );
    Ok((token, hooks::launch_arguments(&url).to_vec()))
}

/// A launch of a session's agent, followed until it exits.
struct Following {
    events: EventBus,
    states: AgentStates,
    reference: SessionRef,
    session: SessionId,
    launch: LaunchId,
    runner: AgentRunner,
}

/// Follows a launch until its agent exits, guessing its state with `heuristics` when it has
/// no hooks. Then, unless Dailies stopped it, it is done or in error, and it exited.
async fn follow(following: Following, heuristics: Option<Heuristics>) {
    let exit = match heuristics {
        Some(heuristics) => guess(&following, heuristics).await,
        None => following.runner.exited().await,
    };
    // First, so whoever hears of the exit finds its token refused and its state final.
    following
        .states
        .exited(following.session, following.launch, &exit);
    following.events.publish(AgentEvent {
        session: following.reference.clone(),
        change: AgentChange::Exited(exit),
    });
}

/// Feeds what the agent terminal sees to `heuristics`, and their guesses to the agent
/// state, until the agent exits.
async fn guess(following: &Following, mut heuristics: Heuristics) -> AgentExit {
    let Following {
        states,
        session,
        launch,
        runner,
        ..
    } = following;
    let mut activity = runner.activity();
    let mut seen = Activity::default();
    loop {
        let now = *activity.borrow_and_update();
        for state in replay(&mut heuristics, seen, now) {
            states.update(*session, *launch, state);
        }
        seen = now;
        let deadline = heuristics.deadline();
        tokio::select! {
            exit = runner.exited() => return exit,
            changed = activity.changed() => {
                if changed.is_err() {
                    return runner.exited().await;
                }
            }
            () = sleep_until(deadline) => {
                if let Some(state) = heuristics.tick(Instant::now()) {
                    states.update(*session, *launch, state);
                }
            }
        }
    }
}

/// Feeds `heuristics` what changed from `seen` to `now`, oldest first, and returns the
/// states it changed to.
fn replay(heuristics: &mut Heuristics, seen: Activity, now: Activity) -> Vec<AgentState> {
    #[derive(Clone, Copy)]
    enum Seen {
        Input,
        Resize,
        Output,
    }
    let fresh = |seen: Option<Instant>, now: Option<Instant>| now.filter(|_| now != seen);
    // Ties keep this order, so output at the same instant as input counts as its echo.
    let mut happened: Vec<(Instant, Seen)> = [
        (fresh(seen.input, now.input), Seen::Input),
        (fresh(seen.resize, now.resize), Seen::Resize),
        (fresh(seen.output, now.output), Seen::Output),
    ]
    .into_iter()
    .filter_map(|(at, what)| at.map(|at| (at, what)))
    .collect();
    happened.sort_by_key(|(at, _)| *at);
    let mut changes = Vec::new();
    for (at, what) in happened {
        match what {
            Seen::Input => heuristics.input(at),
            Seen::Resize => heuristics.resize(at),
            Seen::Output => changes.extend(heuristics.output(at)),
        }
    }
    changes
}

/// Waits until `deadline`, or forever when there is none.
async fn sleep_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline.into()).await,
        None => std::future::pending().await,
    }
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
