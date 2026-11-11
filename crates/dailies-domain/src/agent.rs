//! Agent definitions (AG-3): how Dailies launches an agent. Each is built in, for the
//! agents Dailies knows, or custom, added by the user. And agent states (AG-5): what a
//! running agent is doing, reported by its hooks or guessed from its output.

use std::error::Error;
use std::fmt;
use std::str::FromStr;

use crate::naming::{NameError, check_slug, unique_slug};

/// An agent definition's key: how commands name it. A custom agent's is the slug of its
/// name when it was added, made by the rules session slugs follow (SE-11), and never
/// changes, even when the agent is renamed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AgentKey(String);

impl AgentKey {
    /// The key for a new agent named `name`.
    fn for_name(name: &str) -> Self {
        Self(unique_slug(name, "agent", |_| false))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for AgentKey {
    type Err = NameError;

    /// Parses a key Dailies gave an agent earlier.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        check_slug(text, "agent key").map(Self)
    }
}

impl fmt::Display for AgentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// How an agent takes its first prompt on the command line.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PromptArgument {
    /// As its last argument.
    Positional,
    /// After this flag.
    Flag(String),
}

/// Whether Dailies or the user made an agent definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentOrigin {
    /// Defined in Dailies' code: read-only, and never in the store.
    BuiltIn,
    /// Added by the user and kept in the store.
    Custom,
}

/// How an agent's state is known (AG-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StateSource {
    /// The agent reports it through its own hooks, which call the control endpoint.
    Hooks,
    /// Dailies guesses it from the agent's output.
    Guess,
}

/// What a session's running agent is doing (AG-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentState {
    Working,
    /// It waits for the user: for a prompt, an answer or a permission.
    NeedsInput,
    /// It finished: its turn ended, or it exited with code 0.
    Done,
    /// It failed: its turn ended in an error, or it exited any other way.
    Error,
}

impl AgentState {
    /// The state of an agent that exited on its own: `done` with exit code 0, `error`
    /// otherwise.
    pub fn after_exit(exit: &AgentExit) -> Self {
        match (exit.code, &exit.signal) {
            (Some(0), None) => Self::Done,
            _ => Self::Error,
        }
    }

    /// `working`, `needs input`, `done` or `error`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::NeedsInput => "needs input",
            Self::Done => "done",
            Self::Error => "error",
        }
    }
}

impl fmt::Display for AgentState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An agent state with how it is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourcedState {
    pub state: AgentState,
    pub source: StateSource,
}

/// The data that tells Dailies how to launch an agent (AG-3).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AgentDefinition {
    pub key: AgentKey,
    /// Trimmed, never empty, and unique among all agents ignoring case.
    pub name: String,
    /// One program: a bare name looked up on `PATH`, or an absolute path. Never split on
    /// spaces.
    pub command: String,
    pub arguments: Vec<String>,
    /// How the agent takes a first prompt; `None` when it takes none.
    pub prompt: Option<PromptArgument>,
    pub origin: AgentOrigin,
    /// How its state is known. Only the built-in Claude Code has hooks; every other
    /// agent, custom ones included, is guessed.
    pub state_source: StateSource,
}

/// What the user gives for a new custom agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentDraft {
    pub name: String,
    pub command: String,
    pub arguments: Vec<String>,
    pub prompt: Option<PromptArgument>,
}

/// What an edit of a custom agent changes; `None` leaves that part as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentChanges {
    pub name: Option<String>,
    pub command: Option<String>,
    pub arguments: Option<Vec<String>>,
    /// `Some(None)` removes the prompt argument.
    pub prompt: Option<Option<PromptArgument>>,
}

impl AgentDefinition {
    /// A new custom agent from `draft`, keyed by the slug of its name. `existing` is every
    /// agent there is, built in and custom: the new one's name and key must clash with none.
    pub fn custom(draft: AgentDraft, existing: &[Self]) -> Result<Self, AgentError> {
        let AgentDraft {
            name,
            command,
            arguments,
            prompt,
        } = draft;
        let name = check_name(&name)?;
        let agent = Self {
            key: AgentKey::for_name(&name),
            name,
            command,
            arguments,
            prompt,
            origin: AgentOrigin::Custom,
            state_source: StateSource::Guess,
        };
        agent.check(existing.iter())?;
        if let Some(holder) = existing.iter().find(|other| other.key == agent.key) {
            return Err(AgentError::KeyTaken {
                key: agent.key,
                holder: holder.name.clone(),
            });
        }
        Ok(agent)
    }

    /// This agent with `changes` made, keeping its key. Only a custom agent can be edited.
    /// `existing` is every agent there is, this one included.
    pub fn edited(&self, changes: AgentChanges, existing: &[Self]) -> Result<Self, AgentError> {
        self.check_custom()?;
        if changes == AgentChanges::default() {
            return Err(AgentError::NoChanges);
        }
        let AgentChanges {
            name,
            command,
            arguments,
            prompt,
        } = changes;
        let agent = Self {
            key: self.key.clone(),
            name: name.map_or_else(|| Ok(self.name.clone()), |name| check_name(&name))?,
            command: command.unwrap_or_else(|| self.command.clone()),
            arguments: arguments.unwrap_or_else(|| self.arguments.clone()),
            prompt: prompt.unwrap_or_else(|| self.prompt.clone()),
            origin: AgentOrigin::Custom,
            state_source: StateSource::Guess,
        };
        agent.check(existing.iter().filter(|other| other.key != self.key))?;
        Ok(agent)
    }

    /// Fails unless this agent is custom, the only kind that can be edited or removed.
    pub fn check_custom(&self) -> Result<(), AgentError> {
        match self.origin {
            AgentOrigin::Custom => Ok(()),
            AgentOrigin::BuiltIn => Err(AgentError::BuiltIn(self.name.clone())),
        }
    }

    /// The rules every agent follows, `others` being every other agent there is.
    fn check<'a>(&self, mut others: impl Iterator<Item = &'a Self>) -> Result<(), AgentError> {
        check_command(&self.command)?;
        if let Some(PromptArgument::Flag(flag)) = &self.prompt
            && flag.is_empty()
        {
            return Err(AgentError::EmptyFlag);
        }
        let name = self.name.to_lowercase();
        if let Some(holder) = others.find(|other| other.name.to_lowercase() == name) {
            return Err(AgentError::NameTaken(holder.name.clone()));
        }
        Ok(())
    }

    /// The full argument list that launches the agent: its command, its arguments, the
    /// `extra` arguments Dailies adds, then `first_prompt` the way its prompt argument
    /// says. Without a first prompt, or a prompt argument, no prompt is added.
    pub fn launch_arguments(&self, extra: &[String], first_prompt: Option<&str>) -> Vec<String> {
        let mut launch = Vec::with_capacity(self.arguments.len() + extra.len() + 3);
        launch.push(self.command.clone());
        launch.extend(self.arguments.iter().cloned());
        launch.extend(extra.iter().cloned());
        match (&self.prompt, first_prompt) {
            (Some(PromptArgument::Positional), Some(prompt)) => launch.push(prompt.to_owned()),
            (Some(PromptArgument::Flag(flag)), Some(prompt)) => {
                launch.push(flag.clone());
                launch.push(prompt.to_owned());
            }
            _ => {}
        }
        launch
    }

    /// The state the agent starts in: `working` when its launch passes it `first_prompt`,
    /// `needs input` when it gets none, or takes none.
    pub fn state_at_launch(&self, first_prompt: Option<&str>) -> AgentState {
        if self.prompt.is_some() && first_prompt.is_some() {
            AgentState::Working
        } else {
            AgentState::NeedsInput
        }
    }
}

/// How a session's agent ended.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AgentExit {
    /// Its exit code; `None` when a signal killed it.
    pub code: Option<i32>,
    /// The signal that killed it, by name.
    pub signal: Option<String>,
}

impl fmt::Display for AgentExit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.signal, self.code) {
            (Some(signal), _) => write!(f, "killed by {signal}"),
            (None, Some(code)) => write!(f, "exit code {code}"),
            (None, None) => f.write_str("unknown exit"),
        }
    }
}

/// `name` trimmed, unless nothing is left.
fn check_name(name: &str) -> Result<String, AgentError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AgentError::EmptyName);
    }
    Ok(name.to_owned())
}

/// A command is one program: a bare name or an absolute path. A relative path would depend
/// on the folder the agent starts in.
fn check_command(command: &str) -> Result<(), AgentError> {
    if command.is_empty() {
        return Err(AgentError::EmptyCommand);
    }
    if command.contains('/') && !command.starts_with('/') {
        return Err(AgentError::RelativeCommand(command.to_owned()));
    }
    Ok(())
}

/// The agents Dailies knows, in the order it lists them. Each starts the agent's
/// interactive interface, with the first prompt already sent when there is one. They take
/// no arguments of their own: to run one with some, the user adds a custom agent.
pub fn built_ins() -> Vec<AgentDefinition> {
    let built_in = |key: &str, name: &str, command: &str, prompt| AgentDefinition {
        key: AgentKey(key.to_owned()),
        name: name.to_owned(),
        command: command.to_owned(),
        arguments: Vec::new(),
        prompt: Some(prompt),
        origin: AgentOrigin::BuiltIn,
        state_source: StateSource::Guess,
    };
    vec![
        AgentDefinition {
            state_source: StateSource::Hooks,
            ..built_in(
                "claude-code",
                "Claude Code",
                "claude",
                PromptArgument::Positional,
            )
        },
        built_in("codex", "Codex", "codex", PromptArgument::Positional),
        // `-i` sends the prompt and stays interactive; `-p` would answer it and exit.
        built_in(
            "gemini-cli",
            "Gemini CLI",
            "gemini",
            PromptArgument::Flag("-i".to_owned()),
        ),
        built_in(
            "opencode",
            "OpenCode",
            "opencode",
            PromptArgument::Flag("--prompt".to_owned()),
        ),
    ]
}

/// Why an agent definition can't be added, edited or removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentError {
    EmptyName,
    /// Another agent, named here, has the name already, ignoring case.
    NameTaken(String),
    /// The key the name slugs to is the key of another agent, named `holder`.
    KeyTaken {
        key: AgentKey,
        holder: String,
    },
    EmptyCommand,
    /// A command that is a path, but not an absolute one.
    RelativeCommand(String),
    EmptyFlag,
    /// The built-in agent named here is read-only.
    BuiltIn(String),
    /// An edit that names nothing to change.
    NoChanges,
}

impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => f.write_str("an agent's name can't be empty"),
            Self::NameTaken(holder) => write!(f, "there is already an agent named {holder}"),
            Self::KeyTaken { key, holder } => write!(
                f,
                "the agent {holder} already has the key {key}, which this name would get; \
                 choose a different name"
            ),
            Self::EmptyCommand => f.write_str("an agent's command can't be empty"),
            Self::RelativeCommand(command) => write!(
                f,
                "`{command}` is not a command: use a program's name, found on PATH, or an \
                 absolute path"
            ),
            Self::EmptyFlag => f.write_str("an agent's prompt flag can't be empty"),
            Self::BuiltIn(name) => write!(
                f,
                "{name} is built in, so it can't be changed or removed; to run it differently, \
                 add a custom agent"
            ),
            Self::NoChanges => f.write_str(
                "there is nothing to change: give a new name, command or prompt argument",
            ),
        }
    }
}

impl Error for AgentError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn built_in(key: &str) -> AgentDefinition {
        built_ins()
            .into_iter()
            .find(|agent| agent.key.as_str() == key)
            .unwrap_or_else(|| panic!("no built-in {key}"))
    }

    #[test]
    fn each_built_in_launches_as_its_command_with_the_first_prompt_in_its_own_form() {
        let cases = [
            ("claude-code", vec!["claude", "fix the login bug"]),
            ("codex", vec!["codex", "fix the login bug"]),
            ("gemini-cli", vec!["gemini", "-i", "fix the login bug"]),
            (
                "opencode",
                vec!["opencode", "--prompt", "fix the login bug"],
            ),
        ];
        for (key, expected) in cases {
            assert_eq!(
                built_in(key).launch_arguments(&[], Some("fix the login bug")),
                expected,
                "{key}"
            );
        }
    }

    #[test]
    fn a_built_in_without_a_first_prompt_launches_as_its_bare_command() {
        let cases = [
            ("claude-code", "claude"),
            ("codex", "codex"),
            ("gemini-cli", "gemini"),
            ("opencode", "opencode"),
        ];
        for (key, command) in cases {
            assert_eq!(
                built_in(key).launch_arguments(&[], None),
                [command],
                "{key}"
            );
        }
    }

    fn draft(name: &str, prompt: Option<PromptArgument>) -> AgentDraft {
        AgentDraft {
            name: name.to_owned(),
            command: "aider".to_owned(),
            arguments: vec!["--model".to_owned(), "sonnet".to_owned()],
            prompt,
        }
    }

    fn custom(draft: AgentDraft) -> AgentDefinition {
        AgentDefinition::custom(draft, &built_ins()).unwrap()
    }

    #[test]
    fn a_custom_agent_launches_as_its_command_then_its_arguments_then_the_first_prompt() {
        let positional = custom(draft("Positional", Some(PromptArgument::Positional)));
        let flag = custom(draft(
            "Flag",
            Some(PromptArgument::Flag("--message".to_owned())),
        ));
        let none = custom(draft("None", None));

        assert_eq!(
            positional.launch_arguments(&[], Some("hi")),
            ["aider", "--model", "sonnet", "hi"]
        );
        assert_eq!(
            flag.launch_arguments(&[], Some("hi")),
            ["aider", "--model", "sonnet", "--message", "hi"]
        );
        assert_eq!(
            none.launch_arguments(&[], Some("hi")),
            ["aider", "--model", "sonnet"]
        );
        assert_eq!(
            flag.launch_arguments(&[], None),
            ["aider", "--model", "sonnet"]
        );
    }

    #[test]
    fn only_the_built_in_claude_code_reports_its_state_through_hooks() {
        for agent in built_ins() {
            let expected = if agent.key.as_str() == "claude-code" {
                StateSource::Hooks
            } else {
                StateSource::Guess
            };
            assert_eq!(agent.state_source, expected, "{}", agent.key);
        }
        let claude = custom(AgentDraft {
            name: "My Claude".to_owned(),
            command: "claude".to_owned(),
            arguments: Vec::new(),
            prompt: Some(PromptArgument::Positional),
        });
        assert_eq!(claude.state_source, StateSource::Guess);
    }

    #[test]
    fn arguments_dailies_adds_go_after_the_agents_own_and_before_the_first_prompt() {
        let extra = ["--settings".to_owned(), "{}".to_owned()];
        assert_eq!(
            built_in("claude-code").launch_arguments(&extra, Some("hi")),
            ["claude", "--settings", "{}", "hi"]
        );
        let flag = custom(draft(
            "Flag",
            Some(PromptArgument::Flag("--message".to_owned())),
        ));
        assert_eq!(
            flag.launch_arguments(&extra, Some("hi")),
            [
                "aider",
                "--model",
                "sonnet",
                "--settings",
                "{}",
                "--message",
                "hi"
            ]
        );
    }

    #[test]
    fn an_agent_starts_working_only_when_it_is_given_a_first_prompt() {
        let none = custom(draft("None", None));
        let claude = built_in("claude-code");
        assert_eq!(claude.state_at_launch(Some("hi")), AgentState::Working);
        assert_eq!(claude.state_at_launch(None), AgentState::NeedsInput);
        assert_eq!(none.state_at_launch(Some("hi")), AgentState::NeedsInput);
    }

    #[test]
    fn an_agent_that_exits_with_code_zero_is_done_and_any_other_exit_is_an_error() {
        let exit = |code, signal: Option<&str>| AgentExit {
            code,
            signal: signal.map(str::to_owned),
        };
        assert_eq!(
            AgentState::after_exit(&exit(Some(0), None)),
            AgentState::Done
        );
        assert_eq!(
            AgentState::after_exit(&exit(Some(1), None)),
            AgentState::Error
        );
        assert_eq!(
            AgentState::after_exit(&exit(None, Some("SIGKILL"))),
            AgentState::Error
        );
        assert_eq!(AgentState::after_exit(&exit(None, None)), AgentState::Error);
    }
}
