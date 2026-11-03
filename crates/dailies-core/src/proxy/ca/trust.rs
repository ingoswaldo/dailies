//! The one-time trust step (EN-6): on macOS the CA becomes a trusted root in the user's login
//! keychain through the `security` tool, which asks for the user's password. Elsewhere
//! Dailies can't do it yet, so it hands back the steps to do by hand.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};

use tokio::process::Command;
use tracing::info;

use super::Authority;
use super::authority::COMMON_NAME;

/// What a trust step did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Trust {
    Trusted,
    /// It was trusted already, so nothing changed.
    AlreadyTrusted,
    /// It is no longer trusted, nor in the login keychain.
    Removed,
    /// It wasn't trusted, so there was nothing to remove.
    NotTrusted,
    /// Dailies can't do it on this system; these are the steps to do by hand.
    Manual(Vec<String>),
}

/// Makes the OS trust `authority` as a root, unless it already does.
pub(crate) async fn trust(authority: &Authority) -> Result<Trust, TrustError> {
    let certificate = authority.certificate_file();
    if !cfg!(target_os = "macos") {
        return Ok(Trust::Manual(trust_steps(certificate)));
    }
    if is_trusted(certificate).await? {
        return Ok(Trust::AlreadyTrusted);
    }
    let keychain = login_keychain()?;
    security(&[
        "add-trusted-cert".as_ref(),
        "-r".as_ref(),
        "trustRoot".as_ref(),
        "-k".as_ref(),
        keychain.as_os_str(),
        certificate.as_os_str(),
    ])
    .await?;
    info!(certificate = %certificate.display(), "the login keychain trusts the Dailies certificate authority");
    Ok(Trust::Trusted)
}

/// Undoes [`trust`]: deletes `authority` and its trust settings from the login keychain.
pub(crate) async fn untrust(authority: &Authority) -> Result<Trust, TrustError> {
    let certificate = authority.certificate_file();
    if !cfg!(target_os = "macos") {
        return Ok(Trust::Manual(untrust_steps(certificate)));
    }
    if !is_trusted(certificate).await? {
        return Ok(Trust::NotTrusted);
    }
    let keychain = login_keychain()?;
    let fingerprint = authority.fingerprint();
    security(&[
        "delete-certificate".as_ref(),
        "-Z".as_ref(),
        fingerprint.as_ref(),
        "-t".as_ref(),
        keychain.as_os_str(),
    ])
    .await?;
    info!(certificate = %certificate.display(), "removed the Dailies certificate authority from the login keychain");
    Ok(Trust::Removed)
}

/// Whether macOS trusts `certificate` as a root, by the user's or an admin's trust settings.
async fn is_trusted(certificate: &Path) -> Result<bool, TrustError> {
    // -l: the certificate is itself a CA; -L: never fetch anything over the network.
    let status = Command::new("security")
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

/// Runs `security <args>`, failing with what it said when it fails.
async fn security(args: &[&OsStr]) -> Result<(), TrustError> {
    let output = Command::new("security")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(TrustError::Run)?;
    if output.status.success() {
        return Ok(());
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
