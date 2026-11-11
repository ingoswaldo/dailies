//! The overview: everything the sidebar and Home show (architecture §4.10), read in one
//! call. Only reads, so it runs beside workflows.

use std::collections::HashMap;
use std::path::Path;

use dailies_domain::session::SessionMode;
use tracing::debug;

use super::{ApiError, Core};
use crate::config;
use crate::git::{self, GitError};
use crate::store::{ProjectRow, SessionRecord};
use crate::view_models::{
    AgentStateView, MainCheckoutView, NeedsInputView, OverviewView, ProjectOverviewView,
    RowStateView, SessionRowView, SessionView, StateSourceView,
};

/// What a session row says when the session has no agent.
const NO_AGENT: &str = "No agent";

impl Core {
    /// Every project, in the order added, with its stack preset, its main checkout (whose
    /// branch is read from git each time) and its sessions, oldest first, each with its row
    /// state; and every session whose agent needs input, oldest first. A main checkout git
    /// can't read shows a problem instead of a branch, and never fails the overview.
    pub async fn overview(&self) -> Result<OverviewView, ApiError> {
        let (projects, mut records) = self
            .store
            .run(|store| Ok((store.projects()?, store.session_records()?)))
            .await?;
        records.sort_by_key(|record| record.row.id);
        let views: Vec<(SessionRecord, SessionView)> = records
            .into_iter()
            .map(|record| {
                let view = self.view(&record);
                (record, view)
            })
            .collect();

        let mut overviews = Vec::with_capacity(projects.len());
        for project in &projects {
            let sessions = views
                .iter()
                .filter(|(record, _)| record.row.project.id == project.id)
                .map(|(_, view)| session_row(view))
                .collect();
            overviews.push(ProjectOverviewView {
                name: project.name.to_string(),
                preset: preset(&project.path).await,
                main_checkout: self.main_checkout(project).await,
                sessions,
            });
        }

        let by_id: HashMap<_, _> = views
            .iter()
            .map(|(record, view)| (record.row.id, view))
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

/// The name of the stack preset the main checkout at `path` names, if its config can be
/// read and names one.
async fn preset(path: &Path) -> Option<String> {
    let config = config::load(path, path).await.ok()?;
    config.stack.map(|stack| stack.value.to_string())
}

fn session_row(view: &SessionView) -> SessionRowView {
    let agent = view.agent.as_ref();
    SessionRowView {
        session: view.reference(),
        name: view.branch.clone(),
        mode: SessionMode::Worktree.as_str().to_owned(),
        agent: agent.map_or_else(|| NO_AGENT.to_owned(), |agent| agent.name.clone()),
        url: view.url.clone(),
        state: RowStateView::of(view.status, agent.and_then(|agent| agent.state.as_ref())),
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
        name: view.branch.clone(),
        agent: agent.name.clone(),
        guess,
        message: format!(
            "{} / {} — {} {needs}",
            view.project, view.branch, agent.name
        ),
    })
}
