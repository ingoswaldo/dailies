//! Projects: git repositories added to Dailies (PR-1).

use std::error::Error;
use std::fmt;
use std::str::FromStr;

/// The store's id for a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectId(pub i64);

/// Where the user's own setup serves a project's main checkout, such as `https://shop.test`
/// (ADR-0004). The user tells Dailies; Dailies only shows it. Always an absolute `http` or
/// `https` URL, kept as the user typed it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MainCheckoutUrl(String);

impl MainCheckoutUrl {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The host and port, without the scheme, a login, the path, the query or the fragment:
    /// `localhost:3000` for `http://localhost:3000/admin`.
    pub fn host(&self) -> &str {
        authority(&self.0).map_or("", |authority| {
            authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host)
        })
    }
}

/// What follows `http://` or `https://`, in any case, up to the path, query or fragment.
fn authority(text: &str) -> Option<&str> {
    let (scheme, rest) = text.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    Some(rest.split(['/', '?', '#']).next().unwrap_or_default())
}

impl FromStr for MainCheckoutUrl {
    type Err = InvalidMainCheckoutUrl;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidMainCheckoutUrl(text.to_owned());
        if text.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(invalid());
        }
        let url = Self(text.to_owned());
        let name = url
            .host()
            .rsplit_once(':')
            .map_or(url.host(), |(name, _)| name);
        if authority(text).is_none() || name.is_empty() {
            return Err(invalid());
        }
        Ok(url)
    }
}

impl fmt::Display for MainCheckoutUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Text that isn't an absolute `http` or `https` URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidMainCheckoutUrl(String);

impl fmt::Display for InvalidMainCheckoutUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` is not an absolute http or https URL, such as https://shop.test or \
             http://localhost:3000",
            self.0
        )
    }
}

impl Error for InvalidMainCheckoutUrl {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_absolute_http_or_https_url_is_a_main_checkout_url() {
        for text in [
            "https://shop.test",
            "http://localhost:3000",
            "HTTPS://Shop.Test/admin?x=1",
            "http://user@127.0.0.1:8080/",
        ] {
            let url: MainCheckoutUrl = text.parse().unwrap();
            assert_eq!(url.as_str(), text);
        }
    }

    #[test]
    fn anything_else_is_refused_with_why() {
        for text in [
            "",
            "shop.test",
            "/shop",
            "ftp://shop.test",
            "https://",
            "https:///admin",
            "https://:3000",
            "https://shop .test",
            "javascript:alert(1)",
        ] {
            let error = text.parse::<MainCheckoutUrl>().unwrap_err();
            assert!(
                error.to_string().contains("absolute http or https URL"),
                "{text:?}: {error}"
            );
        }
    }

    #[test]
    fn its_host_is_what_follows_the_scheme_up_to_the_path_without_a_login() {
        for (text, host) in [
            ("https://shop.test", "shop.test"),
            ("http://localhost:3000/admin", "localhost:3000"),
            ("https://me:secret@shop.test?x=1", "shop.test"),
            ("https://shop.test#top", "shop.test"),
        ] {
            let url: MainCheckoutUrl = text.parse().unwrap();
            assert_eq!(url.host(), host, "{text}");
        }
    }
}
