//! Placeholders in config values, such as `{{ports.web}}` (EN-4).

use std::error::Error;
use std::fmt;

use crate::environment::ProcessName;

/// A value a config string can refer to as `{{<name>}}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Placeholder {
    /// `{{ports.<process>}}`: the port allocated to one of the environment's processes.
    Port(ProcessName),
}

impl Placeholder {
    /// Parses the name between the braces, such as `ports.web`.
    fn parse(name: &str) -> Option<Self> {
        let process = name.strip_prefix("ports.")?;
        process.parse().ok().map(Self::Port)
    }
}

impl fmt::Display for Placeholder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Port(process) => write!(f, "ports.{process}"),
        }
    }
}

/// Fills each `{{<name>}}` in `template` with what `value` returns for its placeholder.
pub fn render(
    template: &str,
    value: impl Fn(&Placeholder) -> Option<String>,
) -> Result<String, PlaceholderError> {
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        rendered.push_str(&rest[..open]);
        let after_open = &rest[open + 2..];
        let close = after_open.find("}}").ok_or(PlaceholderError::Unclosed)?;
        let name = after_open[..close].trim();
        let placeholder =
            Placeholder::parse(name).ok_or_else(|| PlaceholderError::Unknown(name.to_owned()))?;
        let filled = value(&placeholder)
            .ok_or_else(|| PlaceholderError::NoValue(placeholder.to_string()))?;
        rendered.push_str(&filled);
        rest = &after_open[close + 2..];
    }
    rendered.push_str(rest);
    Ok(rendered)
}

/// Why a config string's placeholders couldn't be filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaceholderError {
    /// `{{<name>}}` names no placeholder Dailies knows.
    Unknown(String),
    /// The placeholder exists but has no value here, such as the port of a process the
    /// environment doesn't have.
    NoValue(String),
    /// A `{{` without a `}}` after it.
    Unclosed,
}

impl fmt::Display for PlaceholderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(name) => write!(f, "unknown placeholder `{{{{{name}}}}}`"),
            Self::NoValue(name) => write!(f, "placeholder `{{{{{name}}}}}` has no value here"),
            Self::Unclosed => f.write_str("a `{{` has no `}}` after it"),
        }
    }
}

impl Error for PlaceholderError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn ports(placeholder: &Placeholder) -> Option<String> {
        match placeholder {
            Placeholder::Port(name) if name.as_str() == "web" => Some("20123".to_owned()),
            Placeholder::Port(_) => None,
        }
    }

    #[test]
    fn a_port_placeholder_becomes_the_process_port() {
        let rendered = render("php -S 127.0.0.1:{{ports.web}} -t public", ports);

        assert_eq!(rendered.unwrap(), "php -S 127.0.0.1:20123 -t public");
    }

    #[test]
    fn spaces_inside_the_braces_are_allowed() {
        assert_eq!(render("{{ ports.web }}", ports).unwrap(), "20123");
    }

    #[test]
    fn text_without_placeholders_is_left_as_it_is() {
        let text = "echo '{a}' }} done";

        assert_eq!(render(text, ports).unwrap(), text);
    }

    #[test]
    fn an_unknown_placeholder_is_an_error_that_names_it() {
        let error = render("open {{nope}}", ports).unwrap_err();

        assert_eq!(error, PlaceholderError::Unknown("nope".to_owned()));
        assert!(error.to_string().contains("{{nope}}"), "{error}");
    }

    #[test]
    fn a_port_of_a_process_that_does_not_exist_is_an_error_that_names_it() {
        let error = render("--port={{ports.vite}}", ports).unwrap_err();

        assert_eq!(error, PlaceholderError::NoValue("ports.vite".to_owned()));
        assert!(error.to_string().contains("{{ports.vite}}"), "{error}");
    }

    #[test]
    fn a_placeholder_without_closing_braces_is_an_error() {
        let error = render("php -S 127.0.0.1:{{ports.web", ports).unwrap_err();

        assert_eq!(error, PlaceholderError::Unclosed);
    }
}
