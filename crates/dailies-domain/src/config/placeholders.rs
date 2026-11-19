//! Placeholders in config values, such as `{{url}}` or `{{ports.web}}` (EN-4). A config
//! string that may hold them is a [`Template`], parsed when the config loads, so a
//! placeholder Dailies doesn't know is an error then rather than when the value is used.

use std::error::Error;
use std::fmt;
use std::str::FromStr;

use serde::Deserialize;

use crate::environment::ProcessName;

/// A value a config string can refer to as `{{<name>}}` (requirements §9).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Placeholder {
    /// `{{url}}`: the full session URL.
    Url,
    /// `{{domain}}`: the session URL's host, without the port.
    Domain,
    /// `{{session}}`: the session's slug.
    Session,
    /// `{{branch}}`: the session's branch.
    Branch,
    /// `{{database}}`: the name of the session database.
    Database,
    /// `{{database_url}}`: the session database as a URL.
    DatabaseUrl,
    /// `{{ports.<process>}}`: the port allocated to one of the environment's processes.
    Port(ProcessName),
    /// `{{proxy_port}}`: the port in session URLs: 443 while clean URLs are on and Dailies
    /// holds that port, otherwise the port the proxy listens on.
    ProxyPort,
    /// `{{tls.cert}}`: the path of the session host's certificate.
    TlsCert,
    /// `{{tls.key}}`: the path of the session host's private key.
    TlsKey,
    /// `{{laravel.router}}`: the path of Dailies' router for PHP's built-in server, which
    /// tells a Laravel app that its requests came over HTTPS (EN-15, ADR-0010).
    LaravelRouter,
}

/// Every placeholder, as the error for an unknown one lists them.
const KNOWN: &str = "{{url}}, {{domain}}, {{session}}, {{branch}}, {{database}}, \
                     {{database_url}}, {{ports.<process>}}, {{proxy_port}}, {{tls.cert}}, \
                     {{tls.key}}, {{laravel.router}}";

impl Placeholder {
    /// Parses the name between the braces, such as `ports.web`.
    fn parse(name: &str) -> Option<Self> {
        let placeholder = match name {
            "url" => Self::Url,
            "domain" => Self::Domain,
            "session" => Self::Session,
            "branch" => Self::Branch,
            "database" => Self::Database,
            "database_url" => Self::DatabaseUrl,
            "proxy_port" => Self::ProxyPort,
            "tls.cert" => Self::TlsCert,
            "tls.key" => Self::TlsKey,
            "laravel.router" => Self::LaravelRouter,
            _ => return name.strip_prefix("ports.")?.parse().ok().map(Self::Port),
        };
        Some(placeholder)
    }
}

impl fmt::Display for Placeholder {
    /// The name between the braces.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Url => f.write_str("url"),
            Self::Domain => f.write_str("domain"),
            Self::Session => f.write_str("session"),
            Self::Branch => f.write_str("branch"),
            Self::Database => f.write_str("database"),
            Self::DatabaseUrl => f.write_str("database_url"),
            Self::Port(process) => write!(f, "ports.{process}"),
            Self::ProxyPort => f.write_str("proxy_port"),
            Self::TlsCert => f.write_str("tls.cert"),
            Self::TlsKey => f.write_str("tls.key"),
            Self::LaravelRouter => f.write_str("laravel.router"),
        }
    }
}

/// A config string whose every `{{<name>}}` names a [`Placeholder`], such as a command or
/// an env value.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Template {
    /// As written, for showing the config.
    text: String,
    parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Text(String),
    Placeholder(Placeholder),
}

impl Template {
    /// `text` exactly as it is, with no placeholders even where it holds `{{`: for a command
    /// that doesn't come from config, such as one `artisan dev` lists.
    pub fn literal(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            parts: vec![Part::Text(text.clone())],
            text,
        }
    }

    /// The text as it was written.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The placeholders the text refers to, in order.
    pub fn placeholders(&self) -> impl Iterator<Item = &Placeholder> {
        self.parts.iter().filter_map(|part| match part {
            Part::Placeholder(placeholder) => Some(placeholder),
            Part::Text(_) => None,
        })
    }

    /// The text with each placeholder replaced by what `value` returns for it.
    pub fn render(
        &self,
        value: impl Fn(&Placeholder) -> Option<String>,
    ) -> Result<String, MissingValue> {
        let mut rendered = String::with_capacity(self.text.len());
        for part in &self.parts {
            match part {
                Part::Text(text) => rendered.push_str(text),
                Part::Placeholder(placeholder) => {
                    let filled =
                        value(placeholder).ok_or_else(|| MissingValue(placeholder.clone()))?;
                    rendered.push_str(&filled);
                }
            }
        }
        Ok(rendered)
    }
}

impl FromStr for Template {
    type Err = TemplateError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut parts = Vec::new();
        let mut rest = text;
        while let Some(open) = rest.find("{{") {
            if open > 0 {
                parts.push(Part::Text(rest[..open].to_owned()));
            }
            let after_open = &rest[open + 2..];
            let close = after_open.find("}}").ok_or(TemplateError::Unclosed)?;
            let name = after_open[..close].trim();
            let placeholder =
                Placeholder::parse(name).ok_or_else(|| TemplateError::Unknown(name.to_owned()))?;
            parts.push(Part::Placeholder(placeholder));
            rest = &after_open[close + 2..];
        }
        if !rest.is_empty() {
            parts.push(Part::Text(rest.to_owned()));
        }
        Ok(Self {
            text: text.to_owned(),
            parts,
        })
    }
}

impl TryFrom<String> for Template {
    type Error = TemplateError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl fmt::Display for Template {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// Why a config string isn't a valid [`Template`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateError {
    /// `{{<name>}}` names no placeholder Dailies knows.
    Unknown(String),
    /// A `{{` without a `}}` after it.
    Unclosed,
}

impl fmt::Display for TemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(name) => write!(
                f,
                "unknown placeholder `{{{{{name}}}}}`; the placeholders are {KNOWN}"
            ),
            Self::Unclosed => f.write_str("a `{{` has no `}}` after it"),
        }
    }
}

impl Error for TemplateError {}

/// A placeholder that has no value where the template is rendered, such as the port of a
/// process the environment doesn't have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingValue(pub Placeholder);

impl fmt::Display for MissingValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "placeholder `{{{{{}}}}}` has no value here", self.0)
    }
}

impl Error for MissingValue {}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(text: &str) -> Template {
        text.parse().unwrap()
    }

    fn values(placeholder: &Placeholder) -> Option<String> {
        let value = match placeholder {
            Placeholder::Url => "https://feat-x.shop.localhost:7443",
            Placeholder::Domain => "feat-x.shop.localhost",
            Placeholder::Port(name) if name.as_str() == "web" => "20123",
            _ => return None,
        };
        Some(value.to_owned())
    }

    #[test]
    fn every_placeholder_of_the_requirements_is_known() {
        for name in [
            "url",
            "domain",
            "session",
            "branch",
            "database",
            "database_url",
            "ports.web",
            "proxy_port",
            "tls.cert",
            "tls.key",
            "laravel.router",
        ] {
            let text = format!("{{{{{name}}}}}");
            let parsed: Template = text.parse().unwrap_or_else(|error| panic!("{error}"));
            let [placeholder] = parsed.placeholders().collect::<Vec<_>>()[..] else {
                panic!("{text} should hold one placeholder");
            };
            assert_eq!(placeholder.to_string(), name);
        }
    }

    #[test]
    fn rendering_fills_each_placeholder_with_its_value() {
        let rendered = template("php -S 127.0.0.1:{{ports.web}} --url={{url}}").render(values);

        assert_eq!(
            rendered.unwrap(),
            "php -S 127.0.0.1:20123 --url=https://feat-x.shop.localhost:7443"
        );
    }

    #[test]
    fn spaces_inside_the_braces_are_allowed() {
        assert_eq!(
            template("{{ domain }}").render(values).unwrap(),
            "feat-x.shop.localhost"
        );
    }

    #[test]
    fn text_without_placeholders_is_left_as_it_is() {
        let text = "echo '{a}' }} done";

        assert_eq!(template(text).render(values).unwrap(), text);
    }

    #[test]
    fn a_literal_template_has_no_placeholders_even_where_it_holds_braces() {
        let text = "php artisan dev --label={{url}}";

        let literal = Template::literal(text);

        assert_eq!(literal.placeholders().count(), 0);
        assert_eq!(literal.render(values).unwrap(), text);
        assert_eq!(literal.as_str(), text);
    }

    #[test]
    fn a_template_shows_the_text_it_was_written_as() {
        let text = "{{ domain }}:{{proxy_port}}";

        assert_eq!(template(text).as_str(), text);
        assert_eq!(template(text).to_string(), text);
    }

    #[test]
    fn an_unknown_placeholder_is_an_error_that_names_it_and_lists_the_known_ones() {
        let error = "open {{urll}}".parse::<Template>().unwrap_err();

        assert_eq!(error, TemplateError::Unknown("urll".to_owned()));
        let message = error.to_string();
        assert!(
            message.contains("unknown placeholder `{{urll}}`"),
            "{message}"
        );
        assert!(message.contains("{{url}}"), "{message}");
        assert!(message.contains("{{ports.<process>}}"), "{message}");
        assert!(message.contains("{{tls.key}}"), "{message}");
    }

    #[test]
    fn a_port_of_an_invalid_process_name_is_an_unknown_placeholder() {
        let error = "{{ports.Web}}".parse::<Template>().unwrap_err();

        assert_eq!(error, TemplateError::Unknown("ports.Web".to_owned()));
    }

    #[test]
    fn a_placeholder_without_closing_braces_is_an_error() {
        let error = "php -S 127.0.0.1:{{ports.web"
            .parse::<Template>()
            .unwrap_err();

        assert_eq!(error, TemplateError::Unclosed);
    }

    #[test]
    fn a_placeholder_with_no_value_here_is_an_error_that_names_it() {
        let error = template("--port={{ports.vite}}")
            .render(values)
            .unwrap_err();

        assert_eq!(
            error.to_string(),
            "placeholder `{{ports.vite}}` has no value here"
        );
    }
}
