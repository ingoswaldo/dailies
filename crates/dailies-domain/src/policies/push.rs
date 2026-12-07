//! Where pushing a session's branch goes (RV-8): the remote Dailies pushes to, or why it
//! won't push.

use std::error::Error;
use std::fmt;

/// The remote a push goes to when a repository has several and the branch's upstream names
/// none of them.
pub const ORIGIN: &str = "origin";

/// The remote pushing a branch goes to: its upstream's remote, when `upstream` names one of
/// `remotes`; else the only remote; else `origin`. Refused with no remote, or several and
/// none named `origin`. An upstream that isn't one of `remotes`, such as `.` for a local
/// branch, counts as none.
pub fn push_remote<'a>(
    upstream: Option<&'a str>,
    remotes: &'a [String],
) -> Result<&'a str, RemoteRefused> {
    if let Some(upstream) = upstream.filter(|upstream| remotes.iter().any(|r| r == upstream)) {
        return Ok(upstream);
    }
    match remotes {
        [] => Err(RemoteRefused::NoRemote),
        [only] => Ok(only),
        several => several
            .iter()
            .find(|remote| *remote == ORIGIN)
            .map(String::as_str)
            .ok_or_else(|| RemoteRefused::NoOrigin(several.to_vec())),
    }
}

/// Why Dailies won't push a branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteRefused {
    /// The repository has no remote.
    NoRemote,
    /// It has several, none named `origin`, and the branch's upstream names none of them.
    NoOrigin(Vec<String>),
}

impl fmt::Display for RemoteRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRemote => write!(
                f,
                "the repository has no remote to push to: add one with `git remote add`"
            ),
            Self::NoOrigin(remotes) => write!(
                f,
                "the repository has several remotes ({}) and none is named {ORIGIN}, so \
                 Dailies doesn't know which to push to: set the branch's upstream with \
                 `git push -u <remote> <branch>`",
                remotes.join(", ")
            ),
        }
    }
}

impl Error for RemoteRefused {}

#[cfg(test)]
mod tests {
    use super::*;

    fn remotes(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn the_branchs_upstream_remote_wins_over_origin() {
        let remotes = remotes(&["origin", "fork"]);

        assert_eq!(push_remote(Some("fork"), &remotes), Ok("fork"));
    }

    #[test]
    fn without_an_upstream_the_only_remote_is_used_whatever_its_name() {
        let remotes = remotes(&["github"]);

        assert_eq!(push_remote(None, &remotes), Ok("github"));
    }

    #[test]
    fn among_several_remotes_origin_is_used() {
        let remotes = remotes(&["fork", "origin", "upstream"]);

        assert_eq!(push_remote(None, &remotes), Ok("origin"));
    }

    #[test]
    fn an_upstream_on_no_remote_such_as_a_local_branch_counts_as_none() {
        let remotes = remotes(&["github"]);

        assert_eq!(push_remote(Some("."), &remotes), Ok("github"));
    }

    #[test]
    fn no_remote_is_refused() {
        assert_eq!(push_remote(None, &[]), Err(RemoteRefused::NoRemote));
    }

    #[test]
    fn several_remotes_without_origin_are_refused_naming_them() {
        let remotes = remotes(&["fork", "upstream"]);

        let refused = push_remote(None, &remotes);

        assert_eq!(
            refused,
            Err(RemoteRefused::NoOrigin(vec![
                "fork".to_owned(),
                "upstream".to_owned()
            ]))
        );
        assert!(
            refused
                .unwrap_err()
                .to_string()
                .contains("several remotes (fork, upstream) and none is named origin"),
        );
    }
}
