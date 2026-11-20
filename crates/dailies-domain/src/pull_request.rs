//! Pull requests (RV-5, RV-9, ADR-0013): a project's landing mode, where its remote lives,
//! and what a session's pull request says.

use serde::Deserialize;

/// How a project's worktree sessions reach their base branch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LandingMode {
    /// Dailies merges the session branch on Keep (RV-6).
    #[default]
    Merge,
    /// The session branch is merged on the code host, and Keep merges nothing (RV-9).
    PullRequest,
}

impl LandingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::PullRequest => "pull-request",
        }
    }
}

/// Where a remote lives: the code host's name and the repository's path on it, from the
/// remote's URL, such as `github.com` and `acme/shop` for `git@github.com:acme/shop.git`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteLocation {
    pub host: String,
    /// The repository's path, without a `.git` ending or slashes around it.
    pub path: String,
}

impl RemoteLocation {
    /// Where the remote whose URL is `url` lives; `None` for a remote on this computer,
    /// which has no code host.
    pub fn parse(url: &str) -> Option<Self> {
        let (authority, path) = if let Some((scheme, rest)) = url.split_once("://") {
            if !matches!(scheme, "https" | "http" | "ssh" | "git" | "git+ssh") {
                return None;
            }
            let (authority, path) = rest.split_once('/')?;
            let host = authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host);
            // A port, after the host.
            (host.split_once(':').map_or(host, |(host, _)| host), path)
        } else {
            // scp-like `[user@]host:path`; a path with a slash before any colon is local,
            // and a one-letter host is a drive letter.
            let (authority, path) = url.split_once(':')?;
            if authority.contains('/') || authority.len() < 2 {
                return None;
            }
            (authority, path)
        };
        let host = authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host);
        let path = path.trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path).trim_matches('/');
        if host.is_empty() || path.is_empty() {
            return None;
        }
        Some(Self {
            host: host.to_owned(),
            path: path.to_owned(),
        })
    }
}

/// The state of a pull request on its code host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PullRequestState {
    Open,
    Draft,
    Merged,
    /// Closed without merging.
    Closed,
}

impl PullRequestState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Draft => "draft",
            Self::Merged => "merged",
            Self::Closed => "closed",
        }
    }

    /// Whether it is still waiting for review: open or draft.
    pub fn is_pending(self) -> bool {
        matches!(self, Self::Open | Self::Draft)
    }
}

impl std::str::FromStr for PullRequestState {
    type Err = UnknownPullRequestState;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "open" => Ok(Self::Open),
            "draft" => Ok(Self::Draft),
            "merged" => Ok(Self::Merged),
            "closed" => Ok(Self::Closed),
            _ => Err(UnknownPullRequestState(text.to_owned())),
        }
    }
}

/// Text that names no pull request state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownPullRequestState(String);

impl std::fmt::Display for UnknownPullRequestState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "there is no pull request state `{}`; the states are: open, draft, merged, closed",
            self.0
        )
    }
}

impl std::error::Error for UnknownPullRequestState {}

/// A session branch's pull request, as the code host last said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub state: PullRequestState,
    /// Its page on the code host.
    pub url: String,
}

/// The pull request of a session branch among those the code host lists for it: the one
/// still waiting for review, else a merged one, else the latest. A branch closed and opened
/// again keeps its open one, and one merged stays merged whatever was closed after.
pub fn pick(pull_requests: Vec<PullRequest>) -> Option<PullRequest> {
    pull_requests.into_iter().max_by_key(|pull_request| {
        (
            pull_request.state.is_pending(),
            pull_request.state == PullRequestState::Merged,
            pull_request.number,
        )
    })
}

/// The title Create pull request proposes: the subject of the branch's only commit, else
/// the branch's name. `messages` are the full messages of the commits, oldest first.
pub fn default_title(branch: &str, messages: &[String]) -> String {
    match messages {
        [only] => subject(only).to_owned(),
        _ => branch.to_owned(),
    }
}

/// The body Create pull request proposes: the subject of each commit, oldest first.
pub fn default_body(messages: &[String]) -> String {
    messages
        .iter()
        .map(|message| format!("- {}", subject(message)))
        .collect::<Vec<_>>()
        .join("\n")
}

fn subject(message: &str) -> &str {
    message.lines().next().unwrap_or_default().trim()
}

/// What asking the code host for a session branch's pull request found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    Found(PullRequest),
    NotFound,
    /// Neither `gh` nor `glab` is logged in to the remote's host, or the remote has no code
    /// host.
    NoCodeHost,
    /// The code host couldn't be asked; what the program said.
    Unreachable(String),
}

/// Whether Keep may go ahead in a pull-request project (RV-9), from its pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeepGate {
    /// The code host merged it.
    Merged,
    /// Dailies can't tell, so the user confirms the branch was merged; why.
    Confirm(String),
    /// Not merged; why.
    Refused(String),
}

/// Whether Keep may go ahead, given what the code host said of the session's pull request.
pub fn keep_gate(lookup: &Lookup) -> KeepGate {
    match lookup {
        Lookup::Found(pull_request) => {
            let number = pull_request.number;
            match pull_request.state {
                PullRequestState::Merged => KeepGate::Merged,
                PullRequestState::Open | PullRequestState::Draft => KeepGate::Refused(format!(
                    "#{number} isn't merged yet: Keep is enabled once it is merged on the code \
                     host"
                )),
                PullRequestState::Closed => KeepGate::Refused(format!(
                    "#{number} was closed without merging: create another pull request, or \
                     Cut the session"
                )),
            }
        }
        Lookup::NotFound => KeepGate::Refused(
            "the session's branch has no pull request yet: create one, and Keep is enabled \
             once it is merged"
                .to_owned(),
        ),
        Lookup::NoCodeHost => KeepGate::Confirm(
            "neither gh nor glab is logged in to the remote's code host, so Dailies can't see \
             whether the branch was merged"
                .to_owned(),
        ),
        Lookup::Unreachable(said) => KeepGate::Confirm(format!(
            "the code host can't be reached, so Dailies can't see whether the branch was \
             merged: {said}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn location(host: &str, path: &str) -> RemoteLocation {
        RemoteLocation {
            host: host.to_owned(),
            path: path.to_owned(),
        }
    }

    #[test]
    fn an_https_remote_names_its_host_and_repository() {
        assert_eq!(
            RemoteLocation::parse("https://github.com/acme/shop.git"),
            Some(location("github.com", "acme/shop"))
        );
        assert_eq!(
            RemoteLocation::parse("https://oauth2:token@gitlab.example.com/group/sub/shop"),
            Some(location("gitlab.example.com", "group/sub/shop"))
        );
    }

    #[test]
    fn an_ssh_remote_names_its_host_and_repository_in_either_form() {
        assert_eq!(
            RemoteLocation::parse("git@github.com:acme/shop.git"),
            Some(location("github.com", "acme/shop"))
        );
        assert_eq!(
            RemoteLocation::parse("ssh://git@gitlab.example.com:2222/group/shop.git/"),
            Some(location("gitlab.example.com", "group/shop"))
        );
    }

    #[test]
    fn a_remote_on_this_computer_has_no_code_host() {
        for url in [
            "/srv/git/shop.git",
            "file:///srv/git/shop.git",
            "../shop",
            "C:/shop",
        ] {
            assert_eq!(RemoteLocation::parse(url), None, "{url}");
        }
    }

    fn pull_request(number: u64, state: PullRequestState) -> PullRequest {
        PullRequest {
            number,
            state,
            url: format!("https://github.com/acme/shop/pull/{number}"),
        }
    }

    #[test]
    fn the_sessions_pull_request_is_its_open_one_else_its_latest() {
        use PullRequestState::{Closed, Draft, Merged, Open};

        assert_eq!(
            pick(vec![pull_request(9, Closed), pull_request(4, Open)]),
            Some(pull_request(4, Open))
        );
        assert_eq!(
            pick(vec![pull_request(3, Draft), pull_request(9, Closed)]),
            Some(pull_request(3, Draft))
        );
        assert_eq!(
            pick(vec![pull_request(3, Closed), pull_request(7, Merged)]),
            Some(pull_request(7, Merged))
        );
        assert_eq!(
            pick(vec![pull_request(7, Merged), pull_request(9, Closed)]),
            Some(pull_request(7, Merged)),
            "a branch that was merged stays merged, whatever was closed after"
        );
        assert_eq!(pick(Vec::new()), None);
    }

    #[test]
    fn the_title_is_the_only_commits_subject_else_the_branch_name() {
        let one = ["Add the cart\n\nWith a total.".to_owned()];
        let two = ["Add the cart".to_owned(), "Fix the total".to_owned()];

        assert_eq!(default_title("feat-x", &one), "Add the cart");
        assert_eq!(default_title("feat-x", &two), "feat-x");
        assert_eq!(default_title("feat-x", &[]), "feat-x");
    }

    #[test]
    fn the_body_lists_each_commits_subject() {
        let two = [
            "Add the cart\n\nWith a total.".to_owned(),
            "Fix the total".to_owned(),
        ];

        assert_eq!(default_body(&two), "- Add the cart\n- Fix the total");
    }

    #[test]
    fn keep_goes_ahead_only_once_the_pull_request_is_merged() {
        use PullRequestState::{Closed, Draft, Merged, Open};

        assert_eq!(
            keep_gate(&Lookup::Found(pull_request(12, Merged))),
            KeepGate::Merged
        );
        for (state, said) in [
            (Open, "#12 isn't merged yet"),
            (Draft, "#12 isn't merged yet"),
            (Closed, "#12 was closed without merging"),
        ] {
            let KeepGate::Refused(reason) = keep_gate(&Lookup::Found(pull_request(12, state)))
            else {
                panic!("{state:?} should refuse");
            };
            assert!(reason.starts_with(said), "{reason}");
        }
        assert!(matches!(keep_gate(&Lookup::NotFound), KeepGate::Refused(_)));
    }

    #[test]
    fn without_a_code_host_to_ask_keep_asks_the_user_to_confirm_the_merge() {
        for lookup in [
            Lookup::NoCodeHost,
            Lookup::Unreachable("connection refused".to_owned()),
        ] {
            assert!(
                matches!(keep_gate(&lookup), KeepGate::Confirm(_)),
                "{lookup:?}"
            );
        }
    }
}
