//! Linux. Trust: Dailies can't do it yet, so it hands back the steps to do by hand. The
//! system's default browser is `xdg-open`'s.
//!
//! Known apps: Linux has no way of its own to find and launch them yet, so it asks as macOS
//! does, by bundle identifier through `osascript` and `open` on the host's `PATH`. Linux has
//! neither, so no app is detected and a chosen one doesn't open; the CLI tests put fakes of
//! both on the host's `PATH`, so they run on Linux too.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::Path;

use dailies_domain::settings::{Browser, Editor};
use tokio::process::Command;

use super::launch::LaunchError;
use super::{KnownApp, Trust, macos};
use crate::host::env::HostEnv;
use crate::proxy::ca::{Authority, COMMON_NAME};

/// The known browsers Linux lists: every one, as Linux asks as macOS does.
pub(super) const BROWSERS: &[Browser] = macos::BROWSERS;

/// The known editors Linux lists: every one, as Linux asks as macOS does.
pub(super) const EDITORS: &[Editor] = macos::EDITORS;

// Known apps.

pub(super) async fn detected(host_env: &HostEnv, apps: &[KnownApp]) -> HashSet<KnownApp> {
    macos::detected(host_env, apps).await
}

pub(super) async fn may_be_installed(host_env: &HostEnv, app: KnownApp) -> bool {
    macos::may_be_installed(host_env, app).await
}

pub(super) async fn open_in(
    host_env: &HostEnv,
    app: KnownApp,
    arguments: &[&OsStr],
) -> Result<(), LaunchError> {
    macos::open_in(host_env, app, arguments).await
}

/// The command that opens `url` in the system's default browser.
pub(super) fn default_browser(host_env: &HostEnv, url: &str) -> Command {
    let mut command = host_env.command("xdg-open");
    command.arg(url);
    command
}

// Trust.

/// The steps to trust `authority` by hand.
pub(super) fn trust(authority: &Authority) -> Trust {
    let certificate = authority.certificate_file();
    Trust::Manual(trust_steps(certificate))
}

/// The steps to stop trusting `authority` by hand.
pub(super) fn untrust(authority: &Authority) -> Trust {
    let certificate = authority.certificate_file();
    Trust::Manual(untrust_steps(certificate))
}

fn trust_steps(certificate: &Path) -> Vec<String> {
    let certificate = certificate.display();
    vec![
        format!(
            "Chrome and Chromium: certutil -d sql:$HOME/.pki/nssdb -A -t C,, -n \"{COMMON_NAME}\" \
             -i {certificate}"
        ),
        format!(
            "Firefox: Settings > Privacy & Security > Certificates > View Certificates > \
             Authorities > Import {certificate}, then trust it to identify websites"
        ),
        format!(
            "The system on Debian and Ubuntu: sudo cp {certificate} \
             /usr/local/share/ca-certificates/dailies.crt && sudo update-ca-certificates"
        ),
    ]
}

fn untrust_steps(certificate: &Path) -> Vec<String> {
    let certificate = certificate.display();
    vec![
        format!("Chrome and Chromium: certutil -d sql:$HOME/.pki/nssdb -D -n \"{COMMON_NAME}\""),
        format!(
            "Firefox: Settings > Privacy & Security > Certificates > View Certificates > \
             Authorities > {COMMON_NAME} > Delete or Distrust (it is {certificate})"
        ),
        "The system on Debian and Ubuntu: sudo rm /usr/local/share/ca-certificates/dailies.crt \
         && sudo update-ca-certificates --fresh"
            .to_owned(),
    ]
}
