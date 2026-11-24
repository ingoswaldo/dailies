//! macOS. Trust: the certificate authority becomes a trusted root in the user's login
//! keychain through the `security` tool, which asks for the user's password. Known apps are
//! found and launched by their bundle identifiers: `osascript` asks `LaunchServices` which
//! have an app, wherever it is installed (`~/Applications` too), and `open -b` opens in one.
//! The system's default browser is `open`'s. Every program is found on the host's `PATH`.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use dailies_domain::settings::{Browser, Editor};
use tokio::process::Command;
use tracing::{debug, info, warn};

use super::launch::{LaunchError, launch};
use super::{KnownApp, Trust};
use crate::host::env::HostEnv;
use crate::proxy::ca::{Authority, COMMON_NAME};

/// Every known browser has a macOS app.
pub(super) const BROWSERS: &[Browser] = &Browser::ALL;

/// Every known editor has a macOS app.
pub(super) const EDITORS: &[Editor] = &Editor::ALL;

/// The bundle identifier of `app`'s macOS app.
fn bundle_id(app: KnownApp) -> &'static str {
    match app {
        KnownApp::Browser(browser) => match browser {
            Browser::Chrome => "com.google.Chrome",
            Browser::Firefox => "org.mozilla.firefox",
            Browser::Safari => "com.apple.Safari",
            Browser::Arc => "company.thebrowser.Browser",
            Browser::Brave => "com.brave.Browser",
            Browser::Edge => "com.microsoft.edgemac",
        },
        KnownApp::Editor(editor) => match editor {
            Editor::VsCode => "com.microsoft.VSCode",
            Editor::Cursor => "com.todesktop.230313mzl4w4u92",
            Editor::PhpStorm => "com.jetbrains.PhpStorm",
            Editor::Zed => "dev.zed.Zed",
            Editor::Sublime => "com.sublimetext.4",
        },
    }
}

// Known apps.

/// How long `LaunchServices` gets to say which apps are installed.
const DETECTION_TIMEOUT: Duration = Duration::from_secs(5);

/// Prints each of the bundle identifiers it is given that has an app, one per line.
const DETECT_SCRIPT: &str = "ObjC.import('AppKit');
function run(ids) {
  const workspace = $.NSWorkspace.sharedWorkspace;
  return ids.filter(id => !workspace.URLForApplicationWithBundleIdentifier(id).isNil()).join('\\n');
}";

/// Which of `apps` have an app installed. When it can't be asked, none.
pub(super) async fn detected(host_env: &HostEnv, apps: &[KnownApp]) -> HashSet<KnownApp> {
    ask(host_env, apps).await.unwrap_or_default()
}

/// Whether `app` may be opened: it is detected, or asking failed, as detection can miss an
/// app. Then `open -b` itself fails if the app isn't there. Without `osascript` on the
/// host's `PATH` it is not.
pub(super) async fn may_be_installed(host_env: &HostEnv, app: KnownApp) -> bool {
    ask(host_env, &[app])
        .await
        .is_none_or(|found| found.contains(&app))
}

/// Which of `apps` have an app; empty without `osascript`, `None` when asking failed.
async fn ask(host_env: &HostEnv, apps: &[KnownApp]) -> Option<HashSet<KnownApp>> {
    let mut command = host_env.command("osascript");
    command
        .args(["-l", "JavaScript", "-e", DETECT_SCRIPT])
        .args(apps.iter().map(|app| bundle_id(*app)))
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
        apps.iter()
            .copied()
            .filter(|app| found.contains(bundle_id(*app)))
            .collect(),
    )
}

/// Opens `arguments` (URLs, files or folders) in `app`, with `open -b`.
pub(super) async fn open_in(
    host_env: &HostEnv,
    app: KnownApp,
    arguments: &[&OsStr],
) -> Result<(), LaunchError> {
    let mut command = host_env.command("open");
    command.arg("-b").arg(bundle_id(app)).args(arguments);
    launch(command).await
}

/// The command that opens `url` in the system's default browser.
pub(super) fn default_browser(host_env: &HostEnv, url: &str) -> Command {
    let mut command = host_env.command("open");
    command.arg(url);
    command
}

// Trust.

/// Makes the login keychain trust `authority` as a root, unless macOS already does.
pub(super) async fn trust(host_env: &HostEnv, authority: &Authority) -> Result<Trust, TrustError> {
    let certificate = authority.certificate_file();
    if is_trusted(host_env, certificate).await? {
        return Ok(Trust::AlreadyTrusted);
    }
    let keychain = login_keychain()?;
    security(
        host_env,
        &[
            "add-trusted-cert".as_ref(),
            "-r".as_ref(),
            "trustRoot".as_ref(),
            "-k".as_ref(),
            keychain.as_os_str(),
            certificate.as_os_str(),
        ],
    )
    .await?;
    info!(certificate = %certificate.display(), "the login keychain trusts the Dailies certificate authority");
    Ok(Trust::Trusted)
}

/// Whether macOS trusts `authority` as a root.
pub(super) async fn is_trusted_root(
    host_env: &HostEnv,
    authority: &Authority,
) -> Result<bool, TrustError> {
    is_trusted(host_env, authority.certificate_file()).await
}

/// Undoes [`trust`]: removes the trust settings `authority` has, then deletes it from the
/// login keychain if it is there. Each step runs only when needed, so a certificate left in
/// the keychain untrusted, as when the user cancelled the password dialog, is still removed.
pub(super) async fn untrust(
    host_env: &HostEnv,
    authority: &Authority,
) -> Result<Trust, TrustError> {
    let certificate = authority.certificate_file();
    let trusted = is_trusted(host_env, certificate).await?;
    if trusted {
        security(
            host_env,
            &["remove-trusted-cert".as_ref(), certificate.as_os_str()],
        )
        .await?;
    }
    let keychain = login_keychain()?;
    let fingerprint = authority.fingerprint();
    let in_keychain = is_in_keychain(host_env, &keychain, fingerprint).await?;
    if in_keychain {
        security(
            host_env,
            &[
                "delete-certificate".as_ref(),
                "-Z".as_ref(),
                fingerprint.as_ref(),
                keychain.as_os_str(),
            ],
        )
        .await?;
    }
    if !trusted && !in_keychain {
        return Ok(Trust::NotTrusted);
    }
    info!(certificate = %certificate.display(), "removed the Dailies certificate authority from the login keychain");
    Ok(Trust::Removed)
}

/// Whether `keychain` holds the certificate whose SHA-256 is `fingerprint`.
async fn is_in_keychain(
    host_env: &HostEnv,
    keychain: &Path,
    fingerprint: &str,
) -> Result<bool, TrustError> {
    // Every certificate with the CA's name, each with a `SHA-256 hash: <hex>` line. None
    // prints nothing.
    let found = security(
        host_env,
        &[
            "find-certificate".as_ref(),
            "-a".as_ref(),
            "-Z".as_ref(),
            "-c".as_ref(),
            COMMON_NAME.as_ref(),
            keychain.as_os_str(),
        ],
    )
    .await?;
    Ok(found.lines().any(|line| {
        line.strip_prefix("SHA-256 hash:")
            .is_some_and(|hash| hash.trim().eq_ignore_ascii_case(fingerprint))
    }))
}

/// Whether macOS trusts `certificate` as a root, by the user's or an admin's trust settings.
async fn is_trusted(host_env: &HostEnv, certificate: &Path) -> Result<bool, TrustError> {
    // -l: the certificate is itself a CA; -L: never fetch anything over the network.
    let status = host_env
        .command("security")
        .args(["verify-cert", "-q", "-l", "-L", "-c"])
        .arg(certificate)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map_err(TrustError::Run)?;
    Ok(status.success())
}

/// Runs `security <args>` and returns what it printed, or fails with what it said.
async fn security(host_env: &HostEnv, args: &[&OsStr]) -> Result<String, TrustError> {
    let output = host_env
        .command("security")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(TrustError::Run)?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(TrustError::Failed {
        command: args.first().map_or_else(String::new, |command| {
            command.to_string_lossy().into_owned()
        }),
        status: output.status,
        said: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}

fn login_keychain() -> Result<PathBuf, TrustError> {
    let home = std::env::home_dir().ok_or(TrustError::NoHomeDirectory)?;
    Ok(home.join("Library/Keychains/login.keychain-db"))
}

/// Why a trust step failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum TrustError {
    #[error("could not run macOS's `security` tool")]
    Run(#[source] io::Error),
    #[error("`security {command}` failed ({status}): {said}")]
    Failed {
        command: String,
        status: ExitStatus,
        /// What it wrote to stderr.
        said: String,
    },
    #[error("could not find the home directory, so not the login keychain either")]
    NoHomeDirectory,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_known_app_has_its_own_bundle_identifier() {
        let apps: Vec<KnownApp> = BROWSERS
            .iter()
            .map(|browser| KnownApp::from(*browser))
            .chain(EDITORS.iter().map(|editor| KnownApp::from(*editor)))
            .collect();

        let ids: HashSet<&str> = apps.iter().map(|app| bundle_id(*app)).collect();

        assert_eq!(ids.len(), apps.len());
    }
}
