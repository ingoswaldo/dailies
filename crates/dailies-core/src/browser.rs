//! Opening a URL in the user's browser (EN-7), as the browser setting says. System default:
//! the command in the host's `$BROWSER` when it has one, otherwise the system's default
//! browser through `open` (macOS) or `xdg-open`. A chosen browser: that app, by its bundle
//! identifier, ignoring `$BROWSER`.

use dailies_domain::settings::{Browser, BrowserSetting};

use crate::apps::{self, LaunchError};
use crate::host::env::HostEnv;

/// Opens `url` in the browser `setting` names, with the host's variables, returning once
/// the browser command has handed it over. A chosen browser that isn't installed is an
/// error, never a fall back to another.
pub(crate) async fn open(
    host_env: &HostEnv,
    setting: BrowserSetting,
    url: &str,
) -> Result<(), BrowserError> {
    if let Some(browser) = setting.chosen() {
        if !apps::may_be_installed(host_env, browser.bundle_id()).await {
            return Err(BrowserError::NotInstalled(browser));
        }
        return Ok(apps::open_in(host_env, browser.bundle_id(), &[url.as_ref()]).await?);
    }
    let command = if host_env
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
    Ok(apps::launch(command).await?)
}

/// Why the browser didn't open.
#[derive(Debug, thiserror::Error)]
pub(crate) enum BrowserError {
    #[error("{0} isn't installed")]
    NotInstalled(Browser),
    #[error("could not open the browser")]
    Launch(#[from] LaunchError),
}
