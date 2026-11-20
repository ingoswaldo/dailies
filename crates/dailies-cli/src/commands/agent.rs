//! `dailies agent …` (AG-1, AG-3).

use dailies_core::api::{AgentEdit, NewAgent};
use dailies_core::view_models::{AgentView, PromptArgumentView, ResumeArgumentView};

use crate::output;

/// `dailies agent list`: every agent, built in first, with where its command was found.
pub(crate) fn list() -> anyhow::Result<()> {
    let agents = super::client()?.agents()?;
    let rows: Vec<[String; 5]> = agents
        .iter()
        .map(|agent| {
            [
                agent.name.clone(),
                agent.key.clone(),
                if agent.built_in { "built in" } else { "custom" }.to_owned(),
                launch(agent),
                agent
                    .found
                    .as_ref()
                    .map_or_else(|| "not found".to_owned(), |path| path.display().to_string()),
            ]
        })
        .collect();
    for line in output::table(["NAME", "KEY", "KIND", "COMMAND", "FOUND"], &rows) {
        output::line(&line)?;
    }
    Ok(())
}

/// `dailies agent add <name> [prompt option] -- <command> [args…]`.
pub(crate) fn add(
    name: String,
    prompt: PromptArgumentView,
    launch: Vec<String>,
) -> anyhow::Result<()> {
    let (command, arguments) = split(launch);
    let agent = super::client()?.add_agent(&NewAgent {
        name,
        command: command.unwrap_or_default(),
        arguments,
        prompt,
        resume: ResumeArgumentView::None,
    })?;
    output::line(&format!("Added the agent {} ({})", agent.name, agent.key))?;
    note_if_not_found(&agent)
}

/// `dailies agent edit <key> [--name <name>] [prompt option] [-- <command> [args…]]`.
pub(crate) fn edit(
    key: &str,
    name: Option<String>,
    prompt: Option<PromptArgumentView>,
    launch: Vec<String>,
) -> anyhow::Result<()> {
    let has_command = !launch.is_empty();
    let (command, arguments) = split(launch);
    let agent = super::client()?.edit_agent(
        key,
        &AgentEdit {
            name,
            command,
            arguments: has_command.then_some(arguments),
            prompt,
            resume: None,
        },
    )?;
    output::line(&format!("Changed the agent {} ({})", agent.name, agent.key))?;
    note_if_not_found(&agent)
}

/// `dailies agent remove <key>`. A custom agent owns nothing but its definition, so this
/// asks nothing first.
pub(crate) fn remove(key: &str) -> anyhow::Result<()> {
    let agent = super::client()?.remove_agent(key)?;
    output::line(&format!("Removed the agent {} ({})", agent.name, agent.key))?;
    Ok(())
}

/// The command and its arguments, from what came after `--`.
fn split(launch: Vec<String>) -> (Option<String>, Vec<String>) {
    let mut launch = launch.into_iter();
    (launch.next(), launch.collect())
}

/// The agent's command and arguments, as one line.
fn launch(agent: &AgentView) -> String {
    let mut line = agent.command.clone();
    for argument in &agent.arguments {
        line.push(' ');
        line.push_str(argument);
    }
    line
}

/// A note on stderr when the agent's command isn't on the host's `PATH` yet.
fn note_if_not_found(agent: &AgentView) -> anyhow::Result<()> {
    if agent.found.is_none() {
        output::note(&format!(
            "note: {} isn't on the PATH the Dailies host runs with, so {} isn't detected until \
             it is installed",
            agent.command, agent.name
        ))?;
    }
    Ok(())
}
