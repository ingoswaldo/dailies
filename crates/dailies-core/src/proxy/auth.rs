//! The control endpoint's tokens (NF-7): the per-install token, `$DAILIES_HOME/token`,
//! readable by its owner only, and the hook token of each launch of an agent with hooks,
//! kept in memory only. Clients send them as `Authorization: Bearer <token>`.

use std::fmt;
use std::fs::{self, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use hyper::header::{self, HeaderMap};
use tracing::warn;

/// Random bytes in a token, written as twice as many hex digits.
const TOKEN_BYTES: usize = 32;

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Owner read and write, nothing for anyone else.
const OWNER_ONLY: u32 = 0o600;

/// A token. Its `Debug` hides the value, so it never ends up in a log (rule
/// obs-no-sensitive-data).
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Token(String);

impl Token {
    /// The host's token: the one in `path`, or a new random one written there.
    pub(crate) fn load_or_create(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) if !text.trim().is_empty() => {
                restrict_to_owner(path)?;
                Ok(Self(text.trim().to_owned()))
            }
            Ok(_) => Self::create(path),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::create(path),
            Err(error) => Err(error),
        }
    }

    /// The token in `path`, for a client.
    pub(crate) fn read(path: &Path) -> io::Result<Self> {
        let text = fs::read_to_string(path)?;
        let token = text.trim();
        if token.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} is empty", path.display()),
            ));
        }
        Ok(Self(token.to_owned()))
    }

    /// A new random token, kept nowhere.
    pub(crate) fn generate() -> io::Result<Self> {
        let mut bytes = [0_u8; TOKEN_BYTES];
        getrandom::fill(&mut bytes)?;
        Ok(Self(
            bytes
                .iter()
                .flat_map(|byte| {
                    [
                        HEX_DIGITS[usize::from(byte >> 4)],
                        HEX_DIGITS[usize::from(byte & 0xf)],
                    ]
                })
                .map(char::from)
                .collect(),
        ))
    }

    fn create(path: &Path) -> io::Result<Self> {
        let Self(token) = Self::generate()?;
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(OWNER_ONLY)
            .open(path)?;
        file.write_all(token.as_bytes())?;
        file.sync_all()?;
        // `mode` only applies to a new file; an empty one left behind keeps its own.
        fs::set_permissions(path, Permissions::from_mode(OWNER_ONLY))?;
        Ok(Self(token))
    }

    /// The `Authorization` header value that presents this token.
    pub(crate) fn bearer(&self) -> String {
        format!("Bearer {}", self.0)
    }

    /// The token itself, for the one program it is handed to. Never log it.
    pub(crate) fn secret(&self) -> &str {
        &self.0
    }

    /// Whether `headers` present this token.
    pub(crate) fn is_presented_in(&self, headers: &HeaderMap) -> bool {
        presented_in(headers).is_some_and(|presented| self.matches(presented))
    }

    /// Whether `presented` is this token. Compares in constant time, so the response time
    /// doesn't reveal how much of a guess was right.
    pub(crate) fn matches(&self, presented: &str) -> bool {
        let expected = self.0.as_bytes();
        let presented = presented.trim().as_bytes();
        expected.len() == presented.len()
            && expected
                .iter()
                .zip(presented)
                .fold(0, |difference, (a, b)| difference | (a ^ b))
                == 0
    }
}

/// The bearer token `headers` present, if any.
pub(crate) fn presented_in(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(<hidden>)")
    }
}

/// Makes `path` readable by its owner only, if it isn't already.
fn restrict_to_owner(path: &Path) -> io::Result<()> {
    let mode = fs::metadata(path)?.permissions().mode();
    if mode & 0o077 != 0 {
        warn!(path = %path.display(), mode = format!("{mode:o}"), "the control token was readable by others; restricting it to its owner");
        fs::set_permissions(path, Permissions::from_mode(OWNER_ONLY))?;
    }
    Ok(())
}
