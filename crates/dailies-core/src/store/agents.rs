//! Custom agent definitions in the store (AG-3). The built-in ones live in code and never
//! come here.

use dailies_domain::agent::{AgentDefinition, AgentKey, AgentOrigin, PromptArgument, StateSource};
use rusqlite::{Row, params};

use super::{Store, StoreError};

impl Store {
    /// Every custom agent, oldest first.
    pub(crate) fn custom_agents(&self) -> Result<Vec<AgentDefinition>, StoreError> {
        let mut statement = self.connection.prepare(
            "SELECT key, name, command, arguments, prompt_argument, prompt_flag \
             FROM agents ORDER BY id",
        )?;
        let rows = statement
            .query_map([], agent_columns)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(AgentColumns::parse).collect()
    }

    pub(crate) fn insert_agent(&mut self, agent: &AgentDefinition) -> Result<(), StoreError> {
        let (prompt_argument, prompt_flag) = prompt_columns(agent.prompt.as_ref());
        self.connection.execute(
            "INSERT INTO agents (key, name, command, arguments, prompt_argument, prompt_flag) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                agent.key.as_str(),
                agent.name,
                agent.command,
                arguments_text(&agent.arguments)?,
                prompt_argument,
                prompt_flag
            ],
        )?;
        Ok(())
    }

    /// Writes `agent` over the custom agent with its key.
    pub(crate) fn update_agent(&mut self, agent: &AgentDefinition) -> Result<(), StoreError> {
        let (prompt_argument, prompt_flag) = prompt_columns(agent.prompt.as_ref());
        self.connection.execute(
            "UPDATE agents SET name = ?2, command = ?3, arguments = ?4, prompt_argument = ?5, \
             prompt_flag = ?6 WHERE key = ?1",
            params![
                agent.key.as_str(),
                agent.name,
                agent.command,
                arguments_text(&agent.arguments)?,
                prompt_argument,
                prompt_flag
            ],
        )?;
        Ok(())
    }

    pub(crate) fn delete_agent(&mut self, key: &AgentKey) -> Result<(), StoreError> {
        self.connection
            .execute("DELETE FROM agents WHERE key = ?1", [key.as_str()])?;
        Ok(())
    }
}

/// `prompt_argument, prompt_flag` for `prompt`.
fn prompt_columns(prompt: Option<&PromptArgument>) -> (Option<&'static str>, Option<&str>) {
    match prompt {
        None => (None, None),
        Some(PromptArgument::Positional) => (Some("positional"), None),
        Some(PromptArgument::Flag(flag)) => (Some("flag"), Some(flag)),
    }
}

fn arguments_text(arguments: &[String]) -> Result<String, StoreError> {
    serde_json::to_string(arguments).map_err(|error| StoreError::Corrupt(error.to_string()))
}

/// An agent's columns as SQLite returns them, before they are checked.
struct AgentColumns {
    key: String,
    name: String,
    command: String,
    arguments: String,
    prompt_argument: Option<String>,
    prompt_flag: Option<String>,
}

impl AgentColumns {
    fn parse(self) -> Result<AgentDefinition, StoreError> {
        let corrupt =
            |problem: String| StoreError::Corrupt(format!("agent {}: {problem}", self.key));
        let key = self
            .key
            .parse()
            .map_err(|error| corrupt(format!("{error}")))?;
        let arguments = serde_json::from_str(&self.arguments)
            .map_err(|error| corrupt(format!("arguments: {error}")))?;
        let prompt = match (self.prompt_argument.as_deref(), self.prompt_flag) {
            (None, None) => None,
            (Some("positional"), None) => Some(PromptArgument::Positional),
            (Some("flag"), Some(flag)) => Some(PromptArgument::Flag(flag)),
            (argument, flag) => {
                return Err(corrupt(format!(
                    "prompt argument {argument:?} with flag {flag:?}"
                )));
            }
        };
        Ok(AgentDefinition {
            key,
            name: self.name,
            command: self.command,
            arguments,
            prompt,
            origin: AgentOrigin::Custom,
            state_source: StateSource::Guess,
        })
    }
}

fn agent_columns(row: &Row<'_>) -> rusqlite::Result<AgentColumns> {
    Ok(AgentColumns {
        key: row.get(0)?,
        name: row.get(1)?,
        command: row.get(2)?,
        arguments: row.get(3)?,
        prompt_argument: row.get(4)?,
        prompt_flag: row.get(5)?,
    })
}
