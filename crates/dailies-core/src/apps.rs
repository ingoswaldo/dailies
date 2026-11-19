//! The user's own apps (EN-7, RV-3): which known browsers and editors are installed, and
//! starting a program that opens something in one, such as a browser or an editor.
//!
//! Both go through programs on the host's `PATH`, with the host's variables: `osascript`
//! asks macOS's `LaunchServices` which bundle identifiers have an app, wherever it is
//! installed (`~/Applications` too), and `open -b` opens in one. Other systems have
//! neither, so there no app is detected.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::io;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use tokio::process::Command;
use tracing::{debug, warn};

use crate::host::env::HostEnv;

/// How long a launch command gets to fail. One still running after this is an app that
/// stays open, such as `BROWSER=firefox`, and is left to run.
const FAILS_WITHIN: Duration = Duration::from_secs(5);

/// How long `LaunchServices` gets to say which apps are installed.
const DETECTION_TIMEOUT: Duration = Duration::from_secs(5);

/// Prints each of the bundle identifiers it is given that has an app, one per line.
const DETECT_SCRIPT: &str = "ObjC.import('AppKit');
function run(ids) {
  const workspace = $.NSWorkspace.sharedWorkspace;
  return ids.filter(id => !workspace.URLForApplicationWithBundleIdentifier(id).isNil()).join('\\n');
}";

/// Which of `bundle_ids` macOS has an app installed for. Asked every time, never cached,
/// so an app installed or removed since shows up. When it can't be asked, none is.
pub(crate) async fn detected(
    host_env: &HostEnv,
    bundle_ids: &[&'static str],
) -> HashSet<&'static str> {
    ask(host_env, bundle_ids).await.unwrap_or_default()
}

/// Whether the app `bundle_id` names may be opened: it is detected, or asking failed, as
/// detection can miss an app. Then `open -b` itself fails if the app isn't there. Without
/// `osascript`, as outside macOS, it is not.
pub(crate) async fn may_be_installed(host_env: &HostEnv, bundle_id: &'static str) -> bool {
    ask(host_env, &[bundle_id])
        .await
        .is_none_or(|found| found.contains(bundle_id))
}

/// Which of `bundle_ids` have an app; empty without `osascript`, `None` when asking failed.
async fn ask(host_env: &HostEnv, bundle_ids: &[&'static str]) -> Option<HashSet<&'static str>> {
    let mut command = host_env.command("osascript");
    command
        .args(["-l", "JavaScript", "-e", DETECT_SCRIPT])
        .args(bundle_ids)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = match tokio::time::timeout(DETECTION_TIMEOUT, command.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) if error.kind() == io::ErrorKind::NotFound => {
            debug!("no osascript on the host's PATH, so no app is detected");
            return Some(HashSet::new());
        }
        Ok(Err(error)) => {
            warn!(%error, "could not ask which apps are installed");
            return None;
        }
        Err(_) => {
            warn!(timeout = ?DETECTION_TIMEOUT, "asking which apps are installed timed out");
            return None;
        }
    };
    if !output.status.success() {
        warn!(
            status = %output.status,
            stderr = %String::from_utf8_lossy(&output.stderr).trim(),
            "could not ask which apps are installed"
        );
        return None;
    }
    let found = String::from_utf8_lossy(&output.stdout);
    let found: HashSet<&str> = found.lines().map(str::trim).collect();
    Some(
        bundle_ids
            .iter()
            .copied()
            .filter(|id| found.contains(id))
            .collect(),
    )
}

/// Opens `arguments` (URLs, files or folders) in the app `bundle_id` names, with
/// `open -b`.
pub(crate) async fn open_in(
    host_env: &HostEnv,
    bundle_id: &str,
    arguments: &[&OsStr],
) -> Result<(), LaunchError> {
    let mut command = host_env.command("open");
    command.arg("-b").arg(bundle_id).args(arguments);
    launch(command).await
}

/// Starts `command`, which hands something over to an app, and returns once it has, or
/// with its failure if it fails within a few seconds.
pub(crate) async fn launch(mut command: Command) -> Result<(), LaunchError> {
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
}
