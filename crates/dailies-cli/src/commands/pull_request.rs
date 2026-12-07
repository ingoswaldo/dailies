//! `dailies pr <session>` (RV-5): a worktree session's pull request, read from the code
//! host of its branch's remote, or a new one.

use dailies_core::api::NewPullRequest;
use dailies_core::view_models::{
    LandingModeView, PullRequestStateView, PullRequestStatusView, PullRequestView,
};

use crate::output;

/// Prints the pull request of the session `reference` names, as its code host says now.
pub(crate) fn show(reference: &str) -> anyhow::Result<()> {
    let status = super::client()?.pull_request(reference)?;
    if status.landing == LandingModeView::Merge {
        output::line(&format!(
            "{reference}'s project lands sessions by merging on Keep, so Dailies doesn't look \
             for pull requests: set landing = \"pull-request\" in its .dailies.toml to land \
             them through pull requests"
        ))?;
        return Ok(());
    }
    let host = status.code_host.as_deref().unwrap_or("the code host");
    if let Some(pull_request) = &status.pull_request {
        output::line(&format!(
            "{} on {host}: {}",
            label(pull_request),
            pull_request.url
        ))?;
    }
    if let Some(problem) = &status.problem {
        output::line(problem)?;
    }
    if let Some(proposal) = &status.proposal {
        if status.pull_request.is_none() {
            output::line(&format!("{reference} has no pull request on {host} yet."))?;
        }
        match &proposal.refused {
            Some(refused) => output::line(&format!("Dailies can't create one: {refused}"))?,
            None => {
                output::line(&format!(
                    "`dailies pr {reference} --create` pushes its branch and opens one \
                     against {}, titled: {}",
                    proposal.base_branch, proposal.title
                ))?;
            }
        }
    }
    Ok(())
}

/// Creates the pull request of the session `reference` names as `new` says.
pub(crate) fn create(reference: &str, new: &NewPullRequest) -> anyhow::Result<()> {
    let status: PullRequestStatusView = super::client()?.create_pull_request(reference, new)?;
    let host = status.code_host.as_deref().unwrap_or("the code host");
    let said = match &status.pull_request {
        Some(pull_request) => format!(
            "Created {} on {host}: {}",
            label(pull_request),
            pull_request.url
        ),
        None => format!(
            "Created the pull request of {reference}, but {host} doesn't list it yet: `dailies \
             pr {reference}` looks again"
        ),
    };
    output::line(&said)?;
    Ok(())
}

/// `#12 · open`, as the session header shows it.
fn label(pull_request: &PullRequestView) -> String {
    let state = match pull_request.state {
        PullRequestStateView::Open => "open",
        PullRequestStateView::Draft => "draft",
        PullRequestStateView::Merged => "merged",
        PullRequestStateView::Closed => "closed",
    };
    format!("#{} · {state}", pull_request.number)
}
