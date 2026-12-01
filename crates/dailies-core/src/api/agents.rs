//! Agent definitions (AG-3) and their detection (AG-1): on the host's `PATH`, or in the
//! folders agent installers use.

use dailies_domain::agent::{
    AgentChanges, AgentDefinition, AgentDraft, AgentError, AgentKey, built_ins,
};
use serde::{Deserialize, Serialize};

use super::{ApiError, Core, parse};
use crate::host::env::HostEnv;
use crate::store::Store;
use crate::store::StoreError;
use crate::view_models::{AgentView, PromptArgumentView, ResumeArgumentView};

/// A new custom agent, as the user describes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewAgent {
    /// Trimmed; its slug becomes the agent's key.
    pub name: String,
    /// One program: a bare name looked up on `PATH`, then in the folders agent installers
    /// use, or an absolute path. It needn't be installed yet.
    pub command: String,
    #[serde(default)]
    pub arguments: Vec<String>,
    pub prompt: PromptArgumentView,
    /// How it resumes its conversation; by default it can't, and starts fresh every time.
    #[serde(default)]
    pub resume: ResumeArgumentView,
}

/// What an edit of a custom agent changes; a field left `None` stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentEdit {
    pub name: Option<String>,
    pub command: Option<String>,
    pub arguments: Option<Vec<String>>,
    /// [`PromptArgumentView::None`] removes the prompt argument.
    pub prompt: Option<PromptArgumentView>,
    /// [`ResumeArgumentView::None`] removes the resume argument.
    pub resume: Option<ResumeArgumentView>,
}

impl Core {
    /// Every agent definition, built in first then custom in the order they were added,
    /// each with where its command was found: on the host's `PATH`, or in the folders agent
    /// installers use. Detection runs on every call, so listing again is a rescan.
    pub async fn agents(&self) -> Result<Vec<AgentView>, ApiError> {
        let agents = self.store.run(|store| all_agents(store)).await?;
        detect_all(agents, self.host_env.clone()).await
    }

    /// Adds a custom agent. Its name, trimmed, must not be empty or another agent's,
    /// ignoring case, and the key it slugs to must be free. A command that isn't found
    /// is saved all the same: the agent lists as not detected until it is installed.
    pub async fn add_agent(&self, agent: NewAgent) -> Result<AgentView, ApiError> {
        let draft = AgentDraft {
            name: agent.name,
            command: agent.command,
            arguments: agent.arguments,
            prompt: agent.prompt.into(),
            resume: agent.resume.into(),
        };
        let added = self
            .store
            .run(move |store| {
                let added = match AgentDefinition::custom(draft, &all_agents(store)?) {
                    Ok(added) => added,
                    Err(error) => return Ok(Err(refused(error))),
                };
                store.insert_agent(&added)?;
                Ok(Ok(added))
            })
            .await??;
        detect_one(added, self.host_env.clone()).await
    }

    /// Changes the custom agent `key` names; its key stays. Built-in agents can't be
    /// edited. Agents already running are left as they are.
    pub async fn edit_agent(&self, key: &str, edit: AgentEdit) -> Result<AgentView, ApiError> {
        let key: AgentKey = parse(key)?;
        let changes = AgentChanges {
            name: edit.name,
            command: edit.command,
            arguments: edit.arguments,
            prompt: edit.prompt.map(Into::into),
            resume: edit.resume.map(Into::into),
        };
        let edited = self
            .store
            .run(move |store| {
                let agents = all_agents(store)?;
                let agent = match find(&agents, &key) {
                    Ok(agent) => agent,
                    Err(error) => return Ok(Err(error)),
                };
                let edited = match agent.edited(changes, &agents) {
                    Ok(edited) => edited,
                    Err(error) => return Ok(Err(refused(error))),
                };
                store.update_agent(&edited)?;
                Ok(Ok(edited))
            })
            .await??;
        detect_one(edited, self.host_env.clone()).await
    }

    /// Removes the custom agent `key` names, and returns it. Built-in agents can't be
    /// removed. Agents already running are left as they are.
    pub async fn remove_agent(&self, key: &str) -> Result<AgentView, ApiError> {
        let key: AgentKey = parse(key)?;
        let removed = self
            .store
            .run(move |store| {
                let agents = all_agents(store)?;
                let agent = match find(&agents, &key) {
                    Ok(agent) => agent.clone(),
                    Err(error) => return Ok(Err(error)),
                };
                if let Err(error) = agent.check_custom() {
                    return Ok(Err(refused(error)));
                }
                store.delete_agent(&agent.key)?;
                Ok(Ok(agent))
            })
            .await??;
        detect_one(removed, self.host_env.clone()).await
    }
}

/// The built-in agents, then the custom ones.
pub(crate) fn all_agents(store: &Store) -> Result<Vec<AgentDefinition>, StoreError> {
    let mut agents = built_ins();
    agents.extend(store.custom_agents()?);
    Ok(agents)
}

/// The views of `agents`, each with where its command was found. Detection looks at
/// files, so it runs on the blocking pool.
async fn detect_all(
    agents: Vec<AgentDefinition>,
    host_env: HostEnv,
) -> Result<Vec<AgentView>, ApiError> {
    tokio::task::spawn_blocking(move || {
        agents
            .iter()
            .map(|agent| detected(agent, &host_env))
            .collect()
    })
    .await
    .map_err(|error| ApiError::failed("could not look for the agents", &error))
}

/// [`detect_all`] for one agent.
async fn detect_one(agent: AgentDefinition, host_env: HostEnv) -> Result<AgentView, ApiError> {
    tokio::task::spawn_blocking(move || detected(&agent, &host_env))
        .await
        .map_err(|error| ApiError::failed("could not look for the agent", &error))
}

/// The view of `agent`, with where its command was found.
fn detected(agent: &AgentDefinition, host_env: &HostEnv) -> AgentView {
    AgentView::new(agent, host_env.find_agent(&agent.command))
}

/// The agent `key` names among `agents`.
fn find<'a>(
    agents: &'a [AgentDefinition],
    key: &AgentKey,
) -> Result<&'a AgentDefinition, ApiError> {
    agents
        .iter()
        .find(|agent| agent.key == *key)
        .ok_or_else(|| not_found(key))
}

fn not_found(key: &AgentKey) -> ApiError {
    ApiError::not_found(format!("there is no agent {key}"))
}

/// Why the agent rules refused a change: a clash with another agent is a conflict; the
/// rest are invalid requests.
#[expect(
    clippy::needless_pass_by_value,
    reason = "taken by value so it fits map_err"
)]
fn refused(error: AgentError) -> ApiError {
    match error {
        AgentError::NameTaken(_) | AgentError::KeyTaken { .. } => {
            ApiError::conflict(error.to_string())
        }
        _ => ApiError::invalid(error.to_string()),
    }
}
