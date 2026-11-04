//! A worktree session's env file, such as `.env` (EN-4, ADR-0005): the file Dailies
//! rewrites with the session's values.

use std::borrow::Borrow;
use std::error::Error;
use std::fmt;
use std::str::FromStr;

use serde::Deserialize;

/// The name of a variable in an env file, such as `APP_URL`: letters, digits and `_`, not
/// starting with a digit, as shells and dotenv libraries all accept.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct EnvKey(String);

impl EnvKey {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for EnvKey {
    type Err = EnvKeyError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let starts_well = text
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        let rest_ok = text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if starts_well && rest_ok {
            Ok(Self(text.to_owned()))
        } else {
            Err(EnvKeyError(text.to_owned()))
        }
    }
}

impl TryFrom<String> for EnvKey {
    type Error = EnvKeyError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

/// Lets a map of keys be looked up by a plain string.
impl Borrow<str> for EnvKey {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EnvKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A key that [`EnvKey`] rejects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvKeyError(String);

impl fmt::Display for EnvKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` is not a valid env variable name: use letters, digits and `_`, not \
             starting with a digit, such as `APP_URL`",
            self.0
        )
    }
}

impl Error for EnvKeyError {}
