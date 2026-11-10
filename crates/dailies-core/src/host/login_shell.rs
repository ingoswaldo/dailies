//! The user's login shell, run once as the host starts to read the environment variables
//! its profile sets. An app opened from Finder or the Dock inherits launchd's minimal
//! `PATH`, which doesn't have the tools sessions need (`php`, `composer`, `node`), and none
//! of the variables the user exports, such as `DAILIES_HOME`.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use tokio::process::Command;

/// How long the shell gets to print its variables, unless told otherwise.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// Printed before the variables, so whatever the profile itself prints is skipped.
const MARKER: &str = "__DAILIES_LOGIN_SHELL_ENV__";

/// Variables that describe the shell that printed them, not the host.
const SHELL_ONLY: [&str; 4] = ["_", "OLDPWD", "PWD", "SHLVL"];

/// A login shell whose variables the host runs with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginShell {
    program: PathBuf,
    timeout: Duration,
}

impl LoginShell {
    /// The shell at `program`.
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            timeout: DEFAULT_TIMEOUT,
        }
    }

    /// The user's shell: `$SHELL`, or `/bin/zsh`, macOS's default, when it isn't set.
    pub fn user() -> Self {
        let program = std::env::var_os("SHELL")
            .filter(|shell| !shell.is_empty())
            .map_or_else(|| PathBuf::from("/bin/zsh"), PathBuf::from);
        Self::new(program)
    }

    /// Gives the shell `timeout`, rather than five seconds, to print its variables.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The shell's program, as the host's logs name it.
    pub(crate) fn program(&self) -> &Path {
        &self.program
    }

    /// Runs the shell as a login, non-interactive shell and returns the variables it ends
    /// up with, those it inherited from the host included.
    pub(crate) async fn vars(&self) -> Result<BTreeMap<OsString, OsString>, LoginShellError> {
        // `env -0` ends each variable with a NUL, so values may hold newlines.
        let script = format!("printf '%s' '{MARKER}'; exec env -0");
        let child = Command::new(&self.program)
            .args(["-l", "-c", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            // Its own process group, so a timeout also stops what its profile started.
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .map_err(LoginShellError::Start)?;
        let group = child
            .id()
            .and_then(|pid| i32::try_from(pid).ok())
            .map(Pid::from_raw);
        let output = {
            let waiting = child.wait_with_output();
            tokio::pin!(waiting);
            let output = tokio::time::timeout(self.timeout, &mut waiting).await;
            if let Some(group) = group {
                // Stops whatever the profile left running in the group. On a timeout the
                // shell isn't reaped yet, so its id can't belong to another process; once it
                // has exited, the group is usually empty and this fails with ESRCH.
                let _ = killpg(group, Signal::SIGKILL);
            }
            output
        };
        let output = output
            .map_err(|_| LoginShellError::TimedOut(self.timeout))?
            .map_err(LoginShellError::Wait)?;
        if !output.status.success() {
            return Err(LoginShellError::Failed(output.status));
        }
        parse(&output.stdout).ok_or(LoginShellError::NoVariables)
    }
}

/// The variables in what the shell printed: `name=value` entries, each ended by a NUL,
/// after the marker. `None` without the marker.
fn parse(stdout: &[u8]) -> Option<BTreeMap<OsString, OsString>> {
    let start = stdout
        .windows(MARKER.len())
        .position(|window| window == MARKER.as_bytes())?
        + MARKER.len();
    let vars = stdout[start..]
        .split(|byte| *byte == 0)
        .filter_map(|entry| {
            let equals = entry.iter().position(|byte| *byte == b'=')?;
            let (name, value) = (&entry[..equals], &entry[equals + 1..]);
            (!name.is_empty()).then(|| {
                (
                    OsStr::from_bytes(name).to_owned(),
                    OsStr::from_bytes(value).to_owned(),
                )
            })
        })
        .filter(|(name, _)| !SHELL_ONLY.iter().any(|only| name == *only))
        .collect();
    Some(vars)
}

/// Why the login shell's variables couldn't be read.
#[derive(Debug, thiserror::Error)]
pub(crate) enum LoginShellError {
    #[error("the login shell could not start")]
    Start(#[source] io::Error),
    #[error("could not wait for the login shell")]
    Wait(#[source] io::Error),
    #[error("the login shell didn't answer within {}s", .0.as_secs_f32())]
    TimedOut(Duration),
    #[error("the login shell failed ({0})")]
    Failed(ExitStatus),
    #[error("the login shell printed no variables")]
    NoVariables,
}
