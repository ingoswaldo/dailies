//! `dailies agent …` (AG-1, AG-3).

use dailies_core::api::{AgentEdit, NewAgent};
use dailies_core::view_models::{AgentView, ResumeArgumentView};

use crate::output;

/// `dailies agent list`: every agent, built in first, with where its command was found.
pub(crate) fn list() -> anyhow::Result<()> {
    let agents = super::client()?.agents()?;
    let rows: Vec<[String; 6]> = agents
        .iter()
        .map(|agent| {
            [
                agent.name.clone(),
                agent.key.clone(),
                if agent.built_in { "built in" } else { "custom" }.to_owned(),
                launch(agent),
                resume(&agent.resume),
                agent
                    .found
                    .as_ref()
                    .map_or_else(|| "not found".to_owned(), |path| path.display().to_string()),
            ]
        })
        .collect();
    for line in output::table(["NAME", "KEY", "KIND", "COMMAND", "RESUME", "FOUND"], &rows) {
        output::line(&line)?;
    }
    Ok(())
}

/// `dailies agent add <name> [prompt option] [resume options] -- <command> [args…]`:
/// `agent` without its command and arguments, which `launch` gives.
pub(crate) fn add(agent: NewAgent, launch: Vec<String>) -> anyhow::Result<()> {
    let (command, arguments) = split(launch);
    let agent = super::client()?.add_agent(&NewAgent {
        command: command.unwrap_or_default(),
        arguments,
        ..agent
    })?;
    output::line(&format!("Added the agent {} ({})", agent.name, agent.key))?;
    note_if_not_found(&agent)
}

/// `dailies agent edit <key> [--name <name>] [prompt option] [resume options]
/// [-- <command> [args…]]`: `edit`, with the command and arguments `launch` gives.
pub(crate) fn edit(key: &str, edit: AgentEdit, launch: Vec<String>) -> anyhow::Result<()> {
    let has_command = !launch.is_empty();
    let (command, arguments) = split(launch);
    let agent = super::client()?.edit_agent(
        key,
        &AgentEdit {
            command,
            arguments: has_command.then_some(arguments),
            ..edit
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

/// How the agent resumes its conversation, as one cell.
fn resume(resume: &ResumeArgumentView) -> String {
    match resume {
        ResumeArgumentView::None => "starts fresh".to_owned(),
        ResumeArgumentView::Latest { arguments } => format!("latest: {}", arguments.join(" ")),
        ResumeArgumentView::Exact {
            start_flag,
            resume_flag,
        } => format!("by id: {start_flag}, {resume_flag}"),
        ResumeArgumentView::Reported {
            resume_flag,
            without_id,
        } => format!(
            "by reported id: {resume_flag}, else {}",
            without_id.join(" ")
        ),
    }
}

/// A note on stderr when the agent's command isn't found yet.
fn note_if_not_found(agent: &AgentView) -> anyhow::Result<()> {
    if agent.found.is_none() {
        output::note(&format!(
            "note: {} isn't on the PATH the Dailies host runs with, nor in the folders agent \
             installers use, so {} isn't detected until it is installed",
            agent.command, agent.name
        ))?;
    }
    Ok(())
}
