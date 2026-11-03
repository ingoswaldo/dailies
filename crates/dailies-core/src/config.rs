//! Reads a checkout's `.dailies.toml` (PR-2). For now only its `[processes]` table, as
//! `name = "command"` entries; the full schema, stack presets and `.dailies.local.toml`
//! replace this reader later.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use dailies_domain::environment::{ProcessNameError, ProcessSpec};
use serde::Deserialize;

/// The per-repository config file.
pub(crate) const CONFIG_FILE: &str = ".dailies.toml";

/// The part of `.dailies.toml` this reader understands; other keys are left for later.
#[derive(Debug, Deserialize)]
struct ConfigFile {
    #[serde(default)]
    processes: BTreeMap<String, String>,
}

/// The processes `.dailies.toml` in `checkout` lists, by name. None when there is no file.
pub(crate) async fn read_processes(checkout: &Path) -> Result<Vec<ProcessSpec>, ConfigError> {
    let path = checkout.join(CONFIG_FILE);
    let text = match tokio::fs::read_to_string(&path).await {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(ConfigError::Read { path, source }),
    };
    let file: ConfigFile = toml::from_str(&text).map_err(|source| ConfigError::Parse {
        path: path.clone(),
        source: Box::new(source),
    })?;
    file.processes
        .into_iter()
        .map(|(name, command)| {
            if name == "from" {
                return Err(ConfigError::ProcessSource { path: path.clone() });
            }
            let name = name.parse().map_err(|source| ConfigError::ProcessName {
                path: path.clone(),
                source,
            })?;
            Ok(ProcessSpec { name, command })
        })
        .collect()
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ConfigError {
    #[error("could not read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} is not valid", path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: Box<toml::de::Error>,
    },
    #[error(
        "{}: `from` in [processes] is not supported yet; list each process as name = \"command\"",
        path.display()
    )]
    ProcessSource { path: PathBuf },
    #[error("{}: a [processes] entry has a bad name", path.display())]
    ProcessName {
        path: PathBuf,
        #[source]
        source: ProcessNameError,
    },
}
