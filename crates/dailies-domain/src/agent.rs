//! Agent definitions (AG-3): how Dailies launches an agent. Each is built in, for the
//! agents Dailies knows, or custom, added by the user. How a launch resumes the agent's
//! conversation (AG-7). And agent states (AG-5): what a running agent is doing, reported by
//! its hooks or guessed from its output.

use std::error::Error;
use std::fmt;
use std::str::FromStr;

use crate::naming::{NameError, check_slug, unique_slug};
use crate::terminal::TerminalExit;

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

/// How an agent resumes its conversation (AG-7).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ResumeArgument {
    /// These arguments resume the latest conversation in the checkout.
    Latest(Vec<String>),
    /// Dailies picks the conversation's id. A launch that starts a conversation passes it
    /// after `start_flag`; one that resumes it passes it after `resume_flag`.
    Exact {
        start_flag: String,
        resume_flag: String,
        /// The arguments that resume the latest conversation in the checkout, for a session
        /// that launched before its conversation's id was recorded. Without them, such a
        /// launch starts a conversation with a new id.
        latest: Option<Vec<String>>,
    },
    /// The agent can't be given an id, so its hooks report the id of each conversation it
    /// starts or resumes, and the last one reported is the current one. A launch that
    /// resumes it passes the id after `resume_flag`; without a reported id, it passes
    /// `without_id`. A new conversation passes nothing. Only a built-in agent whose hooks
    /// report its conversation has it.
    Reported {
        resume_flag: String,
        without_id: Vec<String>,
    },
}

/// The id of an agent's conversation: a random UUID Dailies gives it, when the agent takes
/// one, or the UUID the agent reported, when its hooks report it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConversationId(String);

impl ConversationId {
    /// The version 4 UUID that `random` makes.
    pub fn from_random(random: [u8; 16]) -> Self {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut bytes = random;
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let hex: String = bytes
            .iter()
            .flat_map(|byte| [byte >> 4, byte & 0x0f])
            .map(|digit| char::from(DIGITS[usize::from(digit)]))
            .collect();
        Self(format!(
            "{}-{}-{}-{}-{}",
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..]
        ))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ConversationId {
    type Err = InvalidConversationId;

    /// Parses an id Dailies gave a conversation earlier, or one an agent reported: a UUID in
    /// lowercase hex.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let groups: Vec<&str> = text.split('-').collect();
        let lengths: Vec<usize> = groups.iter().map(|group| group.len()).collect();
        let hex = groups.iter().all(|group| {
            group
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        });
        if lengths == [8, 4, 4, 4, 12] && hex {
            Ok(Self(text.to_owned()))
        } else {
            Err(InvalidConversationId(text.to_owned()))
        }
    }
}

impl fmt::Display for ConversationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Text that isn't a conversation id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidConversationId(String);

impl fmt::Display for InvalidConversationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is not a conversation id", self.0)
    }
}

impl Error for InvalidConversationId {}

/// Which conversation a launch of a session's agent is in (AG-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conversation<'a> {
    /// A new one: the session's first launch, or Start new conversation.
    New,
    /// The session's current one, by its id when Dailies recorded one.
    Current(Option<&'a ConversationId>),
}

/// What puts a launch in its conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationLaunch {
    /// The arguments to launch with, after the agent's own.
    pub arguments: Vec<String>,
    /// The id of the conversation the launch is in, when the agent takes one: the session's
    /// current conversation from now on.
    pub id: Option<ConversationId>,
}

/// Whether Dailies or the user made an agent definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentOrigin {
    /// Defined in Dailies' code: read-only, and never in the store.
    BuiltIn,
    /// Added by the user and kept in the store.
    Custom,
}

/// The hooks Dailies passes a built-in agent at each launch: they call the session's hook
/// route on the control endpoint with the launch's hook token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentHooks {
    /// Claude Code's, which report its agent state (AG-5).
    ClaudeCode,
    /// Codex's, which report the id of each conversation it starts or resumes (AG-7), and
    /// its agent state once the user trusted them in Codex's own review of new or changed
    /// hooks. Adding the state events changed them, so users who trusted the conversation
    /// hook alone see that review once more.
    Codex,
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
    pub fn after_exit(exit: &TerminalExit) -> Self {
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
    /// How the agent resumes its conversation; `None` when it can't, so it starts fresh
    /// every time.
    pub resume: Option<ResumeArgument>,
    pub origin: AgentOrigin,
    /// The hooks it is passed at launch; only a built-in agent has any.
    pub hooks: Option<AgentHooks>,
    /// What goes before each conversation id Dailies passes the agent, for an agent whose
    /// ids must start a certain way: `ses_` for the built-in `opencode`, as its ids start
    /// with `ses`. Only a built-in agent has one; a custom agent is passed the bare id.
    pub conversation_id_prefix: Option<&'static str>,
    /// How its state is known at launch. Only the built-in Claude Code's hooks report it
    /// from the start. The built-in Codex's is guessed until its hooks first report one, as
    /// Codex runs them only once the user trusted them; from then on they own it for that
    /// launch. Every other agent's, custom ones included, is guessed.
    pub state_source: StateSource,
}

/// What the user gives for a new custom agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentDraft {
    pub name: String,
    pub command: String,
    pub arguments: Vec<String>,
    pub prompt: Option<PromptArgument>,
    pub resume: Option<ResumeArgument>,
}

/// What an edit of a custom agent changes; `None` leaves that part as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentChanges {
    pub name: Option<String>,
    pub command: Option<String>,
    pub arguments: Option<Vec<String>>,
    /// `Some(None)` removes the prompt argument.
    pub prompt: Option<Option<PromptArgument>>,
    /// `Some(None)` removes the resume argument.
    pub resume: Option<Option<ResumeArgument>>,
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
            resume,
        } = draft;
        let name = check_name(&name)?;
        let agent = Self {
            key: AgentKey::for_name(&name),
            name,
            command,
            arguments,
            prompt,
            resume,
            origin: AgentOrigin::Custom,
            hooks: None,
            conversation_id_prefix: None,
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
            resume,
        } = changes;
        let agent = Self {
            key: self.key.clone(),
            name: name.map_or_else(|| Ok(self.name.clone()), |name| check_name(&name))?,
            command: command.unwrap_or_else(|| self.command.clone()),
            arguments: arguments.unwrap_or_else(|| self.arguments.clone()),
            prompt: prompt.unwrap_or_else(|| self.prompt.clone()),
            resume: resume.unwrap_or_else(|| self.resume.clone()),
            origin: AgentOrigin::Custom,
            hooks: None,
            conversation_id_prefix: None,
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
        if let Some(resume) = &self.resume
            && resume.has_empty_part()
        {
            return Err(AgentError::EmptyResume);
        }
        if let Some(ResumeArgument::Reported { .. }) = &self.resume
            && self.hooks != Some(AgentHooks::Codex)
        {
            return Err(AgentError::NothingReports);
        }
        let name = self.name.to_lowercase();
        if let Some(holder) = others.find(|other| other.name.to_lowercase() == name) {
            return Err(AgentError::NameTaken(holder.name.clone()));
        }
        Ok(())
    }

    /// How a launch in `conversation` puts the agent in it, `new_id` being the id a
    /// conversation it starts gets when the agent takes one. A new conversation resumes
    /// nothing; the current one is resumed as the resume argument says, and an agent
    /// without one starts fresh.
    pub fn conversation_launch(
        &self,
        conversation: Conversation<'_>,
        new_id: ConversationId,
    ) -> ConversationLaunch {
        let fresh = ConversationLaunch {
            arguments: Vec::new(),
            id: None,
        };
        let Some(resume) = &self.resume else {
            return fresh;
        };
        match (resume, conversation) {
            (ResumeArgument::Latest(_) | ResumeArgument::Reported { .. }, Conversation::New) => {
                fresh
            }
            (ResumeArgument::Latest(arguments), Conversation::Current(_))
            | (
                ResumeArgument::Exact {
                    latest: Some(arguments),
                    ..
                },
                Conversation::Current(None),
            ) => ConversationLaunch {
                arguments: arguments.clone(),
                id: None,
            },
            (
                ResumeArgument::Exact { resume_flag, .. }
                | ResumeArgument::Reported { resume_flag, .. },
                Conversation::Current(Some(id)),
            ) => ConversationLaunch {
                arguments: vec![resume_flag.clone(), self.conversation_argument(id)],
                id: Some(id.clone()),
            },
            (ResumeArgument::Reported { without_id, .. }, Conversation::Current(None)) => {
                ConversationLaunch {
                    arguments: without_id.clone(),
                    id: None,
                }
            }
            (
                ResumeArgument::Exact { start_flag, .. },
                Conversation::New | Conversation::Current(None),
            ) => ConversationLaunch {
                arguments: vec![start_flag.clone(), self.conversation_argument(&new_id)],
                id: Some(new_id),
            },
        }
    }

    /// The argument that names the conversation `id` to the agent: the id, after the
    /// agent's conversation id prefix when it has one.
    fn conversation_argument(&self, id: &ConversationId) -> String {
        format!("{}{id}", self.conversation_id_prefix.unwrap_or_default())
    }

    /// The full argument list that launches the agent: its command, its arguments, the
    /// `conversation` arguments that resume or start its conversation, the `extra`
    /// arguments Dailies adds, then `first_prompt` the way its prompt argument says.
    /// Without a first prompt, or a prompt argument, no prompt is added. The conversation
    /// arguments come before the rest, as Codex's are a subcommand.
    pub fn launch_arguments(
        &self,
        conversation: &[String],
        extra: &[String],
        first_prompt: Option<&str>,
    ) -> Vec<String> {
        let mut launch =
            Vec::with_capacity(self.arguments.len() + conversation.len() + extra.len() + 3);
        launch.push(self.command.clone());
        launch.extend(self.arguments.iter().cloned());
        launch.extend(conversation.iter().cloned());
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

impl ResumeArgument {
    /// It has a flag or an argument with nothing in it, or no arguments at all.
    fn has_empty_part(&self) -> bool {
        match self {
            Self::Latest(arguments) => {
                arguments.is_empty() || arguments.iter().any(String::is_empty)
            }
            Self::Exact {
                start_flag,
                resume_flag,
                ..
            } => start_flag.is_empty() || resume_flag.is_empty(),
            Self::Reported {
                resume_flag,
                without_id,
            } => resume_flag.is_empty() || without_id.iter().any(String::is_empty),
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
    let strings = |arguments: &[&str]| {
        arguments
            .iter()
            .map(|&argument| argument.to_owned())
            .collect()
    };
    let built_in = |key: &str, name: &str, command: &str, prompt| AgentDefinition {
        key: AgentKey(key.to_owned()),
        name: name.to_owned(),
        command: command.to_owned(),
        arguments: Vec::new(),
        prompt: Some(prompt),
        resume: None,
        origin: AgentOrigin::BuiltIn,
        hooks: None,
        conversation_id_prefix: None,
        state_source: StateSource::Guess,
    };
    vec![
        AgentDefinition {
            hooks: Some(AgentHooks::ClaudeCode),
            state_source: StateSource::Hooks,
            // `--continue` resumes sessions launched before their id was recorded.
            resume: Some(ResumeArgument::Exact {
                start_flag: "--session-id".to_owned(),
                resume_flag: "--resume".to_owned(),
                latest: Some(strings(&["--continue"])),
            }),
            ..built_in(
                "claude-code",
                "Claude Code",
                "claude",
                PromptArgument::Positional,
            )
        },
        // A subcommand. Without an id it opens Codex's picker of the checkout's
        // conversations; `--last` would take the latest, maybe another session's.
        AgentDefinition {
            hooks: Some(AgentHooks::Codex),
            resume: Some(ResumeArgument::Reported {
                resume_flag: "resume".to_owned(),
                without_id: strings(&["resume"]),
            }),
            ..built_in("codex", "Codex", "codex", PromptArgument::Positional)
        },
        // `-i` sends the prompt and stays interactive; `-p` would answer it and exit.
        // `--session-id` takes any id of `[A-Za-z0-9_-]` (Gemini CLI 0.41.0 on). A
        // conversation quit before its first prompt can't be resumed: Gemini refuses its
        // empty session file, and the failed resume shows the agent's exit (AG-7).
        // `--resume latest` resumes sessions launched before their id was recorded.
        AgentDefinition {
            resume: Some(ResumeArgument::Exact {
                start_flag: "--session-id".to_owned(),
                resume_flag: "--resume".to_owned(),
                latest: Some(strings(&["--resume", "latest"])),
            }),
            ..built_in(
                "gemini-cli",
                "Gemini CLI",
                "gemini",
                PromptArgument::Flag("-i".to_owned()),
            )
        },
        // `--session` opens the conversation with that id, or gives the id to the first
        // conversation when none has it yet, so every launch passes it. OpenCode's ids
        // start with `ses`. `--continue` resumes sessions launched before their id was
        // recorded.
        // Upstream, `--session` with `--prompt` sends the prompt again into the next new
        // conversation started in the same run (anomalyco/opencode#63979, open as of this
        // writing); drop this note once that fix ships.
        AgentDefinition {
            resume: Some(ResumeArgument::Exact {
                start_flag: "--session".to_owned(),
                resume_flag: "--session".to_owned(),
                latest: Some(strings(&["--continue"])),
            }),
            conversation_id_prefix: Some("ses_"),
            ..built_in(
                "opencode",
                "OpenCode",
                "opencode",
                PromptArgument::Flag("--prompt".to_owned()),
            )
        },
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
    /// A resume argument without arguments, or with an empty flag or argument.
    EmptyResume,
    /// A resume argument that waits for the agent to report its conversation, on an agent
    /// whose hooks don't.
    NothingReports,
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
            Self::EmptyResume => f.write_str(
                "an agent's resume argument needs its flags, or the arguments that resume the \
                 latest conversation, none of them empty",
            ),
            Self::NothingReports => f.write_str(
                "only a built-in agent whose hooks report its conversation can resume by the id \
                 it reports; give the flags that resume by an id Dailies picks, or the arguments \
                 that resume the latest conversation",
            ),
            Self::BuiltIn(name) => write!(
                f,
                "{name} is built in, so it can't be changed or removed; to run it differently, \
                 add a custom agent"
            ),
            Self::NoChanges => f.write_str(
                "there is nothing to change: give a new name, command, prompt argument or resume \
                 argument",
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
                built_in(key).launch_arguments(&[], &[], Some("fix the login bug")),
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
                built_in(key).launch_arguments(&[], &[], None),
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
            resume: None,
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
            positional.launch_arguments(&[], &[], Some("hi")),
            ["aider", "--model", "sonnet", "hi"]
        );
        assert_eq!(
            flag.launch_arguments(&[], &[], Some("hi")),
            ["aider", "--model", "sonnet", "--message", "hi"]
        );
        assert_eq!(
            none.launch_arguments(&[], &[], Some("hi")),
            ["aider", "--model", "sonnet"]
        );
        assert_eq!(
            flag.launch_arguments(&[], &[], None),
            ["aider", "--model", "sonnet"]
        );
    }

    #[test]
    fn only_the_built_in_claude_code_starts_with_its_state_from_its_hooks() {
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
            resume: None,
        });
        assert_eq!(claude.state_source, StateSource::Guess);
    }

    #[test]
    fn arguments_dailies_adds_go_after_the_agents_own_and_before_the_first_prompt() {
        let extra = ["--settings".to_owned(), "{}".to_owned()];
        assert_eq!(
            built_in("claude-code").launch_arguments(&[], &extra, Some("hi")),
            ["claude", "--settings", "{}", "hi"]
        );
        let flag = custom(draft(
            "Flag",
            Some(PromptArgument::Flag("--message".to_owned())),
        ));
        assert_eq!(
            flag.launch_arguments(&[], &extra, Some("hi")),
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

    /// A conversation id from `byte` repeated.
    fn id(byte: u8) -> ConversationId {
        ConversationId::from_random([byte; 16])
    }

    /// The full launch of `agent` in `conversation`, `new_id` being the id a new
    /// conversation gets, with `first_prompt`.
    fn launch(
        agent: &AgentDefinition,
        conversation: Conversation<'_>,
        new_id: ConversationId,
        first_prompt: Option<&str>,
    ) -> Vec<String> {
        let conversation = agent.conversation_launch(conversation, new_id);
        agent.launch_arguments(&conversation.arguments, &[], first_prompt)
    }

    #[test]
    fn a_conversation_id_is_a_version_4_uuid_made_from_random_bytes() {
        assert_eq!(
            ConversationId::from_random([0; 16]).as_str(),
            "00000000-0000-4000-8000-000000000000"
        );
        assert_eq!(
            ConversationId::from_random([0xff; 16]).as_str(),
            "ffffffff-ffff-4fff-bfff-ffffffffffff"
        );
        let parsed: ConversationId = "00000000-0000-4000-8000-000000000000".parse().unwrap();
        assert_eq!(parsed, ConversationId::from_random([0; 16]));
        for bad in [
            "",
            "not-a-uuid",
            "00000000-0000-4000-8000-00000000000g",
            "--resume",
        ] {
            assert!(bad.parse::<ConversationId>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn claude_code_starts_its_first_conversation_with_the_id_dailies_picks() {
        let claude = built_in("claude-code");

        let started = claude.conversation_launch(Conversation::New, id(1));

        assert_eq!(started.id, Some(id(1)));
        assert_eq!(
            claude.launch_arguments(&started.arguments, &[], Some("fix the bug")),
            [
                "claude",
                "--session-id",
                "01010101-0101-4101-8101-010101010101",
                "fix the bug"
            ]
        );
    }

    #[test]
    fn claude_code_resumes_its_current_conversation_by_its_id() {
        let claude = built_in("claude-code");
        let current = id(1);

        let resumed = claude.conversation_launch(Conversation::Current(Some(&current)), id(2));

        assert_eq!(resumed.id, Some(id(1)));
        assert_eq!(
            claude.launch_arguments(&resumed.arguments, &[], None),
            ["claude", "--resume", "01010101-0101-4101-8101-010101010101"]
        );
    }

    #[test]
    fn claude_code_launched_before_its_id_was_recorded_resumes_the_latest_conversation() {
        let claude = built_in("claude-code");

        let resumed = claude.conversation_launch(Conversation::Current(None), id(2));

        assert_eq!(resumed.id, None);
        assert_eq!(
            claude.launch_arguments(&resumed.arguments, &[], None),
            ["claude", "--continue"]
        );
    }

    #[test]
    fn codex_resumes_the_conversation_it_last_reported_by_its_id() {
        let codex = built_in("codex");
        let reported = id(1);

        let resumed = codex.conversation_launch(Conversation::Current(Some(&reported)), id(2));

        assert_eq!(resumed.id, Some(id(1)));
        assert_eq!(
            codex.launch_arguments(&resumed.arguments, &[], None),
            ["codex", "resume", "01010101-0101-4101-8101-010101010101"]
        );
    }

    #[test]
    fn codex_without_a_reported_conversation_opens_its_own_picker() {
        let codex = built_in("codex");

        let resumed = codex.conversation_launch(Conversation::Current(None), id(2));

        assert_eq!(resumed.id, None);
        assert_eq!(
            codex.launch_arguments(&resumed.arguments, &[], None),
            ["codex", "resume"]
        );
    }

    #[test]
    fn codex_starts_a_new_conversation_without_an_id_until_it_reports_one() {
        let codex = built_in("codex");

        let started = codex.conversation_launch(Conversation::New, id(2));

        assert_eq!(started.id, None);
        assert_eq!(
            codex.launch_arguments(&started.arguments, &[], Some("fix the bug")),
            ["codex", "fix the bug"]
        );
    }

    #[test]
    fn gemini_cli_starts_its_first_conversation_with_the_id_dailies_picks() {
        let gemini = built_in("gemini-cli");

        let started = gemini.conversation_launch(Conversation::New, id(1));

        assert_eq!(started.id, Some(id(1)));
        assert_eq!(
            gemini.launch_arguments(&started.arguments, &[], Some("fix the bug")),
            [
                "gemini",
                "--session-id",
                "01010101-0101-4101-8101-010101010101",
                "-i",
                "fix the bug"
            ]
        );
    }

    #[test]
    fn gemini_cli_resumes_its_current_conversation_by_its_id() {
        let gemini = built_in("gemini-cli");
        let current = id(1);

        let resumed = gemini.conversation_launch(Conversation::Current(Some(&current)), id(2));

        assert_eq!(resumed.id, Some(id(1)));
        assert_eq!(
            gemini.launch_arguments(&resumed.arguments, &[], None),
            ["gemini", "--resume", "01010101-0101-4101-8101-010101010101"]
        );
    }

    #[test]
    fn opencode_passes_its_conversation_id_with_the_ses_prefix_at_every_launch() {
        let opencode = built_in("opencode");
        let current = id(1);

        let started = opencode.conversation_launch(Conversation::New, id(1));
        let resumed = opencode.conversation_launch(Conversation::Current(Some(&current)), id(2));

        assert_eq!(started.id, Some(id(1)));
        assert_eq!(
            opencode.launch_arguments(&started.arguments, &[], Some("fix the bug")),
            [
                "opencode",
                "--session",
                "ses_01010101-0101-4101-8101-010101010101",
                "--prompt",
                "fix the bug"
            ]
        );
        assert_eq!(resumed.id, Some(id(1)));
        assert_eq!(
            opencode.launch_arguments(&resumed.arguments, &[], None),
            [
                "opencode",
                "--session",
                "ses_01010101-0101-4101-8101-010101010101"
            ]
        );
    }

    #[test]
    fn a_custom_agent_that_takes_ids_gets_them_without_a_prefix() {
        let exact = custom(AgentDraft {
            resume: Some(ResumeArgument::Exact {
                start_flag: "--session".to_owned(),
                resume_flag: "--session".to_owned(),
                latest: None,
            }),
            ..draft("My OpenCode", None)
        });

        let started = exact.conversation_launch(Conversation::New, id(1));

        assert_eq!(
            started.arguments,
            ["--session", "01010101-0101-4101-8101-010101010101"]
        );
    }

    #[test]
    fn gemini_cli_and_opencode_launched_before_their_id_was_recorded_resume_the_latest() {
        let cases = [
            ("gemini-cli", vec!["gemini", "--resume", "latest"]),
            ("opencode", vec!["opencode", "--continue"]),
        ];
        for (key, expected) in cases {
            let agent = built_in(key);
            let resumed = agent.conversation_launch(Conversation::Current(None), id(1));
            assert_eq!(resumed.id, None, "{key}");
            assert_eq!(
                agent.launch_arguments(&resumed.arguments, &[], None),
                expected,
                "{key}"
            );
        }
    }

    #[test]
    fn a_new_conversation_launches_without_resuming_and_gets_a_new_id_when_the_agent_takes_one() {
        let cases = [
            (
                "claude-code",
                vec![
                    "claude",
                    "--session-id",
                    "02020202-0202-4202-8202-020202020202",
                ],
            ),
            ("codex", vec!["codex"]),
            (
                "gemini-cli",
                vec![
                    "gemini",
                    "--session-id",
                    "02020202-0202-4202-8202-020202020202",
                ],
            ),
            (
                "opencode",
                vec![
                    "opencode",
                    "--session",
                    "ses_02020202-0202-4202-8202-020202020202",
                ],
            ),
        ];
        for (key, expected) in cases {
            assert_eq!(
                launch(&built_in(key), Conversation::New, id(2), None),
                expected,
                "{key}"
            );
        }
    }

    #[test]
    fn conversation_arguments_go_after_the_agents_own_and_before_those_dailies_adds() {
        let latest = AgentDefinition {
            resume: Some(ResumeArgument::Latest(vec!["--continue".to_owned()])),
            ..custom(draft("Latest", Some(PromptArgument::Positional)))
        };
        let resumed = latest.conversation_launch(Conversation::Current(None), id(1));

        assert_eq!(
            latest.launch_arguments(&resumed.arguments, &["--settings".to_owned()], None),
            ["aider", "--model", "sonnet", "--continue", "--settings"]
        );
    }

    #[test]
    fn a_custom_agent_without_a_resume_argument_starts_fresh_every_time() {
        let none = custom(draft("None", Some(PromptArgument::Positional)));
        let current = id(1);

        for conversation in [Conversation::New, Conversation::Current(Some(&current))] {
            let launched = none.conversation_launch(conversation, id(2));
            assert_eq!(launched.id, None);
            assert_eq!(
                none.launch_arguments(&launched.arguments, &[], None),
                ["aider", "--model", "sonnet"]
            );
        }
    }

    #[test]
    fn a_custom_agent_that_takes_ids_starts_one_when_its_session_has_none_yet() {
        let exact = custom(AgentDraft {
            resume: Some(ResumeArgument::Exact {
                start_flag: "--id".to_owned(),
                resume_flag: "--resume".to_owned(),
                latest: None,
            }),
            ..draft("Exact", None)
        });
        let current = id(1);

        let fresh = exact.conversation_launch(Conversation::Current(None), id(2));
        let resumed = exact.conversation_launch(Conversation::Current(Some(&current)), id(2));

        assert_eq!(fresh.id, Some(id(2)));
        assert_eq!(
            fresh.arguments,
            ["--id", "02020202-0202-4202-8202-020202020202"]
        );
        assert_eq!(resumed.id, Some(id(1)));
        assert_eq!(
            resumed.arguments,
            ["--resume", "01010101-0101-4101-8101-010101010101"]
        );
    }

    #[test]
    fn a_resume_argument_with_nothing_in_it_is_refused() {
        let cases = [
            ResumeArgument::Latest(Vec::new()),
            ResumeArgument::Latest(vec![String::new()]),
            ResumeArgument::Exact {
                start_flag: String::new(),
                resume_flag: "--resume".to_owned(),
                latest: None,
            },
            ResumeArgument::Exact {
                start_flag: "--id".to_owned(),
                resume_flag: String::new(),
                latest: None,
            },
        ];
        for resume in cases {
            let refused = AgentDefinition::custom(
                AgentDraft {
                    resume: Some(resume.clone()),
                    ..draft("Aider", None)
                },
                &built_ins(),
            );
            assert_eq!(refused, Err(AgentError::EmptyResume), "{resume:?}");
        }
    }

    #[test]
    fn a_custom_agent_cant_resume_by_a_reported_id_as_nothing_reports_one() {
        let refused = AgentDefinition::custom(
            AgentDraft {
                resume: Some(ResumeArgument::Reported {
                    resume_flag: "resume".to_owned(),
                    without_id: vec!["resume".to_owned()],
                }),
                ..draft("Aider", None)
            },
            &built_ins(),
        );

        assert_eq!(refused, Err(AgentError::NothingReports));
    }

    #[test]
    fn an_agent_that_exits_with_code_zero_is_done_and_any_other_exit_is_an_error() {
        let exit = |code, signal: Option<&str>| TerminalExit {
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
