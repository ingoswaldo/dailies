//! Create a single session (SE-1, SE-5): an agent working in the project's main checkout,
//! on its current branch. Dailies creates nothing for it: no branch, worktree, database or
//! route, no hooks run and no files are copied, and `.dailies.toml` isn't read. It only
//! reads which branch the main checkout is on, then starts the agent there at once.

use std::collections::HashSet;

use dailies_domain::agent::AgentKey;
use dailies_domain::naming::{ProjectName, SessionRef, SessionSlug};
use dailies_domain::policies::conflict::active_single_sessions;
use tracing::{info, warn};

use crate::api::{ApiError, ErrorKind};
use crate::app::Core;
use crate::git;
use crate::store::{NewSingleSession, ProjectRow, SessionEntry, SingleRow};
use crate::workflows::{agent, changes};

/// Creates a single session of the project `project_name` names, whose agent `key` names
/// starts with `first_prompt`. Refused while another single session of the project is
/// active, unless `acknowledge_active`.
pub(crate) async fn run(
    core: &Core,
    project_name: &ProjectName,
    key: &AgentKey,
    first_prompt: Option<String>,
    acknowledge_active: bool,
) -> Result<SingleRow, ApiError> {
    let _workflow = core.begin_workflow().await?;

    let lookup = project_name.clone();
    let (project, sessions) = core
        .store
        .run(move |store| Ok((store.project_by_name(&lookup)?, store.sessions()?)))
        .await?;
    let project = project
        .ok_or_else(|| ApiError::not_found(format!("there is no project {project_name}")))?;
    check_main_checkout(core, &project).await?;
    let definition = agent::definition(core, key)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("there is no agent {key}")))?;
    agent::find_command(core, &definition).await?;
    let active = active_single_sessions(project_name, &sessions);
    if !active.is_empty() && !acknowledge_active {
        let listed: Vec<String> = active
            .iter()
            .map(|entry| entry.reference().to_string())
            .collect();
        return Err(ApiError::new(
            ErrorKind::SingleSessionActive,
            format!(
                "{project_name} already has an active single session in its main checkout: \
                 {}; another one would work in the same main checkout, so acknowledge it to \
                 start one anyway",
                listed.join(", ")
            ),
        ));
    }

    let branch = main_checkout_branch(core, &project).await?;
    let session_name = format!("{} on {branch}", definition.name);
    let taken: HashSet<String> = sessions
        .iter()
        .map(SessionEntry::reference)
        .filter(|reference| reference.project == *project_name)
        .map(|reference| reference.slug.to_string())
        .collect();
    let slug = SessionSlug::for_name(&session_name, |slug| taken.contains(slug));
    let row = {
        let (project, slug, session_name, branch, key) = (
            project.clone(),
            slug.clone(),
            session_name.clone(),
            branch.clone(),
            key.clone(),
        );
        core.store
            .run(move |store| {
                store.insert_single_session(&NewSingleSession {
                    project: &project,
                    slug: &slug,
                    name: &session_name,
                    branch: &branch,
                    agent: &key,
                    first_prompt: first_prompt.as_deref(),
                })
            })
            .await?
    };
    let reference = row.reference();
    // Announced only once its agent started: a session whose agent can't start is removed
    // again, so it was never there for anyone to see.
    if let Err(error) =
        agent::launch_single(core, &reference, &row, agent::Start::CurrentConversation).await
    {
        forget(core, &row, &reference).await;
        return Err(error);
    }
    core.publish_single_created(row.id, &reference);
    changes::start_watching(core, changes::Checkout::of_single(&row)).await;
    info!(session = %reference, "created a single session");
    Ok(row)
}

/// Refuses a main checkout whose folder is missing or that is no longer the top of a git
/// work tree.
async fn check_main_checkout(core: &Core, project: &ProjectRow) -> Result<(), ApiError> {
    let path = &project.path;
    let name = &project.name;
    if !tokio::fs::try_exists(path).await.unwrap_or(true) {
        return Err(ApiError::invalid(format!(
            "the main checkout of {name}, {}, is missing",
            path.display()
        )));
    }
    let is_work_tree = git::toplevel(&core.host_env, path)
        .await
        .is_ok_and(|top| top == *path);
    if !is_work_tree {
        return Err(ApiError::invalid(format!(
            "the main checkout of {name}, {}, is no longer a git work tree",
            path.display()
        )));
    }
    Ok(())
}

/// The branch the main checkout is on, or its short commit on a detached `HEAD`.
pub(crate) async fn main_checkout_branch(
    core: &Core,
    project: &ProjectRow,
) -> Result<String, ApiError> {
    let failed = |error: git::GitError| {
        ApiError::failed(
            format!(
                "could not read which branch the main checkout of {} is on",
                project.name
            ),
            &error,
        )
    };
    match git::current_branch(&core.host_env, &project.path)
        .await
        .map_err(failed)?
    {
        Some(branch) => Ok(branch),
        None => git::short_head(&core.host_env, &project.path)
            .await
            .map_err(failed),
    }
}

/// Removes the single session `row`, whose agent didn't start, so nothing is left of it.
async fn forget(core: &Core, row: &SingleRow, reference: &SessionRef) {
    let id = row.id;
    if let Err(error) = core.store.run(move |store| store.delete_session(id)).await {
        warn!(
            session = %reference,
            error = %ApiError::from(error),
            "could not remove a single session whose agent didn't start"
        );
    }
}
