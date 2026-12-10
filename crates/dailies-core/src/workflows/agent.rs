//! Start a session's agent in its agent terminal (SE-10, SE-12, AG-2): with its agent
//! definition as it is now, in a worktree session's worktree or a single session's main
//! checkout, with the host's variables and an xterm's. Only the first launch gets the
//! first prompt. Every later launch resumes the session's current conversation (AG-7),
//! unless it starts a new one, which becomes the current one.
//!
//! An agent with hooks gets the arguments that point them at the session's hook route, and
//! a fresh hook token in its environment: Claude Code's `--settings` report its agent state
//! (AG-5), and Codex's `-c` hooks its conversation (AG-7) and its agent state. Codex's
//! state is guessed from its terminal until its hooks first report one, as Codex runs them
//! only once the user trusted them; every other agent's is guessed as it runs. Either way
//! its exit makes it done or in error.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Instant;

use dailies_agents::heuristics::{Heuristics, Thresholds};
use dailies_agents::pty::PtyCommand;
use dailies_agents::runner::{Activity, TerminalRunner};
use dailies_agents::{codex_hooks, hooks};
use dailies_domain::agent::{
    AgentDefinition, AgentHooks, AgentKey, AgentState, Conversation, ConversationId, SourcedState,
    StateSource,
};
use dailies_domain::events::{AgentChange, AgentEvent};
use dailies_domain::naming::SessionRef;
use dailies_domain::session::{SessionId, SetupState};
use dailies_domain::terminal::{TERMINAL_VARIABLES, TerminalExit};
use tracing::info;

use crate::agent_states::{AgentStates, LaunchHooks, LaunchId};
use crate::api::{ApiError, all_agents};
use crate::app::Core;
use crate::events::EventBus;
use crate::proxy::auth::Token;
use crate::proxy::control;
use crate::store::{SessionAgent, SessionEntry, SessionRecord, SingleRow, StoreError};
use crate::view_models::SessionStatus;

/// Which conversation a start of a session's agent is in (AG-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Start {
    /// Its current one: a new one on its first launch, resumed on every later one.
    CurrentConversation,
    /// A new one, which becomes its current one.
    NewConversation,
}

/// Starts the agent of the session `reference` names in the conversation `start` says,
/// and returns the session.
pub(crate) async fn start(
    core: &Core,
    reference: &SessionRef,
    start: Start,
) -> Result<SessionEntry, ApiError> {
    // Refused before waiting for the workflow lock, which the setup holds until it ends.
    if let SessionEntry::Worktree(record) = core.entry(reference).await?
        && record.row.setup == SetupState::Creating
    {
        return Err(still_creating(reference));
    }
    let _workflow = core.begin_workflow().await?;
    match core.entry(reference).await? {
        SessionEntry::Worktree(record) => launch(core, reference, &record, start).await?,
        SessionEntry::Single(row) => launch_single(core, reference, &row, start).await?,
    }
    core.entry(reference).await
}

/// Starts the agent of the worktree session `record` holds, in its worktree, while the
/// caller holds the workflow lock. Refuses unless the session has an agent that isn't
/// running, whose definition still exists and whose command is found, and its status lets
/// an agent run: running, crashing, without processes, or failed, which starts it anyway.
pub(crate) async fn launch(
    core: &Core,
    reference: &SessionRef,
    record: &SessionRecord,
    start: Start,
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
    launch_in(core, reference, session.id, agent, &session.worktree, start).await
}

/// Starts the agent of the single session `row` in the main checkout, while the caller
/// holds the workflow lock. A single session has no status, so the agent starts whenever
/// it isn't running and its definition and command are there.
pub(crate) async fn launch_single(
    core: &Core,
    reference: &SessionRef,
    row: &SingleRow,
    start: Start,
) -> Result<(), ApiError> {
    launch_in(
        core,
        reference,
        row.id,
        &row.agent,
        &row.project.path,
        start,
    )
    .await
}

/// Starts `agent`, the agent of the session `id`, in `dir`, unless it runs already. A
/// resume that fails exits as any agent exit does: Dailies never starts a new conversation
/// on its own.
async fn launch_in(
    core: &Core,
    reference: &SessionRef,
    id: SessionId,
    agent: &SessionAgent,
    dir: &Path,
    start: Start,
) -> Result<(), ApiError> {
    let is_running = core
        .agent_runners()
        .get(&id)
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
    let conversation = match start {
        Start::CurrentConversation if agent.launched => {
            Conversation::Current(agent.conversation.as_ref())
        }
        Start::CurrentConversation | Start::NewConversation => Conversation::New,
    };
    let conversation = definition.conversation_launch(conversation, new_conversation_id()?);
    let mut env = core.host_env.vars();
    for (name, value) in TERMINAL_VARIABLES {
        env.insert(name.into(), value.into());
    }
    // A Claude Code session's, which the host inherited when it was started from one.
    for name in hooks::SESSION_VARIABLES {
        env.remove(OsStr::new(name));
    }
    // Ones the host inherited, as from a Dailies agent terminal, aren't this agent's.
    env.remove(OsStr::new(hooks::TOKEN_VARIABLE));
    env.remove(OsStr::new(hooks::URL_VARIABLE));
    let (hooks, extra) = match definition.hooks {
        Some(kind) => {
            let (token, url) = hook_token_and_route(core, reference)?;
            env.insert(hooks::TOKEN_VARIABLE.into(), token.secret().into());
            let arguments = match kind {
                AgentHooks::ClaudeCode => hooks::launch_arguments(&url).to_vec(),
                AgentHooks::Codex => {
                    env.insert(hooks::URL_VARIABLE.into(), url.into());
                    codex_hooks::launch_arguments()
                }
            };
            (Some(LaunchHooks { kind, token }), arguments)
        }
        None => (None, Vec::new()),
    };
    let command = PtyCommand {
        program,
        arguments: definition
            .launch_arguments(&conversation.arguments, &extra, first_prompt)
            .into_iter()
            .skip(1)
            .collect(),
        dir: dir.to_owned(),
        env,
    };
    // Before the agent runs, so its hook token is taken from its first moment.
    let launch = core.agent_states.starting(id, reference, hooks);
    let runner = match TerminalRunner::start(&command) {
        Ok(runner) => runner,
        Err(error) => {
            core.agent_states.abandoned(id, launch);
            return Err(ApiError::failed(
                format!("could not start the agent of {reference}"),
                &error,
            ));
        }
    };
    if (!agent.launched || conversation.id != agent.conversation)
        && let Err(error) = record_launch(core, id, launch, conversation.id).await
    {
        core.agent_states.abandoned(id, launch);
        runner.stop().await;
        return Err(error.into());
    }
    core.agent_runners().insert(id, runner.clone());
    info!(session = %reference, agent = %agent.key, "started a session's agent");
    core.events.publish(AgentEvent {
        session: reference.clone(),
        change: AgentChange::Started { pid: runner.pid() },
    });
    let launch_state = SourcedState {
        state: definition.state_at_launch(first_prompt),
        source: definition.state_source,
    };
    follow_state(core, reference, id, launch, launch_state, runner);
    Ok(())
}

/// Records that `launch`, starting for the session `id`, launched in `conversation`, or in
/// the conversation its hooks reported while it started, which is newer.
async fn record_launch(
    core: &Core,
    id: SessionId,
    launch: LaunchId,
    conversation: Option<ConversationId>,
) -> Result<(), StoreError> {
    let states = core.agent_states.clone();
    core.store
        .run(move |store| {
            let current = states
                .kept_starting_conversation(id, launch)
                .or(conversation);
            store.set_agent_launched(id, current.as_ref())
        })
        .await
}

/// A fresh id for a conversation a launch may start.
fn new_conversation_id() -> Result<ConversationId, ApiError> {
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).map_err(|error| {
        ApiError::failed("could not make an id for the agent's conversation", &error)
    })?;
    Ok(ConversationId::from_random(random))
}

/// Records that `launch`, starting for the session `id`, which `reference` names, launched
/// in `launch_state`, and follows its state until it exits.
fn follow_state(
    core: &Core,
    reference: &SessionRef,
    id: SessionId,
    launch: LaunchId,
    launch_state: SourcedState,
    runner: TerminalRunner,
) {
    core.agent_states.launched(id, launch, launch_state);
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
/// session's hook route, where its hooks post.
fn hook_token_and_route(core: &Core, reference: &SessionRef) -> Result<(Token, String), ApiError> {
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
    Ok((token, url))
}

/// A launch of a session's agent, followed until it exits.
struct Following {
    events: EventBus,
    states: AgentStates,
    reference: SessionRef,
    session: SessionId,
    launch: LaunchId,
    runner: TerminalRunner,
}

/// Follows a launch until its agent exits, guessing its state with `heuristics` when its
/// state is guessed at launch, until its hooks report one. Then, unless Dailies stopped
/// it, it is done or in error, and it exited.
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
/// state, until the agent exits, or its hooks report its state, as they then own it.
async fn guess(following: &Following, mut heuristics: Heuristics) -> TerminalExit {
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
        if states.is_owned_by_hooks(*session, *launch) {
            return runner.exited().await;
        }
        let now = *activity.borrow_and_update();
        for state in replay(&mut heuristics, seen, now) {
            states.guessed(*session, *launch, state);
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
                    states.guessed(*session, *launch, state);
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

/// Where the agent's command is, on the host's `PATH` or in the folders agent installers
/// use ([`find_agent`](crate::host::env::HostEnv::find_agent)), or why it can't run.
pub(crate) async fn find_command(
    core: &Core,
    agent: &AgentDefinition,
) -> Result<PathBuf, ApiError> {
    let (command, host_env) = (agent.command.clone(), core.host_env.clone());
    let found = tokio::task::spawn_blocking(move || host_env.find_agent(&command))
        .await
        .map_err(|error| ApiError::failed("could not look for the agent", &error))?;
    found.ok_or_else(|| ApiError::conflict(not_detected(&agent.name, &agent.command)))
}

/// Why the agent `name`, whose command is `command`, can't run.
pub(crate) fn not_detected(name: &str, command: &str) -> String {
    format!(
        "{name} isn't detected: its command `{command}` isn't found on the PATH the Dailies \
         host runs with, nor in the folders agent installers use"
    )
}

fn still_creating(reference: &SessionRef) -> ApiError {
    ApiError::conflict(format!(
        "{reference} is still being set up; its agent starts once setup is done"
    ))
}
