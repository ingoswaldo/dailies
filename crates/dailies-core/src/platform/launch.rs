//! Starting a program that hands something over to an app, such as a browser or an editor,
//! on every platform.

use std::io;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use tokio::process::Command;

/// How long a launch command gets to fail. One still running after this is an app that
/// stays open, such as `BROWSER=firefox`, and is left to run.
const FAILS_WITHIN: Duration = Duration::from_secs(5);

/// Starts `command`, which hands something over to an app, and returns once it has, or
/// with its failure if it fails within a few seconds.
pub(super) async fn launch(mut command: Command) -> Result<(), LaunchError> {
    let program = command
        .as_std()
        .get_program()
        .to_string_lossy()
        .into_owned();
    // Its own process group, so Ctrl-C in the terminal running the host doesn't reach an
    // app it started. No pipes, which an app that outlives this would write into.
    let mut child = command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| LaunchError::Start {
            program: program.clone(),
            source,
        })?;
    match tokio::time::timeout(FAILS_WITHIN, child.wait()).await {
        Ok(Ok(status)) if !status.success() => Err(LaunchError::Failed { program, status }),
        Ok(Err(source)) => Err(LaunchError::Wait { program, source }),
        // Tokio reaps a child that is still running when it is dropped.
        Ok(Ok(_)) | Err(_) => Ok(()),
    }
}

/// Why a launch command didn't hand its arguments over.
#[derive(Debug, thiserror::Error)]
pub(crate) enum LaunchError {
    #[error("could not start `{program}`")]
    Start {
        program: String,
        #[source]
        source: io::Error,
    },
    #[error("could not wait for `{program}`")]
    Wait {
        program: String,
        #[source]
        source: io::Error,
    },
    #[error("`{program}` failed ({status})")]
    Failed { program: String, status: ExitStatus },
    /// Linux: the app's desktop file went away after it was detected.
    #[error("its desktop file is gone")]
    NoDesktopFile,
}
