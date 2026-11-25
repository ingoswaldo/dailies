//! Linux. Trust: the certificate authority goes into the user's NSS databases through the
//! NSS tools' `certutil`, found on the host's `PATH`, without `sudo`: the shared database
//! Chrome and Chromium read, and each Firefox profile's. The system's store takes `sudo`, so
//! Dailies hands back the command for it.
//!
//! Known apps are found by their desktop-file IDs in the desktop's installed applications:
//! the `applications` folder of the user's data directory and of each system one, as the
//! XDG specifications define them. An app is launched through its desktop file with
//! `gio launch`, which runs it as the desktop's launcher would. The system's default browser
//! is `xdg-open`'s. Both programs are found on the host's `PATH`.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use dailies_domain::settings::{Browser, Editor};
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use tokio::process::Command;
use tracing::{info, warn};

use super::launch::{LaunchError, launch};
use super::{KnownApp, Trust, TrustError, TrustReport, TrustStore};
use crate::host::env::HostEnv;
use crate::proxy::ca::{Authority, COMMON_NAME};

/// The known browsers that have a Linux app: not Safari or Arc.
pub(super) const BROWSERS: &[Browser] = &[
    Browser::Chrome,
    Browser::Firefox,
    Browser::Brave,
    Browser::Edge,
];

/// Every known editor has a Linux app.
pub(super) const EDITORS: &[Editor] = &Editor::ALL;

/// The desktop-file IDs `app`'s Linux app has, its own package's first, then Ubuntu's snap's
/// and Flathub's where those differ.
fn desktop_ids(app: KnownApp) -> &'static [&'static str] {
    match app {
        KnownApp::Browser(browser) => match browser {
            Browser::Chrome => &["google-chrome.desktop", "com.google.Chrome.desktop"],
            Browser::Firefox => &[
                "firefox.desktop",
                "firefox-esr.desktop",
                "firefox_firefox.desktop",
                "org.mozilla.firefox.desktop",
            ],
            Browser::Brave => &[
                "brave-browser.desktop",
                "brave_brave.desktop",
                "com.brave.Browser.desktop",
            ],
            Browser::Edge => &["microsoft-edge.desktop", "com.microsoft.Edge.desktop"],
            Browser::Safari | Browser::Arc => &[],
        },
        KnownApp::Editor(editor) => match editor {
            Editor::VsCode => &[
                "code.desktop",
                "code_code.desktop",
                "com.visualstudio.code.desktop",
            ],
            Editor::Cursor => &["cursor.desktop", "cursor_cursor.desktop"],
            Editor::PhpStorm => &[
                "jetbrains-phpstorm.desktop",
                "phpstorm_phpstorm.desktop",
                "com.jetbrains.PhpStorm.desktop",
            ],
            Editor::Zed => &["dev.zed.Zed.desktop", "zed.desktop"],
            Editor::Sublime => &[
                "sublime_text.desktop",
                "sublime-text_subl.desktop",
                "com.sublimetext.three.desktop",
            ],
        },
    }
}

/// Which of `apps` have a desktop file.
pub(super) async fn detected(host_env: &HostEnv, apps: &[KnownApp]) -> HashSet<KnownApp> {
    let folders = applications_folders(host_env);
    let mut found = HashSet::new();
    for app in apps {
        if desktop_file(&folders, *app).await.is_some() {
            found.insert(*app);
        }
    }
    found
}

/// Whether `app` may be opened: it has a desktop file. Reading the folders can't fail the
/// way asking `LaunchServices` can, so this is detection itself.
pub(super) async fn may_be_installed(host_env: &HostEnv, app: KnownApp) -> bool {
    desktop_file(&applications_folders(host_env), app)
        .await
        .is_some()
}

/// Opens `arguments` (URLs, files or folders) in `app`, with `gio launch` and its desktop
/// file.
pub(super) async fn open_in(
    host_env: &HostEnv,
    app: KnownApp,
    arguments: &[&OsStr],
) -> Result<(), LaunchError> {
    let file = desktop_file(&applications_folders(host_env), app)
        .await
        .ok_or(LaunchError::NoDesktopFile)?;
    let mut command = host_env.command("gio");
    command.arg("launch").arg(file).args(arguments);
    launch(command).await
}

/// The folders the desktop's installed applications are in, the first one winning: the
/// user's data directory's, then each system data directory's, as the XDG Base Directory
/// specification defines them. A variable that isn't set, or holds a relative path, counts
/// as unset.
fn applications_folders(host_env: &HostEnv) -> Vec<PathBuf> {
    let absolute = |path: PathBuf| path.is_absolute().then_some(path);
    let user = host_env
        .var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .and_then(absolute)
        .or_else(|| home_dir(host_env).map(|home| home.join(".local/share")));
    let system: Vec<PathBuf> = host_env
        .var("XDG_DATA_DIRS")
        .map(|dirs| std::env::split_paths(&dirs).filter_map(absolute).collect())
        .unwrap_or_default();
    let system = if system.is_empty() {
        vec![
            PathBuf::from("/usr/local/share"),
            PathBuf::from("/usr/share"),
        ]
    } else {
        system
    };
    user.into_iter()
        .chain(system)
        .map(|dir| dir.join("applications"))
        .collect()
}

/// The desktop file `app` is installed with: for the first of its desktop-file IDs that
/// names one, the file in the first of `folders` that has it. One with `Hidden=true` means
/// the app was taken away under that ID, as the Desktop Entry specification says, even when
/// a later folder has it.
async fn desktop_file(folders: &[PathBuf], app: KnownApp) -> Option<PathBuf> {
    for id in desktop_ids(app) {
        for folder in folders {
            let file = folder.join(id);
            let entry = match tokio::fs::read_to_string(&file).await {
                Ok(entry) => entry,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    warn!(file = %file.display(), %error, "could not read a desktop file");
                    continue;
                }
            };
            if is_hidden(&entry) {
                break;
            }
            return Some(file);
        }
    }
    None
}

/// Whether a desktop file's `[Desktop Entry]` group says `Hidden=true`.
fn is_hidden(entry: &str) -> bool {
    let mut in_entry = false;
    for line in entry.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "Hidden"
        {
            return value.trim() == "true";
        }
    }
    false
}

/// The command that opens `url` in the system's default browser.
pub(super) fn default_browser(host_env: &HostEnv, url: &str) -> Command {
    let mut command = host_env.command("xdg-open");
    command.arg(url);
    command
}

// Trust.

/// The package that has `certutil` on Ubuntu and Debian.
pub(super) const CERTUTIL_PACKAGE: &str = "libnss3-tools";

/// The NSS database Chrome and Chromium read, in the home directory. Trusting creates it
/// when it isn't there yet, as before Chrome first runs, so Chrome finds the CA in it.
const SHARED_DATABASE: &str = ".pki/nssdb";

/// Other browsers' own NSS databases in the home directory, used where they exist: Ubuntu's
/// Chromium snap.
const OTHER_DATABASES: &[&str] = &["snap/chromium/current/.pki/nssdb"];

/// The folders of Firefox profiles in the home directory: Mozilla's and the distributions'
/// packages, Ubuntu's snap, and Flathub's.
const FIREFOX_PROFILES: &[&str] = &[
    ".mozilla/firefox",
    "snap/firefox/common/.mozilla/firefox",
    ".var/app/org.mozilla.firefox/.mozilla/firefox",
];

/// The file that makes a folder an NSS database.
const DATABASE_FILE: &str = "cert9.db";

/// Where Debian's and Ubuntu's `update-ca-certificates` reads certificates added by hand.
const SYSTEM_CERTIFICATE: &str = "/usr/local/share/ca-certificates/dailies.crt";

/// Adds `authority` to each of the user's NSS databases that doesn't hold it yet.
pub(super) async fn trust(
    host_env: &HostEnv,
    authority: &Authority,
) -> Result<TrustReport, TrustError> {
    // Found first, so nothing changes without it.
    let certutil = Certutil::find(host_env)?;
    let home = home(host_env)?;
    let shared = home.join(SHARED_DATABASE);
    if !is_database(&shared).await {
        certutil.create(&shared).await?;
    }
    let databases = databases(&home).await;
    let certificate = authority.certificate_file();
    let mut outcome = Trust::AlreadyTrusted;
    for database in &databases {
        if !certutil.holds(database, authority).await? {
            certutil.add(database, certificate).await?;
            outcome = Trust::Trusted;
        }
    }
    if outcome == Trust::Trusted {
        info!(certificate = %certificate.display(), databases = databases.len(), "the user's NSS databases trust the Dailies certificate authority");
    }
    Ok(TrustReport {
        outcome,
        store: TrustStore::NssDatabases(databases),
        system_command: Some(format!(
            "sudo cp {} {SYSTEM_CERTIFICATE} && sudo update-ca-certificates",
            quoted(certificate)
        )),
    })
}

/// Undoes [`trust`]: deletes `authority` from each of the user's NSS databases that holds
/// it.
pub(super) async fn untrust(
    host_env: &HostEnv,
    authority: &Authority,
) -> Result<TrustReport, TrustError> {
    let certutil = Certutil::find(host_env)?;
    let home = home(host_env)?;
    let databases = databases(&home).await;
    let mut outcome = Trust::NotTrusted;
    for database in &databases {
        let named = certutil.named(database).await?;
        if !named
            .iter()
            .any(|certificate| authority.matches(certificate))
        {
            continue;
        }
        // `-D` deletes one certificate with the CA's name, the one NSS picks, so an older
        // Dailies CA with the same name may go first; deleting stops once this one is gone.
        for _ in 0..named.len() {
            certutil.delete(database).await?;
            if !certutil.holds(database, authority).await? {
                break;
            }
        }
        outcome = Trust::Removed;
    }
    if outcome == Trust::Removed {
        info!(certificate = %authority.certificate_file().display(), "removed the Dailies certificate authority from the user's NSS databases");
    }
    Ok(TrustReport {
        outcome,
        store: TrustStore::NssDatabases(databases),
        system_command: Some(format!(
            "sudo rm -f {SYSTEM_CERTIFICATE} && sudo update-ca-certificates --fresh"
        )),
    })
}

/// The home directory the host's programs run with.
fn home(host_env: &HostEnv) -> Result<PathBuf, TrustError> {
    home_dir(host_env).ok_or(TrustError::NoHomeDirectory)
}

/// The home directory the host's programs run with, if it has one.
fn home_dir(host_env: &HostEnv) -> Option<PathBuf> {
    host_env
        .var("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(std::env::home_dir)
}

/// The NSS databases in `home` that exist: the shared one, other browsers' own, then each
/// Firefox profile's, in order of name.
async fn databases(home: &Path) -> Vec<PathBuf> {
    let mut databases = Vec::new();
    for database in std::iter::once(&SHARED_DATABASE).chain(OTHER_DATABASES) {
        let database = home.join(database);
        if is_database(&database).await {
            databases.push(database);
        }
    }
    for folder in FIREFOX_PROFILES {
        databases.extend(profiles(&home.join(folder)).await);
    }
    databases
}

/// The profiles in `folder` that have an NSS database. Firefox creates it as a profile
/// first runs, and keeps other folders next to its profiles, such as crash reports.
async fn profiles(folder: &Path) -> Vec<PathBuf> {
    let mut entries = match tokio::fs::read_dir(folder).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            warn!(folder = %folder.display(), %error, "could not list Firefox profiles");
            return Vec::new();
        }
    };
    let mut profiles = Vec::new();
    loop {
        match entries.next_entry().await {
            Ok(Some(entry)) => {
                let profile = entry.path();
                if is_database(&profile).await {
                    profiles.push(profile);
                }
            }
            Ok(None) => break,
            Err(error) => {
                warn!(folder = %folder.display(), %error, "could not list every Firefox profile");
                break;
            }
        }
    }
    profiles.sort();
    profiles
}

async fn is_database(folder: &Path) -> bool {
    tokio::fs::try_exists(folder.join(DATABASE_FILE))
        .await
        .unwrap_or(false)
}

/// The NSS tools' `certutil`, found on the host's `PATH`.
struct Certutil<'a> {
    program: PathBuf,
    host_env: &'a HostEnv,
}

impl<'a> Certutil<'a> {
    /// `certutil` on the host's `PATH`, or the error that names its package.
    fn find(host_env: &'a HostEnv) -> Result<Self, TrustError> {
        let program = dailies_agents::detect::find("certutil", &host_env.path())
            .ok_or(TrustError::NoCertutil)?;
        Ok(Self { program, host_env })
    }

    /// Creates an empty NSS database in `database`, and the folder for it, which only its
    /// owner may open, as Chrome makes it.
    async fn create(&self, database: &Path) -> Result<(), TrustError> {
        tokio::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(database)
            .await
            .map_err(|source| TrustError::CreateDatabase {
                path: database.to_owned(),
                source,
            })?;
        self.change("-N", database, &["--empty-password".as_ref()])
            .await
    }

    /// Whether `database` holds `authority`'s certificate.
    async fn holds(&self, database: &Path, authority: &Authority) -> Result<bool, TrustError> {
        Ok(self
            .named(database)
            .await?
            .iter()
            .any(|certificate| authority.matches(certificate)))
    }

    /// The certificates `database` holds with the CA's name: this CA's, and any older
    /// Dailies CA's. A database `certutil` can't read counts as holding none, so adding to
    /// it says why.
    async fn named(&self, database: &Path) -> Result<Vec<CertificateDer<'static>>, TrustError> {
        // As PEM. It fails when there is none.
        let output = self
            .run(
                "-L",
                database,
                &["-n".as_ref(), COMMON_NAME.as_ref(), "-a".as_ref()],
            )
            .await?;
        if !output.status.success() {
            return Ok(Vec::new());
        }
        Ok(CertificateDer::pem_slice_iter(&output.stdout)
            .filter_map(Result::ok)
            .collect())
    }

    /// Adds `certificate` to `database` as a CA trusted to identify websites.
    async fn add(&self, database: &Path, certificate: &Path) -> Result<(), TrustError> {
        self.change(
            "-A",
            database,
            &[
                "-t".as_ref(),
                "C,,".as_ref(),
                "-n".as_ref(),
                COMMON_NAME.as_ref(),
                "-i".as_ref(),
                certificate.as_os_str(),
            ],
        )
        .await
    }

    async fn delete(&self, database: &Path) -> Result<(), TrustError> {
        self.change("-D", database, &["-n".as_ref(), COMMON_NAME.as_ref()])
            .await
    }

    /// Runs `certutil <action> -d sql:<database> <args>`, and fails with what it said
    /// unless it succeeds.
    async fn change(
        &self,
        action: &str,
        database: &Path,
        args: &[&OsStr],
    ) -> Result<(), TrustError> {
        let output = self.run(action, database, args).await?;
        if output.status.success() {
            return Ok(());
        }
        Err(TrustError::Failed {
            program: "certutil",
            command: format!("{action} -d sql:{}", database.display()),
            status: output.status,
            said: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        })
    }

    /// Runs `certutil <action> -d sql:<database> <args>` with the host's variables.
    async fn run(
        &self,
        action: &str,
        database: &Path,
        args: &[&OsStr],
    ) -> Result<Output, TrustError> {
        let mut location = OsString::from("sql:");
        location.push(database);
        self.host_env
            .command(&self.program)
            .arg(action)
            .arg("-d")
            .arg(location)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .await
            .map_err(TrustError::RunCertutil)
    }
}

/// `path` as one shell word, quoted only when it needs to be.
fn quoted(path: &Path) -> String {
    let path = path.to_string_lossy();
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+,:@%".contains(c);
    if !path.is_empty() && path.chars().all(plain) {
        return path.into_owned();
    }
    format!("'{}'", path.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_known_app_linux_lists_has_desktop_file_ids_of_its_own() {
        let apps: Vec<KnownApp> = BROWSERS
            .iter()
            .map(|browser| KnownApp::from(*browser))
            .chain(EDITORS.iter().map(|editor| KnownApp::from(*editor)))
            .collect();

        let ids: Vec<&str> = apps
            .iter()
            .flat_map(|app| desktop_ids(*app))
            .copied()
            .collect();

        assert!(apps.iter().all(|app| !desktop_ids(*app).is_empty()));
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
        let none: &[&str] = &[];
        assert_eq!(desktop_ids(Browser::Safari.into()), none);
        assert_eq!(desktop_ids(Browser::Arc.into()), none);
    }

    #[test]
    fn a_path_is_one_shell_word() {
        assert_eq!(
            quoted(Path::new("/home/me/.dailies/ca/ca.crt")),
            "/home/me/.dailies/ca/ca.crt"
        );
        assert_eq!(
            quoted(Path::new("/home/me/My Dailies/ca.crt")),
            "'/home/me/My Dailies/ca.crt'"
        );
        assert_eq!(
            quoted(Path::new("/home/me/it's/ca.crt")),
            "'/home/me/it'\\''s/ca.crt'"
        );
    }
}
