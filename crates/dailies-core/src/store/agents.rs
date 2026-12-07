//! Custom agent definitions in the store (AG-3). The built-in ones live in code and never
//! come here.

use dailies_domain::agent::{
    AgentDefinition, AgentKey, AgentOrigin, PromptArgument, ResumeArgument, StateSource,
};
use rusqlite::{Row, params};

use super::{Store, StoreError};

impl Store {
    /// Every custom agent, oldest first.
    pub(crate) fn custom_agents(&self) -> Result<Vec<AgentDefinition>, StoreError> {
        let mut statement = self.connection.prepare(
            "SELECT key, name, command, arguments, prompt_argument, prompt_flag, \
             resume_argument, resume_arguments, resume_start_flag, resume_flag \
             FROM agents ORDER BY id",
        )?;
        let rows = statement
            .query_map([], agent_columns)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(AgentColumns::parse).collect()
    }

    pub(crate) fn insert_agent(&mut self, agent: &AgentDefinition) -> Result<(), StoreError> {
        let (prompt_argument, prompt_flag) = prompt_columns(agent.prompt.as_ref());
        let resume = ResumeColumns::of(agent.resume.as_ref())?;
        self.connection.execute(
            "INSERT INTO agents (key, name, command, arguments, prompt_argument, prompt_flag, \
             resume_argument, resume_arguments, resume_start_flag, resume_flag) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                agent.key.as_str(),
                agent.name,
                agent.command,
                arguments_text(&agent.arguments)?,
                prompt_argument,
                prompt_flag,
                resume.argument,
                resume.arguments,
                resume.start_flag,
                resume.flag
            ],
        )?;
        Ok(())
    }

    /// Writes `agent` over the custom agent with its key.
    pub(crate) fn update_agent(&mut self, agent: &AgentDefinition) -> Result<(), StoreError> {
        let (prompt_argument, prompt_flag) = prompt_columns(agent.prompt.as_ref());
        let resume = ResumeColumns::of(agent.resume.as_ref())?;
        self.connection.execute(
            "UPDATE agents SET name = ?2, command = ?3, arguments = ?4, prompt_argument = ?5, \
             prompt_flag = ?6, resume_argument = ?7, resume_arguments = ?8, \
             resume_start_flag = ?9, resume_flag = ?10 WHERE key = ?1",
            params![
                agent.key.as_str(),
                agent.name,
                agent.command,
                arguments_text(&agent.arguments)?,
                prompt_argument,
                prompt_flag,
                resume.argument,
                resume.arguments,
                resume.start_flag,
                resume.flag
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

/// `resume_argument, resume_arguments, resume_start_flag, resume_flag` for a resume
/// argument. A custom agent's never has arguments for a session launched before its id
/// was recorded: only built-in agents do.
struct ResumeColumns<'a> {
    argument: Option<&'static str>,
    arguments: Option<String>,
    start_flag: Option<&'a str>,
    flag: Option<&'a str>,
}

impl<'a> ResumeColumns<'a> {
    fn of(resume: Option<&'a ResumeArgument>) -> Result<Self, StoreError> {
        Ok(match resume {
            None => Self {
                argument: None,
                arguments: None,
                start_flag: None,
                flag: None,
            },
            Some(ResumeArgument::Latest(arguments)) => Self {
                argument: Some("latest"),
                arguments: Some(arguments_text(arguments)?),
                start_flag: None,
                flag: None,
            },
            Some(ResumeArgument::Exact {
                start_flag,
                resume_flag,
                ..
            }) => Self {
                argument: Some("exact"),
                arguments: None,
                start_flag: Some(start_flag),
                flag: Some(resume_flag),
            },
            // The agent definition refuses one on a custom agent, as nothing reports its id.
            Some(ResumeArgument::Reported { .. }) => {
                return Err(StoreError::Corrupt(
                    "a custom agent can't resume by a reported conversation id".to_owned(),
                ));
            }
        })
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
    resume_argument: Option<String>,
    resume_arguments: Option<String>,
    resume_start_flag: Option<String>,
    resume_flag: Option<String>,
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
        let resume = match (
            self.resume_argument.as_deref(),
            self.resume_arguments,
            self.resume_start_flag,
            self.resume_flag,
        ) {
            (None, None, None, None) => None,
            (Some("latest"), Some(arguments), None, None) => Some(ResumeArgument::Latest(
                serde_json::from_str(&arguments)
                    .map_err(|error| corrupt(format!("resume arguments: {error}")))?,
            )),
            (Some("exact"), None, Some(start_flag), Some(resume_flag)) => {
                Some(ResumeArgument::Exact {
                    start_flag,
                    resume_flag,
                    latest: None,
                })
            }
            (argument, ..) => {
                return Err(corrupt(format!(
                    "resume argument {argument:?} without its arguments or flags"
                )));
            }
        };
        Ok(AgentDefinition {
            key,
            name: self.name,
            command: self.command,
            arguments,
            prompt,
            resume,
            origin: AgentOrigin::Custom,
            hooks: None,
            conversation_id_prefix: None,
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
        resume_argument: row.get(6)?,
        resume_arguments: row.get(7)?,
        resume_start_flag: row.get(8)?,
        resume_flag: row.get(9)?,
    })
}
