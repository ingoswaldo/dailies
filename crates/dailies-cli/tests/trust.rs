//! `dailies trust` (EN-6): on macOS the local certificate authority becomes a trusted root in
//! the login keychain, and `--remove` takes it out again; elsewhere it prints the steps to do
//! by hand.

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
                "add-trusted-cert -r trustRoot -k {} {}",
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

#[cfg(not(target_os = "macos"))]
#[test]
fn trust_prints_the_steps_to_trust_the_certificate_authority_by_hand() {
    use support::{Sandbox, assert_success, stdout};

    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();

    let trusted = sandbox.dailies(&["trust"]);
    let removed = sandbox.dailies(&["trust", "--remove"]);

    assert_success(&trusted);
    assert_success(&removed);
    let ca = sandbox.ca_certificate().display().to_string();
    for output in [&trusted, &removed] {
        let printed = stdout(output);
        assert!(printed.contains(&ca), "{printed}");
        assert!(printed.contains("certutil"), "{printed}");
    }
}
