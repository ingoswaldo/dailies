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
    /// It wasn't trusted or in the login keychain, so there was nothing to remove.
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

/// Whether the OS trusts `authority` as a root; `None` where Dailies can't tell.
pub(crate) async fn is_trusted_root(authority: &Authority) -> Result<Option<bool>, TrustError> {
    if !cfg!(target_os = "macos") {
        return Ok(None);
    }
    is_trusted(authority.certificate_file()).await.map(Some)
}

/// Undoes [`trust`]: removes the trust settings `authority` has, then deletes it from the
/// login keychain if it is there. Each step runs only when needed, so a certificate left in
/// the keychain untrusted, as when the user cancelled the password dialog, is still removed.
pub(crate) async fn untrust(authority: &Authority) -> Result<Trust, TrustError> {
    let certificate = authority.certificate_file();
    if !cfg!(target_os = "macos") {
        return Ok(Trust::Manual(untrust_steps(certificate)));
    }
    let trusted = is_trusted(certificate).await?;
    if trusted {
        security(&["remove-trusted-cert".as_ref(), certificate.as_os_str()]).await?;
    }
    let keychain = login_keychain()?;
    let fingerprint = authority.fingerprint();
    let in_keychain = is_in_keychain(&keychain, fingerprint).await?;
    if in_keychain {
        security(&[
            "delete-certificate".as_ref(),
            "-Z".as_ref(),
            fingerprint.as_ref(),
            keychain.as_os_str(),
        ])
        .await?;
    }
    if !trusted && !in_keychain {
        return Ok(Trust::NotTrusted);
    }
    info!(certificate = %certificate.display(), "removed the Dailies certificate authority from the login keychain");
    Ok(Trust::Removed)
}

/// Whether `keychain` holds the certificate whose SHA-256 is `fingerprint`.
async fn is_in_keychain(keychain: &Path, fingerprint: &str) -> Result<bool, TrustError> {
    // Every certificate with the CA's name, each with a `SHA-256 hash: <hex>` line. None
    // prints nothing.
    let found = security(&[
        "find-certificate".as_ref(),
        "-a".as_ref(),
        "-Z".as_ref(),
        "-c".as_ref(),
        COMMON_NAME.as_ref(),
        keychain.as_os_str(),
    ])
    .await?;
    Ok(found.lines().any(|line| {
        line.strip_prefix("SHA-256 hash:")
            .is_some_and(|hash| hash.trim().eq_ignore_ascii_case(fingerprint))
    }))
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

/// Runs `security <args>` and returns what it printed, or fails with what it said.
async fn security(args: &[&OsStr]) -> Result<String, TrustError> {
    let output = Command::new("security")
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
