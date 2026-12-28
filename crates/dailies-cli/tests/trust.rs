//! `dailies trust` (EN-6): on macOS the local certificate authority becomes a trusted root in
//! the login keychain, and on Linux it goes into the user's NSS databases; `--remove` takes it
//! out again.

mod support;

#[cfg(target_os = "macos")]
#[allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]
mod macos {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::process::Command;

    use super::support::{Sandbox, assert_success, stderr, stdout};

    /// A stand-in for macOS's `security` tool, put first on the host's `PATH` so no test
    /// touches the real keychain. It records each call and keeps two facts, as a real
    /// keychain would: whether the certificate is in the login keychain, and whether it is
    /// trusted.
    struct FakeSecurity {
        bin: PathBuf,
        calls: PathBuf,
    }

    impl FakeSecurity {
        fn new(sandbox: &Sandbox) -> Self {
            Self::with_trust_step(sandbox, "touch \"$dir/trusted\"")
        }

        /// One whose `add-trusted-cert` adds the certificate to the keychain but then fails
        /// to trust it, as when the user cancels macOS's password dialog.
        fn refusing(sandbox: &Sandbox) -> Self {
            Self::with_trust_step(
                sandbox,
                "echo 'SecTrustSettingsSetTrustSettings: The authorization was canceled by \
                 the user.' >&2; exit 1",
            )
        }

        fn with_trust_step(sandbox: &Sandbox, trust_step: &str) -> Self {
            let dir = sandbox.path().join("fake-security");
            let bin = dir.join("bin");
            fs::create_dir_all(&bin).unwrap();
            let script = bin.join("security");
            fs::write(
                &script,
                format!(
                    "#!/bin/sh\n\
                     dir='{dir}'\n\
                     echo \"$*\" >> \"$dir/calls.log\"\n\
                     case \"$1\" in\n\
                       verify-cert) [ -e \"$dir/trusted\" ] ;;\n\
                       add-trusted-cert)\n\
                         for certificate; do :; done\n\
                         cp \"$certificate\" \"$dir/in-keychain.crt\"\n\
                         {trust_step} ;;\n\
                       remove-trusted-cert) rm -f \"$dir/trusted\" ;;\n\
                       find-certificate)\n\
                         if [ -e \"$dir/in-keychain.crt\" ]; then\n\
                           openssl x509 -noout -fingerprint -sha256 -in \"$dir/in-keychain.crt\" \\\n\
                             | sed 's/://g; s/.*=/SHA-256 hash: /'\n\
                           echo 'SHA-1 hash: 0000000000000000000000000000000000000000'\n\
                         fi ;;\n\
                       delete-certificate) rm -f \"$dir/in-keychain.crt\" ;;\n\
                       *) echo \"unexpected: security $*\" >&2; exit 64 ;;\n\
                     esac\n",
                    dir = dir.display(),
                ),
            )
            .unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
            Self {
                bin,
                calls: dir.join("calls.log"),
            }
        }

        /// Puts this `security` first on `command`'s `PATH`.
        fn install(&self, command: &mut Command) {
            let path = std::env::var("PATH").unwrap_or_default();
            command.env("PATH", format!("{}:{path}", self.bin.display()));
        }

        /// The calls whose first argument is `subcommand`, each as its arguments joined by
        /// spaces.
        fn calls_to(&self, subcommand: &str) -> Vec<String> {
            fs::read_to_string(&self.calls)
                .unwrap_or_default()
                .lines()
                .filter(|call| call.split(' ').next() == Some(subcommand))
                .map(str::to_owned)
                .collect()
        }
    }

    fn login_keychain() -> PathBuf {
        std::env::home_dir()
            .unwrap()
            .join("Library/Keychains/login.keychain-db")
    }

    /// The CA certificate's SHA-256 fingerprint, as openssl computes it: uppercase hex.
    fn fingerprint(certificate: &std::path::Path) -> String {
        let output = Command::new("openssl")
            .args(["x509", "-noout", "-fingerprint", "-sha256", "-in"])
            .arg(certificate)
            .output()
            .unwrap();
        assert_success(&output);
        stdout(&output)
            .trim()
            .rsplit_once('=')
            .unwrap()
            .1
            .replace(':', "")
            .to_uppercase()
    }

    #[test]
    fn trust_adds_the_certificate_authority_to_the_login_keychain_once() {
        let sandbox = Sandbox::new();
        let security = FakeSecurity::new(&sandbox);
        let _serve = sandbox.serve_with(|command| security.install(command));

        let first = sandbox.dailies(&["trust"]);
        let second = sandbox.dailies(&["trust"]);

        assert_success(&first);
        assert_success(&second);
        let ca = sandbox.ca_certificate();
        assert!(stdout(&first).contains("Trusted"), "{}", stdout(&first));
        assert!(
            stdout(&second).contains("already trusted"),
            "{}",
            stdout(&second)
        );
        assert_eq!(
            security.calls_to("add-trusted-cert"),
            [format!(
                "add-trusted-cert -r trustRoot -p ssl -p basic -k {} {}",
                login_keychain().display(),
                ca.display()
            )]
        );
    }

    #[test]
    fn trust_remove_deletes_the_certificate_authority_and_its_trust_from_the_login_keychain() {
        let sandbox = Sandbox::new();
        let security = FakeSecurity::new(&sandbox);
        let _serve = sandbox.serve_with(|command| security.install(command));
        assert_success(&sandbox.dailies(&["trust"]));

        let removed = sandbox.dailies(&["trust", "--remove"]);
        let again = sandbox.dailies(&["trust", "--remove"]);

        assert_success(&removed);
        assert_success(&again);
        assert!(stdout(&removed).contains("Removed"), "{}", stdout(&removed));
        assert!(
            stdout(&again).contains("nothing to remove"),
            "{}",
            stdout(&again)
        );
        let ca = sandbox.ca_certificate();
        assert_eq!(
            security.calls_to("remove-trusted-cert"),
            [format!("remove-trusted-cert {}", ca.display())]
        );
        assert_eq!(
            security.calls_to("delete-certificate"),
            [format!(
                "delete-certificate -Z {} {}",
                fingerprint(&ca),
                login_keychain().display()
            )]
        );
    }

    #[test]
    fn trust_remove_deletes_a_certificate_authority_left_in_the_keychain_untrusted() {
        let sandbox = Sandbox::new();
        let security = FakeSecurity::refusing(&sandbox);
        let _serve = sandbox.serve_with(|command| security.install(command));
        // macOS added the certificate before the user cancelled the password dialog.
        assert!(!sandbox.dailies(&["trust"]).status.success());

        let removed = sandbox.dailies(&["trust", "--remove"]);

        assert_success(&removed);
        assert!(stdout(&removed).contains("Removed"), "{}", stdout(&removed));
        assert_eq!(
            security.calls_to("remove-trusted-cert"),
            Vec::<String>::new()
        );
        assert_eq!(
            security.calls_to("delete-certificate"),
            [format!(
                "delete-certificate -Z {} {}",
                fingerprint(&sandbox.ca_certificate()),
                login_keychain().display()
            )]
        );
    }

    #[test]
    fn trust_fails_with_what_security_said_when_the_user_cancels() {
        let sandbox = Sandbox::new();
        let security = FakeSecurity::refusing(&sandbox);
        let _serve = sandbox.serve_with(|command| security.install(command));

        let refused = sandbox.dailies(&["trust"]);

        assert!(!refused.status.success());
        assert!(
            stderr(&refused).contains("The authorization was canceled by the user"),
            "{}",
            stderr(&refused)
        );
    }
}

#[cfg(target_os = "linux")]
#[allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]
mod linux {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    use super::support::{Sandbox, Serve, assert_success, stderr, stdout};

    /// The name the certificate authority has in an NSS database.
    const NICKNAME: &str = "Dailies Development CA";

    /// The home folder the host runs with: a Firefox profile from Mozilla's package and one
    /// from Ubuntu's snap, each with its NSS database, and Firefox's crash reports folder,
    /// which isn't a profile. No shared NSS database yet, as before Chrome first runs.
    fn user_home(sandbox: &Sandbox) -> PathBuf {
        let home = sandbox.path().join("user");
        for profile in profiles(&home) {
            fs::create_dir_all(&profile).unwrap();
            fs::write(profile.join("cert9.db"), "").unwrap();
        }
        fs::create_dir_all(home.join(".mozilla/firefox/Crash Reports")).unwrap();
        home
    }

    fn profiles(home: &Path) -> [PathBuf; 2] {
        [
            home.join(".mozilla/firefox/abc123.default-release"),
            home.join("snap/firefox/common/.mozilla/firefox/xyz789.default"),
        ]
    }

    /// Every NSS database `dailies trust` changes in `home`: the shared one Chrome and
    /// Chromium use, then each Firefox profile's.
    fn databases(home: &Path) -> Vec<PathBuf> {
        let mut databases = vec![home.join(".pki/nssdb")];
        databases.extend(profiles(home));
        databases
    }

    /// A stand-in for the NSS tools' `certutil`, put first on the host's `PATH` so no test
    /// touches a real NSS database. It records each call, and keeps the certificates it is
    /// given in the database's `held` folder, as a real database would. Deleting by name
    /// deletes the oldest, as real `certutil` may when two certificates share a name.
    struct FakeCertutil {
        bin: PathBuf,
        calls: PathBuf,
    }

    impl FakeCertutil {
        fn new(sandbox: &Sandbox) -> Self {
            let dir = sandbox.path().join("fake-certutil");
            let bin = dir.join("bin");
            fs::create_dir_all(&bin).unwrap();
            let calls = dir.join("calls.log");
            let script = bin.join("certutil");
            fs::write(
                &script,
                format!(
                    "#!/bin/sh\n\
                     echo \"$*\" >> '{calls}'\n\
                     action=$1\n\
                     while [ $# -gt 0 ]; do\n\
                       case \"$1\" in\n\
                         -d) database=${{2#sql:}}; shift ;;\n\
                         -i) certificate=$2; shift ;;\n\
                       esac\n\
                       shift\n\
                     done\n\
                     held=\"$database/held\"\n\
                     oldest=$(ls \"$held\" 2>/dev/null | head -n 1)\n\
                     case \"$action\" in\n\
                       -N) mkdir -p \"$database\" && : > \"$database/cert9.db\" ;;\n\
                       -L) [ -n \"$oldest\" ] || {{ echo 'certutil: Could not find cert' >&2; exit 255; }}\n\
                           cat \"$held\"/* ;;\n\
                       -A) mkdir -p \"$held\" && cp \"$certificate\" \"$held/$(ls \"$held\" | wc -l).pem\" ;;\n\
                       -D) [ -n \"$oldest\" ] || exit 255; rm \"$held/$oldest\" ;;\n\
                       *) echo \"unexpected: certutil $action\" >&2; exit 64 ;;\n\
                     esac\n",
                    calls = calls.display(),
                ),
            )
            .unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
            Self { bin, calls }
        }

        /// `dailies serve` with this `certutil` first on its `PATH` and `home` as its home.
        fn serve(&self, sandbox: &Sandbox, home: &Path) -> Serve {
            let path = std::env::var("PATH").unwrap_or_default();
            sandbox.serve_with(|command| {
                command
                    .env("PATH", format!("{}:{path}", self.bin.display()))
                    .env("HOME", home);
            })
        }

        /// The calls whose first argument is `action`, each as its arguments joined by
        /// spaces.
        fn calls_to(&self, action: &str) -> Vec<String> {
            fs::read_to_string(&self.calls)
                .unwrap_or_default()
                .lines()
                .filter(|call| call.split(' ').next() == Some(action))
                .map(str::to_owned)
                .collect()
        }
    }

    /// The host's `PATH` without the folders that have a `certutil`.
    fn path_without_certutil() -> String {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let folders: Vec<PathBuf> = std::env::split_paths(&path)
            .filter(|folder| !folder.join("certutil").exists())
            .collect();
        std::env::join_paths(folders)
            .unwrap()
            .into_string()
            .unwrap()
    }

    #[test]
    fn trust_adds_the_certificate_authority_to_the_users_nss_databases_once() {
        let sandbox = Sandbox::new();
        let home = user_home(&sandbox);
        let certutil = FakeCertutil::new(&sandbox);
        let _serve = certutil.serve(&sandbox, &home);

        let first = sandbox.dailies(&["trust"]);
        let second = sandbox.dailies(&["trust"]);

        assert_success(&first);
        assert_success(&second);
        let ca = sandbox.ca_certificate();
        let printed = stdout(&first);
        assert!(printed.contains("Trusted"), "{printed}");
        for database in databases(&home) {
            assert!(printed.contains(database.to_str().unwrap()), "{printed}");
        }
        assert!(
            printed.contains(&format!(
                "sudo cp {} /usr/local/share/ca-certificates/dailies.crt && sudo \
                 update-ca-certificates",
                ca.display()
            )),
            "{printed}"
        );
        assert!(
            stdout(&second).contains("already trusted"),
            "{}",
            stdout(&second)
        );
        assert_eq!(
            certutil.calls_to("-A"),
            databases(&home)
                .iter()
                .map(|database| format!(
                    "-A -d sql:{} -t C,, -n {NICKNAME} -i {}",
                    database.display(),
                    ca.display()
                ))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn trust_remove_deletes_the_certificate_authority_from_each_nss_database() {
        let sandbox = Sandbox::new();
        let home = user_home(&sandbox);
        let certutil = FakeCertutil::new(&sandbox);
        let _serve = certutil.serve(&sandbox, &home);
        assert_success(&sandbox.dailies(&["trust"]));

        let removed = sandbox.dailies(&["trust", "--remove"]);
        let again = sandbox.dailies(&["trust", "--remove"]);

        assert_success(&removed);
        assert_success(&again);
        assert!(stdout(&removed).contains("Removed"), "{}", stdout(&removed));
        assert!(
            stdout(&again).contains("nothing to remove"),
            "{}",
            stdout(&again)
        );
        assert_eq!(
            certutil.calls_to("-D"),
            databases(&home)
                .iter()
                .map(|database| format!("-D -d sql:{} -n {NICKNAME}", database.display()))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn trust_remove_deletes_the_certificate_authority_when_an_older_one_has_its_name() {
        let sandbox = Sandbox::new();
        let home = user_home(&sandbox);
        let [profile, _] = profiles(&home);
        // A Dailies CA from a `DAILIES_HOME` that was since reset, trusted first.
        let held = profile.join("held");
        fs::create_dir_all(&held).unwrap();
        fs::write(
            held.join("0-older.pem"),
            "-----BEGIN CERTIFICATE-----\nb2xkZXI=\n-----END CERTIFICATE-----\n",
        )
        .unwrap();
        let certutil = FakeCertutil::new(&sandbox);
        let _serve = certutil.serve(&sandbox, &home);
        assert_success(&sandbox.dailies(&["trust"]));

        let removed = sandbox.dailies(&["trust", "--remove"]);
        let again = sandbox.dailies(&["trust", "--remove"]);

        assert_success(&removed);
        assert!(stdout(&removed).contains("Removed"), "{}", stdout(&removed));
        assert!(
            stdout(&again).contains("nothing to remove"),
            "{}",
            stdout(&again)
        );
    }

    #[test]
    fn trust_without_certutil_names_its_package_and_changes_nothing() {
        let sandbox = Sandbox::new();
        let home = user_home(&sandbox);
        let _serve = sandbox.serve_with(|command| {
            command
                .env("PATH", path_without_certutil())
                .env("HOME", &home);
        });

        let refused = sandbox.dailies(&["trust"]);

        assert!(!refused.status.success(), "{}", stdout(&refused));
        assert!(
            stderr(&refused).contains("libnss3-tools"),
            "{}",
            stderr(&refused)
        );
        assert!(!home.join(".pki").exists());
        for profile in profiles(&home) {
            assert_eq!(fs::read_dir(profile).unwrap().count(), 1);
        }
    }
}
