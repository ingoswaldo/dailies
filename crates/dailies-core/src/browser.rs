//! Opening a URL in the user's browser (EN-7): the command in the host's `$BROWSER` when it
//! has one, otherwise the system's default browser through `open` (macOS) or `xdg-open`.

use std::io;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use crate::host::env::HostEnv;

/// How long the browser command gets to fail. One still running after this is a browser
/// that stays open, such as `BROWSER=firefox`, and is left to run.
const FAILS_WITHIN: Duration = Duration::from_secs(5);

/// Opens `url`, with the host's variables, returning once the browser command has handed
/// it over.
pub(crate) async fn open(host_env: &HostEnv, url: &str) -> Result<(), BrowserError> {
    let mut command = if host_env
        .var("BROWSER")
        .is_some_and(|browser| !browser.is_empty())
    {
        // Unquoted, so `BROWSER="open -a Firefox"` splits into its words.
        let mut command = host_env.command("sh");
        command.args(["-c", "exec $BROWSER \"$1\"", "sh", url]);
        command
    } else if cfg!(target_os = "macos") {
        let mut command = host_env.command("open");
        command.arg(url);
        command
    } else {
        let mut command = host_env.command("xdg-open");
        command.arg(url);
        command
    };
    // Its own process group, so Ctrl-C in the terminal running the host doesn't reach a
    // browser it started. No pipes, which a browser that outlives this would write into.
    let mut browser = command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(BrowserError::Start)?;
    match tokio::time::timeout(FAILS_WITHIN, browser.wait()).await {
        Ok(Ok(status)) if !status.success() => Err(BrowserError::Failed(status)),
        Ok(Err(error)) => Err(BrowserError::Wait(error)),
        // Tokio reaps a child that is still running when it is dropped.
        Ok(Ok(_)) | Err(_) => Ok(()),
    }
}

/// Why the browser didn't open.
#[derive(Debug, thiserror::Error)]
pub(crate) enum BrowserError {
    #[error("could not start the browser")]
    Start(#[source] io::Error),
    #[error("could not wait for the browser command")]
    Wait(#[source] io::Error),
    #[error("the browser command failed ({0})")]
    Failed(ExitStatus),
}
