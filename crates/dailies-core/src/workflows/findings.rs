//! What a project's folder shows, read from its files and its effective config, never by
//! running a command: the overview's project chips and the project preview's findings.
//! Whatever can't be read is left out, never an error.

use std::collections::HashSet;
use std::path::Path;

use dailies_domain::config::FILE;
use dailies_domain::config::merge::Config;
use dailies_domain::config::presets::Stack;
use dailies_domain::database::{Connection, key_prefix};
use serde::Deserialize;
use tracing::debug;

use super::database::read_connection;
use crate::env;
use crate::view_models::FindingView;

/// The file at the top of a Laravel repository that makes Laravel the suggested preset.
pub(crate) const LARAVEL_MARKER: &str = "artisan";

/// The lockfile that says which Laravel version a repository is on.
const COMPOSER_LOCK: &str = "composer.lock";

/// The Composer package that is Laravel itself.
const LARAVEL_FRAMEWORK: &str = "laravel/framework";

/// Between the items of one line of evidence.
const AND: &str = " · ";

/// What the checkout at `checkout`, whose top folder holds `top_level`, showed with
/// `config`, in order: the `suggested` stack, the database, the processes and the
/// dependencies.
pub(crate) async fn findings(
    config: &Config,
    suggested: Option<Stack>,
    checkout: &Path,
    top_level: &HashSet<String>,
) -> Vec<FindingView> {
    let mut findings = Vec::new();
    if let Some(stack) = suggested {
        findings.push(stack_finding(stack, checkout, top_level).await);
    }
    findings.extend(database(config, checkout).await);
    findings.extend(processes(config));
    findings.extend(dependencies(config, top_level));
    findings
}

/// The database the env file of the main checkout at `checkout` names, through the env
/// file and `[database.connection] keys` of `config`: labelled `MySQL on Sail`, `MySQL` or
/// `SQLite`, with the setting that decided it and where it leads. `None` when the config
/// names no keys, or the env file is missing or names no supported engine.
pub(crate) async fn database(config: &Config, checkout: &Path) -> Option<FindingView> {
    let keys = config.database.connection.keys.as_ref()?;
    let prefix = key_prefix(&keys.value)?;
    let env_file = config
        .env
        .file
        .as_ref()
        .map_or_else(env::default_env_file, |file| file.value.clone());
    let (connection, _) = read_connection(&config.database, checkout, &env_file, checkout)
        .await
        .inspect_err(|error| {
            debug!(checkout = %checkout.display(), %error, "no database to show");
        })
        .ok()?;
    let (label, setting, leads_to) = match &connection {
        Connection::Sqlite(file) => (
            "SQLite",
            format!("{prefix}CONNECTION=sqlite"),
            file.to_string(),
        ),
        Connection::Mysql(mysql) => (
            if mysql.is_sail() {
                "MySQL on Sail"
            } else {
                "MySQL"
            },
            mysql.named_host.as_ref().map_or_else(
                || format!("{prefix}CONNECTION=mysql"),
                |host| format!("{prefix}HOST={host}"),
            ),
            mysql.server.to_string(),
        ),
    };
    Some(FindingView {
        label: label.to_owned(),
        evidence: format!("{env_file} {setting} → {leads_to}"),
    })
}

/// Where the processes of `config` come from: its process source's dev runner, such as
/// `php artisan dev`, or else `.dailies.toml` when it lists `[processes]`.
pub(crate) fn process_source(config: &Config) -> Option<String> {
    match &config.processes.from {
        Some(from) => Some(from.value.runner().to_owned()),
        None if !config.processes.entries.is_empty() => Some(format!("processes in {FILE}")),
        None => None,
    }
}

/// The stack preset a repository showed: Laravel, with its major version and
/// `composer.lock` in the evidence when that file says it.
async fn stack_finding(stack: Stack, checkout: &Path, top_level: &HashSet<String>) -> FindingView {
    match stack {
        Stack::Laravel => {
            let version = if top_level.contains(COMPOSER_LOCK) {
                locked_version(checkout).await
            } else {
                None
            };
            let (label, checked) = match version {
                Some(major) => (
                    format!("Laravel {major}"),
                    [LARAVEL_MARKER, COMPOSER_LOCK].join(AND),
                ),
                None => ("Laravel".to_owned(), LARAVEL_MARKER.to_owned()),
            };
            FindingView {
                label,
                evidence: format!("{checked} → {stack} stack preset"),
            }
        }
    }
}

/// The major Laravel version the `composer.lock` of `checkout` locks, if it says one.
async fn locked_version(checkout: &Path) -> Option<u32> {
    let path = checkout.join(COMPOSER_LOCK);
    let lock = tokio::fs::read_to_string(&path)
        .await
        .inspect_err(|error| debug!(path = %path.display(), %error, "could not read composer.lock"))
        .ok()?;
    let major = locked_major(&lock, LARAVEL_FRAMEWORK);
    if major.is_none() {
        debug!(path = %path.display(), "composer.lock locks no Laravel version");
    }
    major
}

/// The processes of `config`: the command its process source runs, or else the names of
/// its `[processes]`.
fn processes(config: &Config) -> Option<FindingView> {
    let evidence = match &config.processes.from {
        Some(from) => from.value.list_command().to_owned(),
        None if !config.processes.entries.is_empty() => {
            let names: Vec<String> = config
                .processes
                .entries
                .keys()
                .map(ToString::to_string)
                .collect();
            format!("[processes] {}", names.join(AND))
        }
        None => return None,
    };
    Some(FindingView {
        label: "Processes".to_owned(),
        evidence,
    })
}

/// The `[[install]]` pairs of `config` whose lockfile is in `top_level`.
fn dependencies(config: &Config, top_level: &HashSet<String>) -> Option<FindingView> {
    let pairs: Vec<String> = config
        .install
        .iter()
        .flat_map(|install| &install.value)
        .filter(|pair| top_level.contains(pair.lockfile.as_str()))
        .map(|pair| format!("{} → {}", pair.lockfile, pair.dir))
        .collect();
    (!pairs.is_empty()).then(|| FindingView {
        label: "Dependencies".to_owned(),
        evidence: pairs.join(AND),
    })
}

/// The major version `lock`, the text of a `composer.lock`, locks `package` at: 13 for
/// `v13.2.0` or `13.x-dev`. `None` when `lock` isn't one, or doesn't lock `package` at a
/// numbered version.
fn locked_major(lock: &str, package: &str) -> Option<u32> {
    #[derive(Deserialize)]
    struct Lock {
        #[serde(default)]
        packages: Vec<Package>,
    }
    #[derive(Deserialize)]
    struct Package {
        name: String,
        version: String,
    }

    let lock: Lock = serde_json::from_str(lock).ok()?;
    let version = lock
        .packages
        .into_iter()
        .find(|locked| locked.name == package)?
        .version;
    let version = version.strip_prefix('v').unwrap_or(&version);
    version.split('.').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_major_version_is_read_from_the_locked_package() {
        let lock = |version: &str| {
            format!(r#"{{"packages": [{{"name": "laravel/framework", "version": "{version}"}}]}}"#)
        };

        assert_eq!(locked_major(&lock("v13.2.0"), LARAVEL_FRAMEWORK), Some(13));
        assert_eq!(locked_major(&lock("12.0.1"), LARAVEL_FRAMEWORK), Some(12));
        assert_eq!(locked_major(&lock("13.x-dev"), LARAVEL_FRAMEWORK), Some(13));
        assert_eq!(locked_major(&lock("dev-main"), LARAVEL_FRAMEWORK), None);
        assert_eq!(locked_major(&lock("v13.2.0"), "laravel/sail"), None);
        assert_eq!(locked_major("{}", LARAVEL_FRAMEWORK), None);
        assert_eq!(locked_major("not json", LARAVEL_FRAMEWORK), None);
    }
}
