//! A worktree session's environment: its processes, the ports they get (EN-5) and the
//! `DAILIES_*` variables they see (EN-4).

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::ops::RangeInclusive;
use std::str::FromStr;

use serde::Deserialize;

use crate::config::placeholders::Template;
use crate::hash::stable_hash;
use crate::naming::{ProjectName, SessionSlug};

/// The ports Dailies gives session processes. Below the ephemeral ranges of macOS
/// (49152–65535) and Linux (32768–60999), so outgoing connections never take them.
pub const SESSION_PORTS: RangeInclusive<u16> = 20_000..=29_999;

/// The longest process name, in characters.
const MAX_PROCESS_NAME_LEN: usize = 32;

/// The name of one of an environment's processes, such as `web` or `queue-high`. It is how
/// placeholders refer to the process (`{{ports.web}}`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct ProcessName(String);

impl ProcessName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ProcessName {
    type Err = ProcessNameError;

    /// Accepts lowercase letters, digits, `-` and `_`, starting with a letter or digit.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let starts_well = text
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
        let rest_ok = text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
        if starts_well && rest_ok && text.len() <= MAX_PROCESS_NAME_LEN {
            Ok(Self(text.to_owned()))
        } else {
            Err(ProcessNameError(text.to_owned()))
        }
    }
}

impl TryFrom<String> for ProcessName {
    type Error = ProcessNameError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl fmt::Display for ProcessName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A process name that [`ProcessName`] rejects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessNameError(String);

impl fmt::Display for ProcessNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` is not a valid process name: use lowercase letters, digits, `-` and `_`, \
             starting with a letter or digit, at most {MAX_PROCESS_NAME_LEN} characters",
            self.0
        )
    }
}

impl Error for ProcessNameError {}

/// Where an environment's processes come from besides the `[processes]` table: the
/// project's own dev runner (EN-5, ADR-0006).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProcessSourceKind {
    /// Laravel's `php artisan dev:list --json`.
    ArtisanDev,
}

impl ProcessSourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ArtisanDev => "artisan-dev",
        }
    }
}

/// One of an environment's processes: its name and the command that runs it, before
/// placeholders are filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessSpec {
    pub name: ProcessName,
    pub command: Template,
}

/// The `DAILIES_*` variables Dailies gives every process it starts for a session (EN-4,
/// AG-6), so a process can find the session without reading its env file: `DAILIES_URL`,
/// `DAILIES_SESSION` (its slug), `DAILIES_DATABASE` once the session has a database, and
/// `DAILIES_PORT_<PROCESS>` for each of its processes, such as `DAILIES_PORT_QUEUE_HIGH`
/// for `queue-high`.
pub fn dailies_variables(
    url: &str,
    session: &SessionSlug,
    database: Option<&str>,
    ports: &BTreeMap<ProcessName, u16>,
) -> Result<BTreeMap<String, String>, PortVariableClash> {
    let mut variables = BTreeMap::from([
        ("DAILIES_URL".to_owned(), url.to_owned()),
        ("DAILIES_SESSION".to_owned(), session.to_string()),
    ]);
    if let Some(database) = database {
        variables.insert("DAILIES_DATABASE".to_owned(), database.to_owned());
    }
    let mut named_by: BTreeMap<String, &ProcessName> = BTreeMap::new();
    for (process, port) in ports {
        let variable = format!(
            "DAILIES_PORT_{}",
            process.as_str().to_ascii_uppercase().replace('-', "_")
        );
        if let Some(first) = named_by.insert(variable.clone(), process) {
            return Err(PortVariableClash {
                variable,
                first: first.clone(),
                second: process.clone(),
            });
        }
        variables.insert(variable, port.to_string());
    }
    Ok(variables)
}

/// Two processes whose names give the same `DAILIES_PORT_<PROCESS>` variable, such as
/// `queue-high` and `queue_high`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortVariableClash {
    pub variable: String,
    pub first: ProcessName,
    pub second: ProcessName,
}

impl fmt::Display for PortVariableClash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the processes {} and {} would both get their port as {}; rename one of them",
            self.first, self.second, self.variable
        )
    }
}

impl Error for PortVariableClash {}

/// The port a process of a session asks for first: derived from the project, the session
/// and the process name, so it is the same every time the session is created.
pub fn preferred_port(project: &ProjectName, slug: &SessionSlug, process: &ProcessName) -> u16 {
    port_at(port_offset(project, slug, process))
}

/// Every session port once, starting at the [`preferred_port`] and wrapping around, in the
/// order to try them when some are already in use.
pub fn port_candidates(
    project: &ProjectName,
    slug: &SessionSlug,
    process: &ProcessName,
) -> impl Iterator<Item = u16> + use<> {
    let start = port_offset(project, slug, process);
    (0..port_count()).map(move |step| port_at((start + step) % port_count()))
}

fn port_count() -> u64 {
    u64::from(SESSION_PORTS.end() - SESSION_PORTS.start()) + 1
}

fn port_offset(project: &ProjectName, slug: &SessionSlug, process: &ProcessName) -> u64 {
    stable_hash(&[project.as_str(), slug.as_str(), process.as_str()]) % port_count()
}

fn port_at(offset: u64) -> u16 {
    let offset = u16::try_from(offset).expect("offsets are below the number of session ports");
    SESSION_PORTS.start() + offset
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::naming::{ProjectName, SessionSlug};

    fn web() -> ProcessName {
        "web".parse().unwrap()
    }

    fn fixture() -> (ProjectName, SessionSlug) {
        ("fixture".parse().unwrap(), "feat-x".parse().unwrap())
    }

    fn ports(entries: &[(&str, u16)]) -> BTreeMap<ProcessName, u16> {
        entries
            .iter()
            .map(|(name, port)| (name.parse().unwrap(), *port))
            .collect()
    }

    #[test]
    fn a_session_gives_its_processes_its_url_slug_and_every_processs_port() {
        let (_, slug) = fixture();
        let ports = ports(&[("web", 20_001), ("queue-high", 20_002), ("vite_2", 20_003)]);

        let variables =
            dailies_variables("https://feat-x.fixture.localhost:7443", &slug, None, &ports);

        let expected: BTreeMap<String, String> = [
            ("DAILIES_PORT_QUEUE_HIGH", "20002"),
            ("DAILIES_PORT_VITE_2", "20003"),
            ("DAILIES_PORT_WEB", "20001"),
            ("DAILIES_SESSION", "feat-x"),
            ("DAILIES_URL", "https://feat-x.fixture.localhost:7443"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
        assert_eq!(variables.unwrap(), expected);
    }

    #[test]
    fn a_session_with_a_database_names_it_too() {
        let (_, slug) = fixture();

        let variables =
            dailies_variables("https://x", &slug, Some("fixture_feat_x"), &BTreeMap::new());

        assert_eq!(
            variables
                .unwrap()
                .get("DAILIES_DATABASE")
                .map(String::as_str),
            Some("fixture_feat_x")
        );
    }

    #[test]
    fn two_processes_whose_names_give_the_same_port_variable_are_an_error_naming_both() {
        let (_, slug) = fixture();
        let ports = ports(&[("queue-high", 20_001), ("queue_high", 20_002)]);

        let error = dailies_variables("https://x", &slug, None, &ports).unwrap_err();

        assert_eq!(
            error.to_string(),
            "the processes queue-high and queue_high would both get their port as \
             DAILIES_PORT_QUEUE_HIGH; rename one of them"
        );
    }

    #[test]
    fn process_names_are_lowercase_words_with_dashes_or_underscores() {
        for name in ["web", "queue-high", "vite_2", "a"] {
            assert!(name.parse::<ProcessName>().is_ok(), "{name:?} rejected");
        }
        for name in [
            "",
            "Web",
            "two words",
            "-web",
            "_web",
            "web.x",
            &"a".repeat(33),
        ] {
            assert!(name.parse::<ProcessName>().is_err(), "{name:?} accepted");
        }
    }

    #[test]
    fn a_process_prefers_a_session_port() {
        let (project, slug) = fixture();

        let port = preferred_port(&project, &slug, &web());

        assert!(SESSION_PORTS.contains(&port), "{port}");
    }

    #[test]
    fn a_process_always_prefers_the_same_port() {
        let (project, slug) = fixture();

        assert_eq!(
            preferred_port(&project, &slug, &web()),
            preferred_port(&project, &slug, &web())
        );
    }

    #[test]
    fn each_part_of_a_process_identity_changes_its_preferred_port() {
        let (project, slug) = fixture();
        let other_project: ProjectName = "shop".parse().unwrap();
        let other_slug: SessionSlug = "feat-y".parse().unwrap();
        let vite: ProcessName = "vite".parse().unwrap();
        let base = preferred_port(&project, &slug, &web());

        assert_ne!(base, preferred_port(&other_project, &slug, &web()));
        assert_ne!(base, preferred_port(&project, &other_slug, &web()));
        assert_ne!(base, preferred_port(&project, &slug, &vite));
    }

    #[test]
    fn port_candidates_start_at_the_preferred_port_and_try_every_session_port_once() {
        let (project, slug) = fixture();

        let candidates: Vec<u16> = port_candidates(&project, &slug, &web()).collect();

        assert_eq!(candidates[0], preferred_port(&project, &slug, &web()));
        let distinct: BTreeSet<u16> = candidates.iter().copied().collect();
        assert_eq!(distinct.len(), candidates.len(), "a port came up twice");
        assert_eq!(distinct, SESSION_PORTS.collect::<BTreeSet<u16>>());
    }
}
