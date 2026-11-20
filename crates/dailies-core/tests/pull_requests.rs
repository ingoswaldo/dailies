//! Pull requests (RV-5) and Keep in a `pull-request` project (RV-9, ADR-0013) through the
//! core's API, with fake `gh` and `glab` scripts first on the host's `PATH`. Each remote's
//! URL names a code host, and its push URL is a bare repository next to the test, so pushes
//! work without a network.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use dailies_core::api::{ErrorKind, KeepChoices, NewPullRequest, ProjectChoices, SessionChoices};
use dailies_core::host::{Host, HostOptions, LoginShell};
use dailies_core::view_models::{
    KeepOutcomeView, LandingModeView, PullRequestStateView, PullRequestStatusView, PullRequestView,
};
use support::{TestHost, commit_all, git, options};

const GITHUB_URL: &str = "https://github.com/acme/shop.git";
const GITLAB_URL: &str = "git@gitlab.example.com:group/shop.git";

/// A fake `gh` (GitHub) and `glab` (GitLab): each logs its arguments, one call per line, to
/// `<state>/<program>.calls`, is logged in to the host named in `<state>/<program>-host`,
/// lists the pull requests in `<state>/<program>-list.json`, and creates pull request 7.
/// With `<state>/unreachable`, everything but `auth status` fails as a network error would.
const FAKE: &str = r#"#!/bin/sh
state='STATE'
program='PROGRAM'
printf '%s\n' "$*" >> "$state/$program.calls"
if [ "$1 $2" = "auth status" ]; then
  [ -f "$state/$program-host" ] && [ "$4" = "$(cat "$state/$program-host")" ] && exit 0
  echo "not logged in to $4" >&2
  exit 1
fi
if [ -f "$state/unreachable" ]; then
  echo "error connecting to the code host: connection refused" >&2
  exit 1
fi
case "$1 $2" in
  "pr list"|"mr list") cat "$state/$program-list.json" 2>/dev/null || echo '[]' ;;
  "pr create"|"mr create")
    draft=false
    for arg in "$@"; do [ "$arg" = --draft ] && draft=true; done
    if [ "$program" = gh ]; then
      printf '[{"number":7,"state":"OPEN","isDraft":%s,"url":"https://github.com/acme/shop/pull/7"}]\n' "$draft" > "$state/gh-list.json"
      echo https://github.com/acme/shop/pull/7
    else
      printf '[{"iid":7,"state":"opened","draft":%s,"web_url":"https://gitlab.example.com/group/shop/-/merge_requests/7"}]\n' "$draft" > "$state/glab-list.json"
      echo https://gitlab.example.com/group/shop/-/merge_requests/7
    fi ;;
  *) echo "unknown command: $*" >&2; exit 2 ;;
esac
"#;

/// A host whose programs find the fake `gh` and `glab` first on their `PATH`, and the
/// folder their state is in.
struct Fixture {
    host: TestHost,
    state: PathBuf,
    worktree: PathBuf,
    repo: PathBuf,
    bare: PathBuf,
}

impl Fixture {
    /// The project `shop`, whose `.dailies.toml` sets `config`, with the remote `origin` at
    /// `url` that has `main`, and its worktree session `shop/feat-x` with one commit of its
    /// own, not pushed.
    async fn new(config: &str, url: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        let state = dir.path().join("code-host");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&state).unwrap();
        for program in ["gh", "glab"] {
            let script = FAKE
                .replace("STATE", &state.display().to_string())
                .replace("PROGRAM", program);
            write_script(&bin.join(program), &script);
        }
        let shell = dir.path().join("login-shell");
        write_script(
            &shell,
            &format!(
                "#!/bin/sh\nexport PATH='{}':\"$PATH\"\nshift\nexec /bin/sh \"$@\"\n",
                bin.display()
            ),
        );
        let host = Host::start(HostOptions {
            login_shell: Some(LoginShell::new(shell)),
            ..options(&dir.path().join("home"))
        })
        .await
        .unwrap();
        let host = TestHost { host, dir };

        let repo = host.repo("shop");
        configure(&repo);
        fs::write(repo.join(".dailies.toml"), config).unwrap();
        commit_all(&repo, "configure dailies");
        let bare = host.dir.path().join("remotes/shop.git");
        git(
            &repo,
            &["init", "--quiet", "--bare", bare.to_str().unwrap()],
        );
        git(&repo, &["remote", "add", "origin", url]);
        git(
            &repo,
            &[
                "remote",
                "set-url",
                "--push",
                "origin",
                bare.to_str().unwrap(),
            ],
        );
        git(&repo, &["push", "--quiet", "origin", "main"]);
        host.core()
            .add_project(&repo, ProjectChoices::default())
            .await
            .unwrap();
        let session = host
            .core()
            .create_session("shop", "feat-x", &SessionChoices::default())
            .await
            .unwrap();
        let worktree = session.worktree.unwrap();
        fs::write(worktree.join("cart.txt"), "cart\n").unwrap();
        commit_all(&worktree, "Add the cart");
        Self {
            host,
            state,
            worktree,
            repo,
            bare,
        }
    }

    /// A `pull-request` project on GitHub, with `gh` logged in.
    async fn github() -> Self {
        let fixture = Self::new(PULL_REQUEST, GITHUB_URL).await;
        fixture.log_in("gh", "github.com");
        fixture
    }

    fn log_in(&self, program: &str, host: &str) {
        fs::write(self.state.join(format!("{program}-host")), host).unwrap();
    }

    /// Makes the code host list `json` as the branch's pull requests.
    fn list(&self, program: &str, json: &str) {
        fs::write(self.state.join(format!("{program}-list.json")), json).unwrap();
    }

    fn unreachable(&self) {
        fs::write(self.state.join("unreachable"), "").unwrap();
    }

    /// Every call `program` got, one per line.
    fn calls(&self, program: &str) -> Vec<String> {
        fs::read_to_string(self.state.join(format!("{program}.calls")))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn core(&self) -> &dailies_core::api::Core {
        self.host.core()
    }

    async fn status(&self) -> PullRequestStatusView {
        self.core().pull_request("shop/feat-x").await.unwrap()
    }

    fn push_session(&self) {
        git(
            &self.worktree,
            &["push", "--quiet", "-u", "origin", "feat-x"],
        );
    }
}

const PULL_REQUEST: &str = "landing = \"pull-request\"\n";

fn write_script(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Gives `repo` a git identity and its own hooks folder.
fn configure(repo: &Path) {
    git(repo, &["config", "user.name", "Dailies Tests"]);
    git(repo, &["config", "user.email", "tests@dailies.invalid"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
    let hooks = repo.join(".git/hooks").display().to_string();
    git(repo, &["config", "core.hooksPath", &hooks]);
}

fn commit_of(repo: &Path, reference: &str) -> String {
    git(repo, &["rev-parse", "--verify", reference])
        .trim()
        .to_owned()
}

fn github_pull_request(number: u64, state: &str, is_draft: bool) -> String {
    format!(
        r#"[{{"number":{number},"state":"{state}","isDraft":{is_draft},"url":"https://github.com/acme/shop/pull/{number}"}}]"#
    )
}

fn pull_request(number: u64, state: PullRequestStateView) -> PullRequestView {
    PullRequestView {
        number,
        state,
        url: format!("https://github.com/acme/shop/pull/{number}"),
    }
}

#[tokio::test]
async fn a_merge_project_never_asks_a_code_host() {
    let fixture = Fixture::new("", GITHUB_URL).await;
    fixture.log_in("gh", "github.com");

    let status = fixture.status().await;
    let check = fixture.core().keep_check("shop/feat-x").await.unwrap();

    assert_eq!(status.landing, LandingModeView::Merge);
    assert_eq!(status.pull_request, None);
    assert_eq!(status.proposal, None);
    assert_eq!(check.landing, LandingModeView::Merge);
    assert!(fixture.calls("gh").is_empty(), "{:?}", fixture.calls("gh"));
}

#[tokio::test]
async fn with_no_code_host_logged_in_dailies_shows_no_pull_request_and_offers_no_create() {
    let fixture = Fixture::new(PULL_REQUEST, GITHUB_URL).await;
    fixture.log_in("glab", "gitlab.example.com");

    let status = fixture.status().await;
    let created = fixture
        .core()
        .create_pull_request("shop/feat-x", &NewPullRequest::default())
        .await;

    assert_eq!(status.landing, LandingModeView::PullRequest);
    assert_eq!(status.code_host, None);
    assert_eq!(status.pull_request, None);
    assert_eq!(status.proposal, None);
    let problem = status.problem.unwrap();
    assert!(problem.contains("github.com"), "{problem}");
    assert_eq!(created.unwrap_err().kind, ErrorKind::Conflict);
}

#[tokio::test]
async fn a_pull_request_the_agent_opened_is_shown_and_create_is_not_offered() {
    let fixture = Fixture::github().await;
    fixture.list("gh", &github_pull_request(12, "OPEN", false));

    let status = fixture.status().await;
    let session = fixture.core().session("shop/feat-x").await.unwrap();

    assert_eq!(status.code_host.as_deref(), Some("GitHub"));
    assert_eq!(
        status.pull_request,
        Some(pull_request(12, PullRequestStateView::Open))
    );
    assert_eq!(status.proposal, None);
    assert_eq!(
        session.pull_request,
        Some(pull_request(12, PullRequestStateView::Open)),
        "the session view keeps what the code host last said"
    );
    let lookup = &fixture.calls("gh")[1];
    assert!(
        lookup.starts_with("pr list --repo github.com/acme/shop --head feat-x --state all"),
        "{lookup}"
    );
}

#[tokio::test]
async fn without_a_pull_request_create_is_offered_with_the_only_commits_subject_as_its_title() {
    let fixture = Fixture::github().await;

    let status = fixture.status().await;

    assert_eq!(status.pull_request, None);
    let proposal = status.proposal.unwrap();
    assert_eq!(proposal.title, "Add the cart");
    assert_eq!(proposal.body, "- Add the cart");
    assert_eq!(proposal.base_branch, "main");
    assert_eq!(proposal.refused, None);
}

#[tokio::test]
async fn create_pushes_the_branch_then_opens_a_pull_request_against_the_base_branch() {
    let fixture = Fixture::github().await;

    let status = fixture
        .core()
        .create_pull_request(
            "shop/feat-x",
            &NewPullRequest {
                title: Some("Add the cart".to_owned()),
                body: Some("The cart.".to_owned()),
                draft: true,
            },
        )
        .await
        .unwrap();

    assert_eq!(
        commit_of(&fixture.bare, "refs/heads/feat-x"),
        commit_of(&fixture.worktree, "HEAD"),
        "the branch was pushed first"
    );
    let create = fixture
        .calls("gh")
        .into_iter()
        .find(|call| call.starts_with("pr create"))
        .unwrap();
    assert_eq!(
        create,
        "pr create --repo github.com/acme/shop --base main --head feat-x --title Add the cart \
         --body The cart. --draft"
    );
    assert_eq!(
        status.pull_request,
        Some(pull_request(7, PullRequestStateView::Draft))
    );
    assert_eq!(status.proposal, None);
}

#[tokio::test]
async fn create_on_gitlab_opens_a_merge_request_with_glab() {
    let fixture = Fixture::new(PULL_REQUEST, GITLAB_URL).await;
    fixture.log_in("gh", "github.com");
    fixture.log_in("glab", "gitlab.example.com");

    let status = fixture
        .core()
        .create_pull_request("shop/feat-x", &NewPullRequest::default())
        .await
        .unwrap();

    assert_eq!(status.code_host.as_deref(), Some("GitLab"));
    assert_eq!(
        status.pull_request,
        Some(PullRequestView {
            number: 7,
            state: PullRequestStateView::Open,
            url: "https://gitlab.example.com/group/shop/-/merge_requests/7".to_owned(),
        })
    );
    let create = fixture
        .calls("glab")
        .into_iter()
        .find(|call| call.starts_with("mr create"))
        .unwrap();
    assert_eq!(
        create,
        "mr create --repo https://gitlab.example.com/group/shop --source-branch feat-x \
         --target-branch main --title Add the cart --description - Add the cart --yes"
    );
    assert!(
        fixture
            .calls("gh")
            .iter()
            .all(|call| call.starts_with("auth"))
    );
}

#[tokio::test]
async fn create_is_refused_when_the_remote_lacks_the_base_branch() {
    let fixture = Fixture::github().await;
    git(
        &fixture.repo,
        &["push", "--quiet", "origin", "--delete", "main"],
    );

    let proposal = fixture.status().await.proposal.unwrap();
    let created = fixture
        .core()
        .create_pull_request("shop/feat-x", &NewPullRequest::default())
        .await;

    let refused = proposal.refused.unwrap();
    assert!(refused.contains("main"), "{refused}");
    let error = created.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Conflict);
    assert!(
        !fixture
            .calls("gh")
            .iter()
            .any(|call| call.starts_with("pr create")),
        "nothing was created"
    );
}

#[tokio::test]
async fn keep_is_disabled_until_the_pull_request_is_merged_and_then_merges_nothing() {
    let fixture = Fixture::github().await;
    fixture.push_session();
    fixture.list("gh", &github_pull_request(12, "OPEN", false));
    let main_before = commit_of(&fixture.repo, "refs/heads/main");

    let open = fixture.core().keep_check("shop/feat-x").await.unwrap();
    let refused = fixture
        .core()
        .keep_session("shop/feat-x", &KeepChoices::default())
        .await;
    fixture.list("gh", &github_pull_request(12, "MERGED", false));
    let merged = fixture.core().keep_check("shop/feat-x").await.unwrap();
    let kept = fixture
        .core()
        .keep_session("shop/feat-x", &KeepChoices::default())
        .await
        .unwrap();

    assert!(!open.can_keep);
    assert!(
        open.blocked
            .as_deref()
            .unwrap()
            .contains("#12 isn't merged yet"),
        "{:?}",
        open.blocked
    );
    assert_eq!(refused.unwrap_err().kind, ErrorKind::Conflict);
    assert!(merged.can_keep, "{:?}", merged.blocked);
    assert_eq!(
        merged.pull_request,
        Some(pull_request(12, PullRequestStateView::Merged))
    );
    assert_eq!(merged.confirm_merged, None);
    let KeepOutcomeView::Kept(kept) = kept else {
        panic!("{kept:?}");
    };
    assert_eq!(kept.commit, None);
    assert_eq!(
        commit_of(&fixture.repo, "refs/heads/main"),
        main_before,
        "Keep merged nothing"
    );
    assert!(!fixture.worktree.exists());
    assert!(
        !commit_of(&fixture.bare, "refs/heads/feat-x").is_empty(),
        "the remote branch is never touched"
    );
    assert!(fixture.core().session("shop/feat-x").await.is_err());
}

#[tokio::test]
async fn a_pull_request_closed_without_merging_keeps_keep_disabled_and_create_is_offered_again() {
    let fixture = Fixture::github().await;
    fixture.push_session();
    fixture.list("gh", &github_pull_request(12, "CLOSED", false));

    let status = fixture.status().await;
    let check = fixture.core().keep_check("shop/feat-x").await.unwrap();

    assert_eq!(
        status.pull_request,
        Some(pull_request(12, PullRequestStateView::Closed))
    );
    assert!(status.proposal.is_some());
    assert!(!check.can_keep);
    assert!(
        check
            .blocked
            .as_deref()
            .unwrap()
            .contains("#12 was closed without merging"),
        "{:?}",
        check.blocked
    );
}

#[tokio::test]
async fn keep_is_refused_while_the_session_has_unpushed_commits_or_uncommitted_files() {
    let fixture = Fixture::github().await;
    fixture.list("gh", &github_pull_request(12, "MERGED", false));

    let unpushed = fixture.core().keep_check("shop/feat-x").await.unwrap();
    fixture.push_session();
    fs::write(fixture.worktree.join("notes.txt"), "later\n").unwrap();
    let uncommitted = fixture.core().keep_check("shop/feat-x").await.unwrap();

    assert!(!unpushed.can_keep);
    assert!(
        unpushed.blocked.as_deref().unwrap().contains("push"),
        "{:?}",
        unpushed.blocked
    );
    assert!(!uncommitted.can_keep);
    assert!(
        uncommitted
            .blocked
            .as_deref()
            .unwrap()
            .contains("uncommitted"),
        "{:?}",
        uncommitted.blocked
    );
}

#[tokio::test]
async fn when_the_code_host_cant_be_reached_keep_asks_the_user_to_confirm_the_merge() {
    let fixture = Fixture::github().await;
    fixture.push_session();
    fixture.unreachable();

    let status = fixture.status().await;
    let check = fixture.core().keep_check("shop/feat-x").await.unwrap();
    let unconfirmed = fixture
        .core()
        .keep_session("shop/feat-x", &KeepChoices::default())
        .await;
    let confirmed = fixture
        .core()
        .keep_session(
            "shop/feat-x",
            &KeepChoices {
                merged_confirmed: true,
                ..KeepChoices::default()
            },
        )
        .await
        .unwrap();

    let problem = status.problem.unwrap();
    assert!(problem.contains("connection refused"), "{problem}");
    assert!(check.can_keep);
    assert!(check.confirm_merged.is_some());
    assert_eq!(unconfirmed.unwrap_err().kind, ErrorKind::Conflict);
    assert!(matches!(confirmed, KeepOutcomeView::Kept(_)));
}

#[tokio::test]
async fn without_gh_or_glab_logged_in_keep_asks_the_user_to_confirm_the_merge() {
    let fixture = Fixture::new(PULL_REQUEST, GITHUB_URL).await;
    fixture.push_session();

    let check = fixture.core().keep_check("shop/feat-x").await.unwrap();

    assert!(check.can_keep);
    let asked = check.confirm_merged.unwrap();
    assert!(asked.contains("gh") && asked.contains("glab"), "{asked}");
}

#[tokio::test]
async fn the_sidebar_marks_a_session_whose_pull_request_is_merged_once_dailies_has_read_it() {
    let fixture = Fixture::github().await;
    fixture.list("gh", &github_pull_request(12, "MERGED", false));

    let row = |overview: dailies_core::view_models::OverviewView| {
        overview.projects[0]
            .sessions
            .iter()
            .find(|row| row.session == "shop/feat-x")
            .cloned()
            .unwrap()
    };
    let before = row(fixture.core().overview().await.unwrap());
    fixture.status().await;
    let after = row(fixture.core().overview().await.unwrap());

    assert!(!before.is_pull_request_merged, "Dailies hadn't asked yet");
    assert!(after.is_pull_request_merged);
}

#[tokio::test]
async fn pushing_the_branch_reads_its_pull_request_again() {
    let fixture = Fixture::github().await;
    fixture.list("gh", &github_pull_request(12, "OPEN", false));

    fixture.core().push("shop/feat-x").await.unwrap();
    let session = fixture.core().session("shop/feat-x").await.unwrap();

    assert_eq!(
        session.pull_request,
        Some(pull_request(12, PullRequestStateView::Open))
    );
}
