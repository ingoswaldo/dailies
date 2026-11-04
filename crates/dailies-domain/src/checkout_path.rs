//! Paths inside a checkout, as config files name them (EN-1).

use std::error::Error;
use std::fmt;
use std::path::{Component, Path};
use std::str::FromStr;

use serde::Deserialize;

/// A file or folder inside a checkout, relative to its top folder, such as `.env` or
/// `storage/app/public`. Its text can't leave the checkout: it is never absolute and never
/// goes up with `..`. A symlink in the checkout's folders can still lead out, so code that
/// writes through the path checks that too.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct CheckoutPath(String);

impl CheckoutPath {
    /// The path's names joined by `/`, without the `.` parts or repeated and trailing
    /// slashes the config file may have written: `./storage//app/` is `storage/app`.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn as_path(&self) -> &Path {
        Path::new(&self.0)
    }
}

impl FromStr for CheckoutPath {
    type Err = CheckoutPathError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let error = |reason| CheckoutPathError {
            path: text.to_owned(),
            reason,
        };
        let mut names = Vec::new();
        for component in Path::new(text).components() {
            match component {
                Component::Normal(name) => names.push(name.to_string_lossy()),
                Component::CurDir => {}
                Component::ParentDir => return Err(error(Reason::GoesUp)),
                Component::RootDir | Component::Prefix(_) => return Err(error(Reason::Absolute)),
            }
        }
        if names.is_empty() {
            Err(error(Reason::NamesNothing))
        } else {
            Ok(Self(names.join("/")))
        }
    }
}

impl TryFrom<String> for CheckoutPath {
    type Error = CheckoutPathError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl fmt::Display for CheckoutPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A path that [`CheckoutPath`] rejects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutPathError {
    path: String,
    reason: Reason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    Absolute,
    GoesUp,
    NamesNothing,
}

impl fmt::Display for CheckoutPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = &self.path;
        match self.reason {
            Reason::Absolute => write!(
                f,
                "`{path}` is an absolute path; name a path inside the checkout, relative to \
                 its top folder, such as `.env`"
            ),
            Reason::GoesUp => write!(
                f,
                "`{path}` goes up with `..`; name a path inside the checkout, without `..`"
            ),
            Reason::NamesNothing => write!(
                f,
                "`{path}` names no file or folder; name a path inside the checkout, such as \
                 `.env`"
            ),
        }
    }
}

impl Error for CheckoutPathError {}
