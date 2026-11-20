//! The code host (RV-5): GitHub through `gh` and GitLab through `glab`, on their own sites
//! or self-hosted, whichever is logged in to the host of a branch's remote. Dailies only
//! reads and creates pull requests here; it never merges, closes or edits one.

use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use dailies_domain::pull_request::{PullRequest, PullRequestState, RemoteLocation};
use serde::Deserialize;
use tracing::debug;

use crate::host::env::HostEnv;

/// How long Dailies waits for `gh` or `glab` before it takes the code host as unreachable.
const TIMEOUT: Duration = Duration::from_secs(60);

/// The program Dailies asks a code host with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Program {
    Gh,
    Glab,
}

impl Program {
    fn name(self) -> &'static str {
        match self {
            Self::Gh => "gh",
            Self::Glab => "glab",
        }
    }
}

/// A remote's code host, with the program logged in to it.
#[derive(Debug, Clone)]
pub(crate) struct CodeHost {
    program: Program,
    location: RemoteLocation,
}

/// What a new pull request says.
#[derive(Debug)]
pub(crate) struct Creation<'a> {
    /// The branch on the remote it merges.
    pub(crate) head: &'a str,
    /// The branch it merges into.
    pub(crate) base: &'a str,
    pub(crate) title: &'a str,
    pub(crate) body: &'a str,
    pub(crate) draft: bool,
}

impl CodeHost {
    /// The code host of the remote at `location`: `gh`'s when it is logged in to its host,
    /// else `glab`'s; `None` when neither is, or isn't installed.
    pub(crate) async fn find(host_env: &HostEnv, location: RemoteLocation) -> Option<Self> {
        for program in [Program::Gh, Program::Glab] {
            let args = ["auth", "status", "--hostname", location.host.as_str()];
            match run(host_env, program, &location, Path::new("."), &args).await {
                Ok(_) => return Some(Self { program, location }),
                Err(error) => {
                    debug!(program = program.name(), host = %location.host, error = %error, "not logged in to the code host");
                }
            }
        }
        None
    }

    /// `GitHub` or `GitLab`.
    pub(crate) fn name(&self) -> &'static str {
        match self.program {
            Program::Gh => "GitHub",
            Program::Glab => "GitLab",
        }
    }

    /// The pull requests whose head is `branch` on the remote, in any state.
    pub(crate) async fn pull_requests(
        &self,
        host_env: &HostEnv,
        repo: &Path,
        branch: &str,
    ) -> Result<Vec<PullRequest>, CodeHostError> {
        let repository = self.repository();
        let listed = match self.program {
            Program::Gh => {
                let args = [
                    "pr",
                    "list",
                    "--repo",
                    repository.as_str(),
                    "--head",
                    branch,
                    "--state",
                    "all",
                    "--json",
                    "number,state,isDraft,url",
                ];
                self.run(host_env, repo, &args).await?
            }
            Program::Glab => {
                let args = [
                    "mr",
                    "list",
                    "--repo",
                    repository.as_str(),
                    "--source-branch",
                    branch,
                    "--all",
                    "--output",
                    "json",
                ];
                self.run(host_env, repo, &args).await?
            }
        };
        let unexpected = |error: serde_json::Error| {
            CodeHostError::Unexpected(format!(
                "{} listed pull requests Dailies can't read: {error}",
                self.program.name()
            ))
        };
        match self.program {
            Program::Gh => serde_json::from_str::<Vec<GhPullRequest>>(&listed)
                .map_err(unexpected)?
                .into_iter()
                .map(GhPullRequest::parse)
                .collect(),
            Program::Glab => serde_json::from_str::<Vec<GlabMergeRequest>>(&listed)
                .map_err(unexpected)?
                .into_iter()
                .map(GlabMergeRequest::parse)
                .collect(),
        }
    }

    /// Opens a pull request as `creation` says.
    pub(crate) async fn create(
        &self,
        host_env: &HostEnv,
        repo: &Path,
        creation: &Creation<'_>,
    ) -> Result<(), CodeHostError> {
        let repository = self.repository();
        let mut args = match self.program {
            Program::Gh => vec![
                "pr",
                "create",
                "--repo",
                repository.as_str(),
                "--base",
                creation.base,
                "--head",
                creation.head,
                "--title",
                creation.title,
                "--body",
                creation.body,
            ],
            Program::Glab => vec![
                "mr",
                "create",
                "--repo",
                repository.as_str(),
                "--source-branch",
                creation.head,
                "--target-branch",
                creation.base,
                "--title",
                creation.title,
                "--description",
                creation.body,
            ],
        };
        if creation.draft {
            args.push("--draft");
        }
        if self.program == Program::Glab {
            // Without it, glab asks before creating.
            args.push("--yes");
        }
        self.run(host_env, repo, &args).await.map(drop)
    }

    /// The repository as the program's `--repo` takes it: `gh`'s `HOST/OWNER/REPO`, or a
    /// URL for `glab`, whose group paths can be nested.
    fn repository(&self) -> String {
        let RemoteLocation { host, path } = &self.location;
        match self.program {
            Program::Gh => format!("{host}/{path}"),
            Program::Glab => format!("https://{host}/{path}"),
        }
    }

    async fn run(
        &self,
        host_env: &HostEnv,
        repo: &Path,
        args: &[&str],
    ) -> Result<String, CodeHostError> {
        run(host_env, self.program, &self.location, repo, args).await
    }
}

/// Runs `program` with `args` in `repo`, never prompting, and returns its standard output.
async fn run(
    host_env: &HostEnv,
    program: Program,
    location: &RemoteLocation,
    repo: &Path,
    args: &[&str],
) -> Result<String, CodeHostError> {
    debug!(program = program.name(), args = %args.join(" "), "asking the code host");
    let mut command = host_env.command(program.name());
    command
        .args(args.iter().map(OsStr::new))
        .current_dir(repo)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_PROMPT", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    if program == Program::Glab {
        command.env("GITLAB_HOST", &location.host);
    }
    let output = tokio::time::timeout(TIMEOUT, command.output())
        .await
        .map_err(|_| {
            CodeHostError::Failed(format!(
                "{} didn't answer within {} seconds",
                program.name(),
                TIMEOUT.as_secs()
            ))
        })?
        .map_err(|source| CodeHostError::Spawn {
            program: program.name(),
            source,
        })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(CodeHostError::Failed(if stderr.is_empty() {
        format!("{} failed: {}", program.name(), output.status)
    } else {
        stderr
    }))
}

/// A pull request as `gh pr list --json number,state,isDraft,url` lists it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhPullRequest {
    number: u64,
    state: String,
    is_draft: bool,
    url: String,
}

impl GhPullRequest {
    fn parse(self) -> Result<PullRequest, CodeHostError> {
        let state = match (self.state.as_str(), self.is_draft) {
            ("OPEN", true) => PullRequestState::Draft,
            ("OPEN", false) => PullRequestState::Open,
            ("MERGED", _) => PullRequestState::Merged,
            ("CLOSED", _) => PullRequestState::Closed,
            (other, _) => {
                return Err(CodeHostError::Unexpected(format!(
                    "gh listed #{} in a state Dailies doesn't know: {other}",
                    self.number
                )));
            }
        };
        Ok(PullRequest {
            number: self.number,
            state,
            url: self.url,
        })
    }
}

/// A merge request as `glab mr list --output json` lists it.
#[derive(Debug, Deserialize)]
struct GlabMergeRequest {
    iid: u64,
    state: String,
    #[serde(default)]
    draft: bool,
    web_url: String,
}

impl GlabMergeRequest {
    fn parse(self) -> Result<PullRequest, CodeHostError> {
        let state = match (self.state.as_str(), self.draft) {
            ("opened", true) => PullRequestState::Draft,
            ("opened", false) => PullRequestState::Open,
            ("merged", _) => PullRequestState::Merged,
            // A locked merge request is closed to changes, and can't be merged.
            ("closed" | "locked", _) => PullRequestState::Closed,
            (other, _) => {
                return Err(CodeHostError::Unexpected(format!(
                    "glab listed !{} in a state Dailies doesn't know: {other}",
                    self.iid
                )));
            }
        };
        Ok(PullRequest {
            number: self.iid,
            state,
            url: self.web_url,
        })
    }
}

/// Why the code host couldn't be asked.
#[derive(Debug, thiserror::Error)]
pub(crate) enum CodeHostError {
    #[error("could not run {program}")]
    Spawn {
        program: &'static str,
        #[source]
        source: io::Error,
    },
    /// What the program said, such as a network error.
    #[error("{0}")]
    Failed(String),
    #[error("{0}")]
    Unexpected(String),
}
