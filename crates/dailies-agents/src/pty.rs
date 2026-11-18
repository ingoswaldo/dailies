//! Starting a program in a pseudo-terminal, through `portable-pty`: a session's agent (AG-2)
//! or its session shell (TN-1). The program leads a session and a process group of its own,
//! so stopping it also stops what it started.

use std::collections::BTreeMap;
use std::error::Error;
use std::ffi::OsString;
use std::fmt;
use std::io::{self, Read, Write};
use std::path::PathBuf;

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// A terminal's size, in character cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TerminalSize {
    pub cols: u16,
    pub rows: u16,
}

impl TerminalSize {
    /// The size a terminal starts at, until a viewer resizes it.
    pub const INITIAL: Self = Self {
        cols: 120,
        rows: 40,
    };

    pub(crate) fn pty(self) -> PtySize {
        PtySize {
            rows: self.rows,
            cols: self.cols,
            pixel_width: 0,
            pixel_height: 0,
        }
    }
}

/// What to run in the terminal, and how. Its `Debug` names the variables but hides their
/// values, which can hold a hook token (rule obs-no-sensitive-data).
#[derive(Clone, PartialEq, Eq)]
pub struct PtyCommand {
    /// The program, as an absolute path.
    pub program: PathBuf,
    /// The arguments after the program.
    pub arguments: Vec<String>,
    /// The folder it runs in.
    pub dir: PathBuf,
    /// Exactly the variables it runs with.
    pub env: BTreeMap<OsString, OsString>,
}

impl fmt::Debug for PtyCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PtyCommand")
            .field("program", &self.program)
            .field("arguments", &self.arguments)
            .field("dir", &self.dir)
            .field("env", &self.env.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// A program running in a pseudo-terminal, with the terminal's ends.
pub(crate) struct Pty {
    pub(crate) master: Box<dyn MasterPty + Send>,
    pub(crate) child: Box<dyn Child + Send + Sync>,
    pub(crate) reader: Box<dyn Read + Send>,
    pub(crate) writer: Box<dyn Write + Send>,
    pub(crate) pid: u32,
}

/// Why a terminal failed.
#[derive(Debug, thiserror::Error)]
pub enum PtyError {
    #[error("could not open a pseudo-terminal")]
    Open(#[source] BoxError),
    #[error("could not start the program")]
    Spawn(#[source] BoxError),
    #[error("the program started without a process id")]
    NoPid,
    #[error("could not read the terminal")]
    Reader(#[source] BoxError),
    #[error("could not write to the terminal")]
    Writer(#[source] BoxError),
    #[error("could not start a thread for the terminal")]
    Thread(#[source] io::Error),
    #[error("could not resize the terminal")]
    Resize(#[source] BoxError),
}

/// How `portable-pty`'s `anyhow` errors are kept, with their sources.
pub type BoxError = Box<dyn Error + Send + Sync>;

/// Starts `command` in a new pseudo-terminal of `size`.
pub(crate) fn spawn(command: &PtyCommand, size: TerminalSize) -> Result<Pty, PtyError> {
    let pair = native_pty_system()
        .openpty(size.pty())
        .map_err(|error| PtyError::Open(error.into()))?;
    let mut builder = CommandBuilder::new(&command.program);
    builder.args(&command.arguments);
    builder.cwd(&command.dir);
    builder.env_clear();
    for (name, value) in &command.env {
        builder.env(name, value);
    }
    let child = pair
        .slave
        .spawn_command(builder)
        .map_err(|error| PtyError::Spawn(error.into()))?;
    // Only the program holds the terminal's other end now, so reading ends once it is gone.
    drop(pair.slave);
    let pid = child.process_id().ok_or(PtyError::NoPid)?;
    let reader = pair
        .master
        .try_clone_reader()
        .map_err(|error| PtyError::Reader(error.into()))?;
    let writer = pair
        .master
        .take_writer()
        .map_err(|error| PtyError::Writer(error.into()))?;
    Ok(Pty {
        master: pair.master,
        child,
        reader,
        writer,
        pid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commands_debug_names_its_variables_but_never_shows_their_values() {
        let command = PtyCommand {
            program: PathBuf::from("/bin/claude"),
            arguments: vec!["--settings".to_owned()],
            dir: PathBuf::from("/tmp"),
            env: BTreeMap::from([(
                OsString::from("DAILIES_HOOK_TOKEN"),
                OsString::from("s3cr3t-hook-token"),
            )]),
        };

        let debug = format!("{command:?}");

        assert!(debug.contains("DAILIES_HOOK_TOKEN"), "{debug}");
        assert!(!debug.contains("s3cr3t"), "{debug}");
    }
}
