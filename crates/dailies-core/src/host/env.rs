//! The environment variables the host starts every program with: environment processes,
//! hooks, install commands, git and the browser. They are the ones the host inherited, or
//! the ones its login shell set (see [`LoginShell`](super::LoginShell)), read once at start.
//!
//! The host can't change its own process environment (`std::env::set_var` is `unsafe`), so
//! it holds the variables and gives them to each program it starts.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dailies_agents::detect;
use tokio::process::Command;

/// The variables the host starts programs with. Cheap to clone.
#[derive(Debug, Clone, Default)]
pub(crate) struct HostEnv {
    /// `None` when the host passes on the variables it inherited.
    vars: Option<Arc<BTreeMap<OsString, OsString>>>,
}

impl HostEnv {
    /// The variables the host process inherited, as programs it starts would get anyway.
    pub(crate) fn inherited() -> Self {
        Self::default()
    }

    /// Exactly `vars`, in place of the inherited ones.
    pub(crate) fn resolved(vars: BTreeMap<OsString, OsString>) -> Self {
        Self {
            vars: Some(Arc::new(vars)),
        }
    }

    /// The variable `name`, if it is set.
    pub(crate) fn var(&self, name: &str) -> Option<OsString> {
        match &self.vars {
            Some(vars) => vars.get(OsStr::new(name)).cloned(),
            None => std::env::var_os(name),
        }
    }

    /// Every variable programs run with.
    pub(crate) fn vars(&self) -> BTreeMap<OsString, OsString> {
        match &self.vars {
            Some(vars) => vars.as_ref().clone(),
            None => std::env::vars_os().collect(),
        }
    }

    /// The `PATH` programs run with, empty when it isn't set.
    pub(crate) fn path(&self) -> OsString {
        self.var("PATH").unwrap_or_default()
    }

    /// Where an agent's `command` is (AG-1): on the `PATH` programs run with, or else in a
    /// folder an agent installer uses under the user's home (`HOME`), which an app opened
    /// from the desktop may not have on its `PATH`. It looks at files, so it blocks.
    pub(crate) fn find_agent(&self, command: &str) -> Option<PathBuf> {
        let fallback = self
            .var("HOME")
            .map(|home| detect::installer_folders(Path::new(&home)))
            .unwrap_or_default();
        detect::find_agent(command, &self.path(), &fallback)
    }

    /// A command that runs `program` with these variables. A bare `program` is looked up
    /// on their `PATH`.
    pub(crate) fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(program);
        if let Some(vars) = &self.vars {
            command.env_clear().envs(vars.iter());
        }
        command
    }
}
