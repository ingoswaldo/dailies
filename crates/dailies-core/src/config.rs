//! Reads a checkout's effective config (PR-2, PR-5): `.dailies.toml` from the checkout and
//! `.dailies.local.toml` from the project's main checkout, where it stays because it is
//! gitignored, merged over the stack preset they name.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use dailies_domain::config::merge::Config;
use dailies_domain::config::schema::{Layer, SchemaError};
use dailies_domain::config::{FILE, LOCAL_FILE};

/// The effective config of `checkout`, a checkout of the project whose main checkout is
/// `main_checkout` (which may be the same folder). A missing file sets nothing.
pub(crate) async fn load(checkout: &Path, main_checkout: &Path) -> Result<Config, ConfigError> {
    let file = read_layer(&checkout.join(FILE)).await?;
    load_over(file, checkout, main_checkout).await
}

/// The effective config of `checkout` if its `.dailies.toml` set what `file` sets, such as
/// the draft Add project would write.
pub(crate) async fn load_over(
    file: Layer,
    checkout: &Path,
    main_checkout: &Path,
) -> Result<Config, ConfigError> {
    let local = read_layer(&main_checkout.join(LOCAL_FILE)).await?;
    let top_level = file_names(checkout).await?;
    Ok(Config::merge(file, local, |name| top_level.contains(name)))
}

/// Whether the main checkout has a `.dailies.toml` that `checkout` lacks: the file isn't
/// committed to the branch `checkout` came from, so [`load`] would read none for it.
pub(crate) async fn is_file_only_in_main_checkout(
    checkout: &Path,
    main_checkout: &Path,
) -> Result<bool, ConfigError> {
    Ok(!has_file(checkout).await? && has_file(main_checkout).await?)
}

/// Whether `checkout` has a `.dailies.toml`.
pub(crate) async fn has_file(checkout: &Path) -> Result<bool, ConfigError> {
    let path = checkout.join(FILE);
    tokio::fs::try_exists(&path)
        .await
        .map_err(|source| ConfigError::Read { path, source })
}

async fn read_layer(path: &Path) -> Result<Layer, ConfigError> {
    match read_text(path).await? {
        Some(text) => parse_layer(path, &text),
        None => Ok(Layer::default()),
    }
}

/// The text of the config file at `path`, or `None` when there is none.
pub(crate) async fn read_text(path: &Path) -> Result<Option<String>, ConfigError> {
    match tokio::fs::read_to_string(path).await {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ConfigError::Read {
            path: path.to_owned(),
            source,
        }),
    }
}

/// Parses `text`, the config file at `path`.
pub(crate) fn parse_layer(path: &Path, text: &str) -> Result<Layer, ConfigError> {
    Layer::parse(text).map_err(|source| ConfigError::Invalid {
        path: path.to_owned(),
        source,
    })
}

/// The names in the top folder of `checkout`, which presets look at (lockfiles, say).
pub(crate) async fn file_names(checkout: &Path) -> Result<HashSet<String>, ConfigError> {
    let read_failed = |source| ConfigError::Read {
        path: checkout.to_owned(),
        source,
    };
    let mut entries = tokio::fs::read_dir(checkout).await.map_err(read_failed)?;
    let mut names = HashSet::new();
    while let Some(entry) = entries.next_entry().await.map_err(read_failed)? {
        names.insert(entry.file_name().to_string_lossy().into_owned());
    }
    Ok(names)
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ConfigError {
    #[error("could not read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// The file names a key, value or placeholder the schema doesn't know.
    #[error("{} is not valid", path.display())]
    Invalid {
        path: PathBuf,
        #[source]
        source: SchemaError,
    },
}
