//! The overview: everything the sidebar and Home show (architecture §4.10), read in one
//! call. Only reads, so it runs beside workflows.

use std::collections::HashMap;
use std::path::Path;

use dailies_domain::policies::conflict::SessionPlace;
use tracing::debug;

use super::{ApiError, Core};
use crate::config;
use crate::git::{self, GitError};
use crate::store::{ProjectRow, SessionEntry};
use crate::view_models::{
    AgentStateView, MainCheckoutView, NeedsInputView, OverviewView, ProjectOverviewView,
    PullRequestStateView, RowStateView, SessionRowView, SessionView, StateSourceView,
    TerminalRunView,
};
use crate::workflows::findings;

/// What a session row says when the session has no agent.
const NO_AGENT: &str = "No agent";

/// What a single session's row says after its agent's name.
const IN_MAIN_CHECKOUT: &str = "in the main checkout";

impl Core {
    /// Every project, in the order added, with its chips (stack preset, database and process
    /// source, read without running a command), its main checkout (whose
    /// branch is read from git each time) and its sessions, oldest first, each with its row
    /// state; and every session whose agent needs input, oldest first. A main checkout git
    /// can't read shows a problem instead of a branch, and never fails the overview.
    pub async fn overview(&self) -> Result<OverviewView, ApiError> {
        let (projects, mut entries) = self
            .store
            .run(|store| Ok((store.projects()?, store.sessions()?)))
            .await?;
        entries.sort_by_key(SessionEntry::id);
        let views: Vec<(SessionEntry, SessionView)> = entries
            .into_iter()
            .map(|entry| {
                let view = self.entry_view(&entry);
                (entry, view)
            })
            .collect();

        let mut overviews = Vec::with_capacity(projects.len());
        for project in &projects {
            let sessions = views
                .iter()
                .filter(|(entry, _)| entry.project() == &project.name)
                .map(|(_, view)| session_row(view))
                .collect();
            let chips = chips(&project.path).await;
            overviews.push(ProjectOverviewView {
                name: project.name.to_string(),
                preset: chips.preset,
                database: chips.database,
                process_source: chips.process_source,
                main_checkout: self.main_checkout(project).await,
                sessions,
            });
        }

        let by_id: HashMap<_, _> = views
            .iter()
            .map(|(entry, view)| (entry.id(), view))
            .collect();
        let needing_input = self
            .agent_states
            .needing_input()
            .into_iter()
            .filter_map(|id| by_id.get(&id).copied())
            .filter_map(needs_input)
            .collect();
        Ok(OverviewView {
            projects: overviews,
            needing_input,
        })
    }

    async fn main_checkout(&self, project: &ProjectRow) -> MainCheckoutView {
        let (branch, problem) = match self.head(&project.path).await {
            Ok(branch) => (Some(branch), None),
            Err(problem) => (None, Some(problem)),
        };
        let url = project.main_checkout_url.as_ref();
        let label = url
            .map(|url| url.host().to_owned())
            .or_else(|| branch.clone())
            .or_else(|| problem.clone())
            .unwrap_or_default();
        MainCheckoutView {
            path: project.path.clone(),
            branch,
            problem,
            url: url.map(ToString::to_string),
            label,
        }
    }

    /// The branch the main checkout at `path` has checked out, or its short commit on a
    /// detached `HEAD`; or a short problem when git can't say.
    async fn head(&self, path: &Path) -> Result<String, String> {
        if !tokio::fs::try_exists(path).await.unwrap_or(true) {
            return Err("its folder is missing".to_owned());
        }
        let head = match git::current_branch(&self.host_env, path).await {
            Ok(Some(branch)) => Ok(branch),
            Ok(None) => git::short_head(&self.host_env, path).await,
            Err(error) => Err(error),
        };
        head.map_err(|error| {
            debug!(path = %path.display(), %error, "could not read a main checkout's branch");
            match error {
                GitError::Spawn(_) => "git couldn't run".to_owned(),
                GitError::Failed { .. } => "git can't read it".to_owned(),
            }
        })
    }
}

/// What a project card shows beside the project's name, each `None` when it can't be read.
#[derive(Debug, Default)]
struct Chips {
    preset: Option<String>,
    database: Option<String>,
    process_source: Option<String>,
}

/// The chips of the project whose main checkout is at `path`, from its effective config
/// and its env file.
async fn chips(path: &Path) -> Chips {
    let config = match config::load(path, path).await {
        Ok(config) => config,
        Err(error) => {
            debug!(path = %path.display(), %error, "no chips: could not read the config");
            return Chips::default();
        }
    };
    Chips {
        preset: config.stack.as_ref().map(|stack| stack.value.to_string()),
        database: findings::database(&config, path)
            .await
            .map(|database| database.label),
        process_source: findings::process_source(&config),
    }
}

fn session_row(view: &SessionView) -> SessionRowView {
    let agent = view.agent.as_ref();
    let agent_name = agent.map_or_else(|| NO_AGENT.to_owned(), |agent| agent.name.clone());
    let agent_state = agent.and_then(|agent| agent.state.as_ref());
    // Only a worktree session has a status; a single session always has an agent.
    let (detail, state) = match view.status {
        Some(status) => (agent_name.clone(), RowStateView::of(status, agent_state)),
        None => (
            format!("{agent_name} · {IN_MAIN_CHECKOUT}"),
            RowStateView::single(
                agent.map_or(&TerminalRunView::NotStarted, |agent| &agent.run),
                agent_state,
            ),
        ),
    };
    SessionRowView {
        session: view.reference(),
        name: view.name.clone(),
        mode: view.mode.as_str().to_owned(),
        agent: agent_name,
        detail,
        url: view.url.clone(),
        state,
        is_pull_request_merged: view
            .pull_request
            .as_ref()
            .is_some_and(|pull_request| pull_request.state == PullRequestStateView::Merged),
    }
}

/// The entry of the needs-input list for `view`, if its agent still needs input.
fn needs_input(view: &SessionView) -> Option<NeedsInputView> {
    let agent = view.agent.as_ref()?;
    let state = agent.state.as_ref()?;
    if state.state != AgentStateView::NeedsInput {
        return None;
    }
    let guess = state.source == StateSourceView::Guess;
    let needs = if guess {
        "may need your input"
    } else {
        "needs your input"
    };
    Some(NeedsInputView {
        session: view.reference(),
        project: view.project.clone(),
        name: view.name.clone(),
        agent: agent.name.clone(),
        guess,
        message: format!("{} / {} — {} {needs}", view.project, view.name, agent.name),
    })
}
