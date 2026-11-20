//! Showing the effective config (`dailies config show`, PR-5, ADR-0008): TOML in the shape
//! of requirements §9, with a comment after each value naming the source it came from.

use std::fmt::{self, Write as _};

use super::merge::{
    AdminConfig, Config, ConnectionConfig, CopyConfig, DatabaseConfig, EnvConfig, HooksConfig,
    Origin, ProcessesConfig, ProxyConfig, Sourced,
};
use super::placeholders::Template;
use super::presets::Stack;
use super::schema::{BaseBranch, DependencyPair};
use crate::checkout_path::CheckoutPath;
use crate::database::DatabaseMode;
use crate::environment::{ProcessName, ProcessSourceKind};
use crate::pull_request::LandingMode;
use crate::session::SessionMode;

/// What a config that sets nothing shows.
const NOTHING_SET: &str =
    "# Nothing is set: no stack preset, .dailies.toml or .dailies.local.toml sets a value.\n";

impl fmt::Display for Config {
    /// Each table that holds a value, in the order of requirements §9.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sections: Vec<Section> = self
            .sections()
            .into_iter()
            .filter(|section| !section.lines.is_empty())
            .collect();
        if sections.is_empty() {
            return f.write_str(NOTHING_SET);
        }
        for (index, section) in sections.iter().enumerate() {
            if index > 0 {
                f.write_char('\n')?;
            }
            section.write(f)?;
        }
        Ok(())
    }
}

impl Config {
    /// Every field is named, as in the merge, so a new key can't be left out of what
    /// `dailies config show` prints.
    fn sections(&self) -> Vec<Section> {
        let Self {
            stack,
            default_mode,
            base_branch,
            landing,
            copy: CopyConfig { files, link },
            env: EnvConfig { file, set },
            database:
                DatabaseConfig {
                    mode,
                    after,
                    connection: ConnectionConfig { keys },
                    admin: AdminConfig { user, password_env },
                },
            hooks:
                HooksConfig {
                    after_create,
                    before_start,
                    before_delete,
                },
            install,
            processes:
                ProcessesConfig {
                    from,
                    entries,
                    fallback,
                },
            proxy: ProxyConfig { process },
        } = self;

        let mut root = Section::new(None);
        root.value("stack", stack.as_ref());
        root.value("default_mode", default_mode.as_ref());
        if let Some(base) = base_branch {
            let text = match &base.value {
                BaseBranch::MainCheckout => {
                    "# base_branch: the main checkout's current branch".to_owned()
                }
                BaseBranch::Named(name) => format!("base_branch = {}", string(name)),
            };
            root.line(text, Some(base.origin));
        }
        root.value("landing", landing.as_ref());

        let mut copy = Section::new(Some("[copy]"));
        copy.paths("files", files);
        copy.paths("link", link);

        let mut env = Section::new(Some("[env]"));
        env.value("file", file.as_ref());

        let mut env_set = Section::new(Some("[env.set]"));
        for (name, value) in set {
            env_set.value(name.as_str(), Some(value));
        }

        let mut database = Section::new(Some("[database]"));
        database.value("mode", mode.as_ref());
        database.value("after", after.as_ref());

        let mut connection = Section::new(Some("[database.connection]"));
        connection.value("keys", keys.as_ref());

        let mut admin = Section::new(Some("[database.admin]"));
        admin.value("user", user.as_ref());
        admin.value("password_env", password_env.as_ref());

        let mut hooks = Section::new(Some("[hooks]"));
        hooks.value("after_create", after_create.as_ref());
        hooks.value("before_start", before_start.as_ref());
        hooks.value("before_delete", before_delete.as_ref());

        let install = install.iter().flat_map(|install| {
            install
                .value
                .iter()
                .map(|pair| dependency_pair(pair, install.origin))
        });

        let mut processes = Section::new(Some("[processes]"));
        processes.value("from", from.as_ref());
        for (name, command) in entries {
            processes.value(name.as_str(), Some(command));
        }
        // Comments, as no file can set them: what runs when the checkout lacks the source.
        if let (Some(from), Some(stack), false) = (from, stack, fallback.is_empty()) {
            processes.line(
                format!(
                    "# without `{}` in the checkout, the {} preset runs:",
                    from.value.as_str(),
                    stack.value
                ),
                None,
            );
            for spec in fallback {
                processes.line(
                    format!(
                        "#   {} = {}",
                        key_text(spec.name.as_str()),
                        spec.command.to_toml()
                    ),
                    None,
                );
            }
        }

        let mut proxy = Section::new(Some("[proxy]"));
        proxy.value("process", process.as_ref());

        let mut sections = vec![root, copy, env, env_set, database, connection, admin, hooks];
        sections.extend(install);
        sections.extend([processes, proxy]);
        sections
    }
}

/// One `[[install]]` table. Its origin goes on the header: the whole list comes from one
/// source.
fn dependency_pair(pair: &DependencyPair, origin: Origin) -> Section {
    let mut section = Section::new(Some("[[install]]"));
    section.header_origin = Some(origin);
    section.line(
        format!("lockfile = {}", string(pair.lockfile.as_str())),
        None,
    );
    section.line(format!("dir = {}", string(pair.dir.as_str())), None);
    section.line(format!("command = {}", pair.command.to_toml()), None);
    if let Some(after_clone) = &pair.after_clone {
        section.line(format!("after_clone = {}", after_clone.to_toml()), None);
    }
    section
}

/// A TOML table: its header, unless it is the top level, and its lines.
struct Section {
    header: Option<&'static str>,
    header_origin: Option<Origin>,
    lines: Vec<(String, Option<Origin>)>,
}

impl Section {
    fn new(header: Option<&'static str>) -> Self {
        Self {
            header,
            header_origin: None,
            lines: Vec::new(),
        }
    }

    /// `key = value  # origin`, when a source set the value.
    fn value<T: ToToml>(&mut self, key: &str, value: Option<&Sourced<T>>) {
        if let Some(value) = value {
            self.line(
                format!("{} = {}", key_text(key), value.value.to_toml()),
                Some(value.origin),
            );
        }
    }

    /// `key = [paths]  # origin` when one source named every path; otherwise one path per
    /// line, each with the source that named it.
    fn paths(&mut self, key: &str, paths: &[Sourced<CheckoutPath>]) {
        let Some(first) = paths.first() else {
            return;
        };
        if paths.iter().all(|path| path.origin == first.origin) {
            let values: Vec<CheckoutPath> = paths.iter().map(|path| path.value.clone()).collect();
            self.line(
                format!("{} = {}", key_text(key), values.to_toml()),
                Some(first.origin),
            );
            return;
        }
        self.line(format!("{} = [", key_text(key)), None);
        for path in paths {
            self.line(format!("  {},", path.value.to_toml()), Some(path.origin));
        }
        self.line("]".to_owned(), None);
    }

    fn line(&mut self, text: String, origin: Option<Origin>) {
        self.lines.push((text, origin));
    }

    /// Writes the section, with the origin comments of its lines in one column.
    fn write(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let header = self
            .header
            .map(|header| (header.to_owned(), self.header_origin));
        let rows: Vec<&(String, Option<Origin>)> = header.iter().chain(&self.lines).collect();
        let width = rows
            .iter()
            .filter(|(_, origin)| origin.is_some())
            .map(|(text, _)| text.chars().count())
            .max()
            .unwrap_or(0);
        for (text, origin) in rows {
            match origin {
                Some(origin) => writeln!(f, "{text:width$}  # {origin}")?,
                None => writeln!(f, "{text}")?,
            }
        }
        Ok(())
    }
}

/// A value written as TOML, on one line.
trait ToToml {
    fn to_toml(&self) -> String;
}

impl ToToml for String {
    fn to_toml(&self) -> String {
        string(self)
    }
}

impl ToToml for CheckoutPath {
    fn to_toml(&self) -> String {
        string(self.as_str())
    }
}

impl ToToml for Template {
    fn to_toml(&self) -> String {
        string(self.as_str())
    }
}

impl ToToml for ProcessName {
    fn to_toml(&self) -> String {
        string(self.as_str())
    }
}

impl ToToml for Stack {
    fn to_toml(&self) -> String {
        string(self.as_str())
    }
}

impl ToToml for SessionMode {
    fn to_toml(&self) -> String {
        string(self.as_str())
    }
}

impl ToToml for LandingMode {
    fn to_toml(&self) -> String {
        string(self.as_str())
    }
}

impl ToToml for DatabaseMode {
    fn to_toml(&self) -> String {
        string(self.as_str())
    }
}

impl ToToml for ProcessSourceKind {
    fn to_toml(&self) -> String {
        string(self.as_str())
    }
}

impl<T: ToToml> ToToml for Vec<T> {
    fn to_toml(&self) -> String {
        let items: Vec<String> = self.iter().map(ToToml::to_toml).collect();
        format!("[{}]", items.join(", "))
    }
}

/// `key` as a TOML key: bare when it can be, quoted otherwise.
fn key_text(key: &str) -> String {
    let is_bare = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if is_bare { key.to_owned() } else { string(key) }
}

/// `text` as a TOML basic string, on one line. Written here because toml's own writer
/// switches to a multi-line string when the text holds a newline, which would break the
/// one-value-per-line layout.
fn string(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for c in text.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            c if c.is_control() => {
                // Writing to a String can't fail.
                let _ = write!(quoted, "\\u{:04X}", u32::from(c));
            }
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}
