//! The session shell (TN-1): which program it is and what it runs with.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use crate::terminal::TERMINAL_VARIABLES;

/// The arguments the session shell gets: it runs as a login shell, as Terminal.app's do.
pub const SHELL_ARGUMENTS: [&str; 1] = ["-l"];

/// Variables the host may hold that the session shell must not get: they belong to one
/// process (`PORT`, `SERVER_PORT`) or to one agent launch (`DAILIES_HOOK_TOKEN`).
const NOT_FOR_THE_SHELL: [&str; 3] = ["PORT", "SERVER_PORT", "DAILIES_HOOK_TOKEN"];

/// The user's shell: `shell`, the `$SHELL` the host runs with, or `/bin/zsh`, macOS's
/// default, when it is unset or empty.
pub fn shell_program(shell: Option<&OsStr>) -> PathBuf {
    shell
        .filter(|shell| !shell.is_empty())
        .map_or_else(|| PathBuf::from("/bin/zsh"), PathBuf::from)
}

/// The variables the session shell runs with: the host's `host`, without those that belong
/// to one process or another session, then an xterm's, then `session`, a worktree
/// session's `DAILIES_*` variables. A single session has none, so it passes `None`.
/// `DAILIES_HOME` stays, so `dailies` commands typed in the shell find the host.
pub fn shell_env(
    mut host: BTreeMap<OsString, OsString>,
    session: Option<BTreeMap<String, String>>,
) -> BTreeMap<OsString, OsString> {
    host.retain(|name, _| {
        let name = name.to_string_lossy();
        let is_session_variable = name.starts_with("DAILIES_") && name != "DAILIES_HOME";
        !is_session_variable && !NOT_FOR_THE_SHELL.contains(&name.as_ref())
    });
    for (name, value) in TERMINAL_VARIABLES {
        host.insert(name.into(), value.into());
    }
    for (name, value) in session.into_iter().flatten() {
        host.insert(name.into(), value.into());
    }
    host
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_is_the_users_shell_or_zsh_when_it_is_unset_or_empty() {
        assert_eq!(
            shell_program(Some(OsStr::new("/opt/homebrew/bin/fish"))),
            PathBuf::from("/opt/homebrew/bin/fish")
        );
        assert_eq!(shell_program(None), PathBuf::from("/bin/zsh"));
        assert_eq!(
            shell_program(Some(OsStr::new(""))),
            PathBuf::from("/bin/zsh")
        );
    }

    fn vars(pairs: &[(&str, &str)]) -> BTreeMap<OsString, OsString> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect()
    }

    #[test]
    fn the_shell_gets_the_hosts_variables_an_xterms_and_its_sessions_but_no_port_of_its_own() {
        let host = vars(&[
            ("PATH", "/usr/bin"),
            ("PORT", "8000"),
            ("SERVER_PORT", "8000"),
            ("TERM", "dumb"),
            ("DAILIES_HOME", "/Users/me/.dailies"),
            ("DAILIES_HOOK_TOKEN", "inherited"),
            ("DAILIES_URL", "https://other.shop.localhost:7443"),
        ]);
        let session = BTreeMap::from([
            ("DAILIES_SESSION".to_owned(), "feat-x".to_owned()),
            ("DAILIES_PORT_WEB".to_owned(), "8001".to_owned()),
        ]);

        let env = shell_env(host, Some(session));

        assert_eq!(
            env,
            vars(&[
                ("COLORTERM", "truecolor"),
                ("DAILIES_HOME", "/Users/me/.dailies"),
                ("DAILIES_PORT_WEB", "8001"),
                ("DAILIES_SESSION", "feat-x"),
                ("PATH", "/usr/bin"),
                ("TERM", "xterm-256color"),
            ])
        );
    }

    #[test]
    fn a_single_sessions_shell_gets_no_session_variables() {
        let host = vars(&[("PATH", "/usr/bin"), ("DAILIES_SESSION", "other")]);

        let env = shell_env(host, None);

        assert_eq!(
            env,
            vars(&[
                ("COLORTERM", "truecolor"),
                ("PATH", "/usr/bin"),
                ("TERM", "xterm-256color"),
            ])
        );
    }
}
