//! The shape of `.dailies.toml` and `.dailies.local.toml` (PR-2, requirements §9). Both
//! files, and every stack preset, are a [`Layer`]: what that one source sets, and nothing
//! for what it leaves out. A key the schema doesn't know is an error.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use indexmap::IndexMap;
use serde::Deserialize;
use serde::de::{self, Deserializer, MapAccess, Visitor};

use super::placeholders::Template;
use super::presets::Stack;
use crate::checkout_path::CheckoutPath;
use crate::database::DatabaseMode;
use crate::env_file::EnvKey;
use crate::environment::{ProcessName, ProcessSourceKind};
use crate::pull_request::LandingMode;
use crate::session::SessionMode;

/// What one config source sets: a stack preset, `.dailies.toml` or `.dailies.local.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    /// The stack preset the config builds on.
    pub stack: Option<Stack>,
    /// Whether a new session is a worktree session or a single session (SE-3).
    pub default_mode: Option<SessionMode>,
    /// The branch a worktree session starts from (SE-11).
    pub base_branch: Option<BaseBranch>,
    /// How worktree sessions reach their base branch (RV-5, RV-9).
    pub landing: Option<LandingMode>,
    #[serde(default)]
    pub copy: CopyTable,
    #[serde(default)]
    pub env: EnvTable,
    #[serde(default)]
    pub database: DatabaseTable,
    #[serde(default)]
    pub hooks: HooksTable,
    /// `[[install]]`: the dependency pairs (EN-2).
    pub install: Option<Vec<DependencyPair>>,
    #[serde(default)]
    pub processes: ProcessesTable,
    #[serde(default)]
    pub proxy: ProxyTable,
}

impl Layer {
    /// Parses the text of a config file.
    pub fn parse(text: &str) -> Result<Self, SchemaError> {
        toml::from_str(text).map_err(|error| SchemaError::new(text, &error))
    }
}

/// The branch a worktree session starts from.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub enum BaseBranch {
    /// Whatever branch the main checkout has checked out when the session is created.
    MainCheckout,
    /// The branch with this name.
    Named(String),
}

impl TryFrom<String> for BaseBranch {
    type Error = EmptyBaseBranch;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        if name.trim().is_empty() {
            Err(EmptyBaseBranch)
        } else {
            Ok(Self::Named(name))
        }
    }
}

/// A `base_branch` with no name in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmptyBaseBranch;

impl fmt::Display for EmptyBaseBranch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("base_branch can't be empty; leave it out to use the main checkout's branch")
    }
}

impl Error for EmptyBaseBranch {}

/// `[copy]`: gitignored files to bring into each worktree (EN-1).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyTable {
    /// Copied into each worktree.
    pub files: Option<Vec<CheckoutPath>>,
    /// Symlinked to the main checkout.
    pub link: Option<Vec<CheckoutPath>>,
}

/// `[env]`: the session's env file (EN-4).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvTable {
    /// The env file Dailies rewrites, relative to the worktree.
    pub file: Option<CheckoutPath>,
    /// `[env.set]`: the values rewritten in the session's env file, by key.
    #[serde(default)]
    pub set: IndexMap<EnvKey, Template>,
}

/// `[database]`: the session database (EN-3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatabaseTable {
    pub mode: Option<DatabaseMode>,
    /// Runs after the session database is cloned or created empty.
    pub after: Option<Template>,
    #[serde(default)]
    pub connection: ConnectionTable,
    #[serde(default)]
    pub admin: AdminTable,
}

/// `[database.connection]`: where the connection is read from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionTable {
    /// The env file keys that hold the connection, such as `DB_*`.
    pub keys: Option<String>,
}

/// `[database.admin]`: the login that creates session databases (ADR-0007).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdminTable {
    pub user: Option<String>,
    /// The env file key that holds the admin password.
    pub password_env: Option<String>,
}

/// `[hooks]`: commands run at points of a session's life (EN-8).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HooksTable {
    pub after_create: Option<Vec<Template>>,
    pub before_start: Option<Vec<Template>>,
    pub before_delete: Option<Vec<Template>>,
}

/// One `[[install]]` entry: a lockfile, the directory installed from it, and the command
/// that installs it (EN-2). Both paths are relative to the checkout's top folder, where the
/// commands run.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DependencyPair {
    pub lockfile: CheckoutPath,
    pub dir: CheckoutPath,
    pub command: Template,
    /// Runs only when the folder was cloned from the main checkout, for what the install
    /// command would have done besides making the folder, such as Composer's scripts.
    pub after_clone: Option<Template>,
}

/// `[processes]` (EN-5): `from` names the process source, and every other key is a process
/// and its command. So no process can be named `from`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessesTable {
    pub from: Option<ProcessSourceKind>,
    /// Processes that add to, or replace by name, the ones the source lists.
    pub entries: BTreeMap<ProcessName, Template>,
}

impl<'de> Deserialize<'de> for ProcessesTable {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TableVisitor;

        impl<'de> Visitor<'de> for TableVisitor {
            type Value = ProcessesTable;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a table of process names and commands")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<ProcessesTable, A::Error> {
                let mut table = ProcessesTable::default();
                while let Some(key) = map.next_key()? {
                    match key {
                        ProcessesKey::From => table.from = Some(map.next_value()?),
                        ProcessesKey::Process(name) => {
                            table.entries.insert(name, map.next_value()?);
                        }
                    }
                }
                Ok(table)
            }
        }

        deserializer.deserialize_map(TableVisitor)
    }
}

/// A key of `[processes]`. Parsed as the key itself, so a bad name is reported at its line.
enum ProcessesKey {
    From,
    Process(ProcessName),
}

impl<'de> Deserialize<'de> for ProcessesKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = String::deserialize(deserializer)?;
        if key == "from" {
            return Ok(Self::From);
        }
        key.parse().map(Self::Process).map_err(de::Error::custom)
    }
}

/// `[proxy]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProxyTable {
    /// The process that receives the session URL (EN-5).
    pub process: Option<ProcessName>,
}

/// Why a config file's text isn't a valid [`Layer`]: not TOML, a key the schema doesn't
/// know, or a value it can't take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaError {
    line: Option<usize>,
    message: String,
}

impl SchemaError {
    fn new(text: &str, error: &toml::de::Error) -> Self {
        let line = error
            .span()
            .and_then(|span| text.get(..span.start))
            .map(|before| before.matches('\n').count() + 1);
        Self {
            line,
            message: error.message().to_owned(),
        }
    }

    /// The line the error is on, counting from 1.
    pub fn line(&self) -> Option<usize> {
        self.line
    }
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl Error for SchemaError {}
