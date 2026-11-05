//! The effective config (PR-2, PR-5, ADR-0008): the stack preset, then `.dailies.toml`,
//! then `.dailies.local.toml`, each value remembering which of them it came from.
//!
//! A value a later source sets replaces the one before it, and a list replaces the whole
//! list (so a project that lists `[[install]]` states all of its dependency pairs). The two
//! tables of named entries, `[env.set]` and `[processes]`, merge entry by entry instead.

use std::collections::BTreeMap;
use std::fmt;

use super::placeholders::Template;
use super::presets::Stack;
use super::schema::{
    AdminTable, BaseBranch, ConnectionTable, CopyTable, DatabaseTable, DependencyPair, EnvTable,
    HooksTable, Layer, ProcessesTable, ProxyTable,
};
use crate::checkout_path::CheckoutPath;
use crate::database::DatabaseMode;
use crate::env_file::EnvKey;
use crate::environment::{LifecycleHook, ProcessName, ProcessSourceKind, ProcessSpec};
use crate::session::SessionMode;

/// Where a config value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    /// The project's stack preset.
    Preset(Stack),
    /// `.dailies.toml`.
    File,
    /// `.dailies.local.toml`.
    Local,
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preset(stack) => write!(f, "{stack} preset"),
            Self::File => f.write_str(super::FILE),
            Self::Local => f.write_str(super::LOCAL_FILE),
        }
    }
}

/// A config value and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sourced<T> {
    pub value: T,
    pub origin: Origin,
}

/// The effective config of a checkout. Each field is what the last source to set it said,
/// and is `None` (or empty) when no source set it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    pub stack: Option<Sourced<Stack>>,
    pub default_mode: Option<Sourced<SessionMode>>,
    pub base_branch: Option<Sourced<BaseBranch>>,
    pub copy: CopyConfig,
    pub env: EnvConfig,
    pub database: DatabaseConfig,
    pub hooks: HooksConfig,
    pub install: Option<Sourced<Vec<DependencyPair>>>,
    pub processes: ProcessesConfig,
    pub proxy: ProxyConfig,
}

/// `[copy]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopyConfig {
    pub files: Option<Sourced<Vec<CheckoutPath>>>,
    pub link: Option<Sourced<Vec<CheckoutPath>>>,
}

/// `[env]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvConfig {
    pub file: Option<Sourced<CheckoutPath>>,
    pub set: BTreeMap<EnvKey, Sourced<Template>>,
}

/// `[database]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DatabaseConfig {
    pub mode: Option<Sourced<DatabaseMode>>,
    pub after: Option<Sourced<Template>>,
    pub connection: ConnectionConfig,
    pub admin: AdminConfig,
}

/// `[database.connection]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectionConfig {
    pub keys: Option<Sourced<String>>,
}

/// `[database.admin]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdminConfig {
    pub user: Option<Sourced<String>>,
    pub password_env: Option<Sourced<String>>,
}

/// `[hooks]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HooksConfig {
    pub after_create: Option<Sourced<Vec<Template>>>,
    pub before_start: Option<Sourced<Vec<Template>>>,
    pub before_delete: Option<Sourced<Vec<Template>>>,
}

impl HooksConfig {
    /// The commands `hook` runs, in the order they run; none when no source lists any.
    pub fn commands(&self, hook: LifecycleHook) -> &[Template] {
        let commands = match hook {
            LifecycleHook::AfterCreate => &self.after_create,
            LifecycleHook::BeforeStart => &self.before_start,
            LifecycleHook::BeforeDelete => &self.before_delete,
        };
        commands.as_ref().map_or(&[], |commands| &commands.value)
    }
}

/// `[processes]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessesConfig {
    pub from: Option<Sourced<ProcessSourceKind>>,
    pub entries: BTreeMap<ProcessName, Sourced<Template>>,
    /// What the stack preset runs in place of the processes `from` lists, when the checkout
    /// doesn't have that source (Laravel without `artisan dev`). Not part of any file, so
    /// `entries` still add to or replace these.
    pub fallback: Vec<ProcessSpec>,
}

/// `[proxy]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProxyConfig {
    pub process: Option<Sourced<ProcessName>>,
}

impl Config {
    /// Merges `.dailies.toml` (`file`) and `.dailies.local.toml` (`local`) over the preset
    /// of the stack either names, the local file's first. `has_file` says whether the
    /// checkout has a file with this name at its top, for presets that depend on it.
    pub fn merge(file: Layer, local: Layer, has_file: impl Fn(&str) -> bool) -> Self {
        let mut config = Self::default();
        if let Some(stack) = local.stack.or(file.stack) {
            config.apply(stack.preset(&has_file), Origin::Preset(stack));
            config.processes.fallback = stack.fallback_processes(&has_file);
        }
        config.apply(file, Origin::File);
        config.apply(local, Origin::Local);
        config
    }

    /// Lays `layer` over what is merged so far. Every field is named, so a new key in the
    /// schema can't be left out of the merge.
    fn apply(&mut self, layer: Layer, origin: Origin) {
        let Layer {
            stack,
            default_mode,
            base_branch,
            copy: CopyTable { files, link },
            env: EnvTable { file, set },
            database:
                DatabaseTable {
                    mode,
                    after,
                    connection: ConnectionTable { keys },
                    admin: AdminTable { user, password_env },
                },
            hooks:
                HooksTable {
                    after_create,
                    before_start,
                    before_delete,
                },
            install,
            processes: ProcessesTable { from, entries },
            proxy: ProxyTable { process },
        } = layer;

        replace(&mut self.stack, stack, origin);
        replace(&mut self.default_mode, default_mode, origin);
        replace(&mut self.base_branch, base_branch, origin);
        replace(&mut self.copy.files, files, origin);
        replace(&mut self.copy.link, link, origin);
        replace(&mut self.env.file, file, origin);
        merge_entries(&mut self.env.set, set, origin);
        replace(&mut self.database.mode, mode, origin);
        replace(&mut self.database.after, after, origin);
        replace(&mut self.database.connection.keys, keys, origin);
        replace(&mut self.database.admin.user, user, origin);
        replace(&mut self.database.admin.password_env, password_env, origin);
        replace(&mut self.hooks.after_create, after_create, origin);
        replace(&mut self.hooks.before_start, before_start, origin);
        replace(&mut self.hooks.before_delete, before_delete, origin);
        replace(&mut self.install, install, origin);
        replace(&mut self.processes.from, from, origin);
        merge_entries(&mut self.processes.entries, entries, origin);
        replace(&mut self.proxy.process, process, origin);
    }
}

/// Puts `value`, when the layer sets it, in place of what `slot` holds.
fn replace<T>(slot: &mut Option<Sourced<T>>, value: Option<T>, origin: Origin) {
    if let Some(value) = value {
        *slot = Some(Sourced { value, origin });
    }
}

/// Adds each of `entries` to `table`, replacing an entry of the same name.
fn merge_entries<K: Ord, V>(
    table: &mut BTreeMap<K, Sourced<V>>,
    entries: BTreeMap<K, V>,
    origin: Origin,
) {
    table.extend(
        entries
            .into_iter()
            .map(|(key, value)| (key, Sourced { value, origin })),
    );
}
