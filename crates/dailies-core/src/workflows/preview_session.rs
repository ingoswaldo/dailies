//! Preview a worktree or single session: everything the New session dialog shows, for the
//! choices made so far. Reads only, so it runs beside other workflows and creates, stores
//! and writes nothing. A choice the user can fix is a problem in the preview, not an error.

use dailies_domain::config::FILE;
use dailies_domain::config::merge::Config;
use dailies_domain::config::placeholders::Template;
use dailies_domain::database::{Connection, DatabaseMode};
use dailies_domain::naming::{ProjectName, SessionDatabaseName, SessionSlug};
use dailies_domain::session::SessionMode;
use dailies_domain::session_url::SessionHost;

use super::create_single::main_checkout_branch;
use super::create_worktree::{SetupError, check_database_given, free_slug, no_database};
use super::database;
use super::show_config::config_failed;
use crate::api::{ApiError, ErrorKind, SessionChoices};
use crate::app::Core;
use crate::config;
use crate::env;
use crate::git;
use crate::store::ProjectRow;
use crate::view_models::{
    ActiveSingleView, AgentView, BaseBranchView, BranchCheckView, BranchOutcomeView,
    DatabasePreviewView, ResumeArgumentView, SessionPreviewView,
};
use crate::workflows::branch_config;
use crate::workflows::session_branch::{self, Checkout};

pub(crate) async fn run(
    core: &Core,
    name: &ProjectName,
    mode: Option<SessionMode>,
    branch: &str,
    choices: &SessionChoices,
) -> Result<SessionPreviewView, ApiError> {
    let project = {
        let lookup = name.clone();
        core.store
            .run(move |store| store.project_by_name(&lookup))
            .await?
            .ok_or_else(|| ApiError::not_found(format!("there is no project {name}")))?
    };
    let config = config::load(&project.path, &project.path).await;
    let default_mode = config
        .as_ref()
        .ok()
        .and_then(|config| config.default_mode.as_ref())
        .map_or(SessionMode::Worktree, |mode| mode.value);
    let (config, mut config_problem) = match config {
        Ok(config) => (Some(config), None),
        Err(error) => (None, Some(config_failed(&error).message)),
    };
    let default_base = session_branch::base_branch(core, &project, config.as_ref(), None)
        .await
        .ok();
    let base_branches = git::local_branches(&core.host_env, &project.path)
        .await
        .map_err(|error| session_branch::git_failed(&error))?
        .into_iter()
        .map(|name| BaseBranchView {
            is_default: default_base.as_ref() == Some(&name),
            name,
        })
        .collect();
    let mode = mode.unwrap_or(default_mode);
    let (base_branch, base_branch_problem) = match session_branch::base_branch(
        core,
        &project,
        config.as_ref(),
        choices.base_branch.as_deref(),
    )
    .await
    {
        Ok(base) => (Some(base), None),
        Err(error) => (None, Some(problem(error)?)),
    };
    let checked = match &base_branch {
        Some(base) if !branch.is_empty() => Some(check_branch(core, &project, branch, base).await?),
        _ => None,
    };
    let usable = checked.as_ref().and_then(|(_, usable)| usable.as_ref());
    let slug = usable.map(|(_, slug)| slug);
    let checkout = usable.map(|(checkout, _)| checkout);
    let base = base_branch.as_deref();
    let (database, database_problem) =
        database_preview(&project, config.as_ref(), choices.database.as_deref(), slug).await;
    if let Some(config) = &config {
        config_problem = setup_problem(core, &project, branch, base, checkout, config).await?;
    }
    let config_warning = config_warning(core, &project, branch, base, checkout).await?;
    let agents = core.agents().await?;
    let agent_problem = agent_problem(&agents, mode, choices);
    let is_worktree_ready = base_branch_problem.is_none()
        && config_problem.is_none()
        && slug.is_some()
        && database_problem.is_none()
        && agent_problem.is_none();
    let main_checkout_branch = main_checkout_branch(core, &project).await?;
    let active_single_sessions = core.active_single_sessions(name.as_str()).await?;
    let resumes_latest = choices
        .agent
        .as_ref()
        .and_then(|key| agents.iter().find(|agent| agent.key == *key))
        .is_some_and(|agent| matches!(agent.resume, ResumeArgumentView::Latest { .. }));
    let single_warning = single_warning(&project, &active_single_sessions, resumes_latest);
    let can_create = match mode {
        SessionMode::Worktree => is_worktree_ready,
        SessionMode::Single => agent_problem.is_none(),
    };
    Ok(SessionPreviewView {
        project: name.to_string(),
        default_mode: default_mode.into(),
        mode: mode.into(),
        base_branches,
        base_branch,
        base_branch_problem,
        branch: checked.map(|(view, _)| view),
        database,
        database_problem,
        agents,
        agent_problem,
        main_checkout: project.path.clone(),
        main_checkout_branch,
        active_single_sessions,
        single_warning,
        config_problem,
        config_warning,
        can_create,
    })
}

/// What to know before a session on `branch` runs its own `.dailies.toml`; nothing until
/// there is a usable branch and a base branch.
async fn config_warning(
    core: &Core,
    project: &ProjectRow,
    branch: &str,
    base: Option<&str>,
    checkout: Option<&Checkout>,
) -> Result<Option<String>, ApiError> {
    match (base, checkout) {
        (Some(base), Some(checkout)) => {
            branch_config::warning(core, project, branch, base, checkout).await
        }
        _ => Ok(None),
    }
}

/// The branch check of a session on `branch` from `base`, and, unless the check found a
/// problem, how the session would get its branch and the slug it would have.
async fn check_branch(
    core: &Core,
    project: &ProjectRow,
    branch: &str,
    base: &str,
) -> Result<(BranchCheckView, Option<(Checkout, SessionSlug)>), ApiError> {
    let checkout = match session_branch::check(core, project, branch, base).await {
        Ok(checkout) => checkout,
        Err(error) => {
            let view = BranchCheckView {
                outcome: BranchOutcomeView::Problem,
                remote: None,
                message: problem(error)?,
                session_url: None,
                is_slug_suffixed: false,
            };
            return Ok((view, None));
        }
    };
    let (outcome, remote, message) = match &checkout {
        Checkout::New => (
            BranchOutcomeView::New,
            None,
            format!(
                "A new branch from {base}. No local or remote-tracking branch has this name; \
                 to use a teammate's, run `git fetch` first."
            ),
        ),
        Checkout::Local => (
            BranchOutcomeView::Local,
            None,
            format!(
                "The local branch {branch}, as it is. Dailies didn't create it, so cutting the \
                 session keeps it."
            ),
        ),
        Checkout::Remote(remote) => (
            BranchOutcomeView::Remote,
            Some(remote.clone()),
            format!(
                "A new local branch from {remote}/{branch}, tracking it. Cutting the session \
                 removes the local branch only."
            ),
        ),
    };
    let slug = free_slug(core, &project.name, project.id, branch).await?;
    let view = BranchCheckView {
        outcome,
        remote,
        message,
        session_url: Some(SessionHost::new(&project.name, &slug).url(core.url_port())),
        is_slug_suffixed: slug != SessionSlug::for_branch(branch, |_| false),
    };
    Ok((view, Some((checkout, slug))))
}

/// The SE-5 warning for one more single session of `project` beside the `active` ones,
/// `resumes_latest` when its agent resumes the latest conversation in the main checkout,
/// which may be another session's.
fn single_warning(
    project: &ProjectRow,
    active: &[ActiveSingleView],
    resumes_latest: bool,
) -> Option<String> {
    if active.is_empty() {
        return None;
    }
    let names: Vec<&str> = active.iter().map(|active| active.name.as_str()).collect();
    let mut warning = format!(
        "Another single session is already active in {}: {}. Two agents editing the same \
         files can overwrite each other's work.",
        project.path.display(),
        names.join(", ")
    );
    if resumes_latest {
        warning.push_str(
            " This agent resumes the latest conversation in the main checkout, so resuming \
             it may load another session's conversation.",
        );
    }
    Some(warning)
}

/// Why setup would stop at the config, `config` being the main checkout's: a
/// `.dailies.toml` the worktree would lack, which it stops at first, or a database the
/// config doesn't give. `base` and `checkout` are the session's, once they are known.
async fn setup_problem(
    core: &Core,
    project: &ProjectRow,
    branch: &str,
    base: Option<&str>,
    checkout: Option<&Checkout>,
    config: &Config,
) -> Result<Option<String>, ApiError> {
    if let (Some(base), Some(checkout)) = (base, checkout)
        && let Some(uncommitted) = uncommitted_file(core, project, branch, base, checkout).await?
    {
        return Ok(Some(uncommitted));
    }
    Ok(check_database_given(config)
        .err()
        .map(|error| error.to_string()))
}

/// Why setup of a session on `branch`, from `base`, which `checkout` gives its branch,
/// would fail for want of a `.dailies.toml`: the main checkout has one that the commit the
/// worktree starts at lacks. Said as setup would say it.
async fn uncommitted_file(
    core: &Core,
    project: &ProjectRow,
    branch: &str,
    base: &str,
    checkout: &Checkout,
) -> Result<Option<String>, ApiError> {
    let main_checkout = &project.path;
    if !config::has_file(main_checkout)
        .await
        .map_err(|error| config_failed(&error))?
    {
        return Ok(None);
    }
    let revision = checkout.revision(branch, base);
    if git::has_file_at(&core.host_env, main_checkout, &revision, FILE)
        .await
        .map_err(|error| session_branch::git_failed(&error))?
    {
        return Ok(None);
    }
    Ok(Some(
        SetupError::FileNotCommitted {
            branch: checkout.committed_to(branch, base).to_owned(),
        }
        .to_string(),
    ))
}

/// The session database of a session of `project` with `config`, the main checkout's
/// effective config, in the mode `chosen`, or its default: `None` when the config gives
/// sessions none. With why the chosen mode can't be used, if it can't. `slug` is the
/// session's, once its branch is known.
async fn database_preview(
    project: &ProjectRow,
    config: Option<&Config>,
    chosen: Option<&str>,
    slug: Option<&SessionSlug>,
) -> (Option<DatabasePreviewView>, Option<String>) {
    let chosen = match chosen.map(str::parse::<DatabaseMode>).transpose() {
        Ok(chosen) => chosen,
        Err(error) => return (None, Some(error.to_string())),
    };
    let Some(config) = config else {
        return (None, None);
    };
    let Some(default) = &config.database.mode else {
        let problem = chosen.map(|mode| no_database(&project.name, mode).message);
        return (None, problem);
    };
    let mode = chosen.unwrap_or(default.value);
    let main_checkout = &project.path;
    let env_file = config
        .env
        .file
        .as_ref()
        .map_or_else(env::default_env_file, |file| file.value.clone());
    let connection =
        database::read_connection(&config.database, main_checkout, &env_file, main_checkout)
            .await
            .ok()
            .map(|(connection, _)| connection);
    let session_database =
        slug.map(|slug| SessionDatabaseName::new(&project.name, slug).to_string());
    let after = config.database.after.as_ref().map(|after| &after.value);
    let view = DatabasePreviewView {
        default_mode: default.value.to_string(),
        default_origin: default.origin.to_string(),
        mode: mode.to_string(),
        description: describe_database(
            mode,
            connection.as_ref(),
            session_database.as_deref(),
            after,
        ),
    };
    (Some(view), None)
}

/// One line saying what setup does for the session's database in `mode`, from the main
/// checkout's `connection` when it could be read, naming the `session_database` once the
/// slug is known and the `after` command it runs.
fn describe_database(
    mode: DatabaseMode,
    connection: Option<&Connection>,
    session_database: Option<&str>,
    after: Option<&Template>,
) -> String {
    let session_database = session_database.unwrap_or("a session database");
    let step = match (mode, connection) {
        (DatabaseMode::Shared, connection) => {
            let main = match connection {
                Some(Connection::Mysql(mysql)) => {
                    format!("database {} on {}", mysql.database, mysql.server)
                }
                Some(Connection::Sqlite(file)) => format!("SQLite database {file}"),
                None => "database".to_owned(),
            };
            return format!(
                "Uses the main checkout's {main}: the session's migrations change it too, and \
                 [database] after doesn't run."
            );
        }
        (DatabaseMode::Clone, Some(Connection::Mysql(mysql))) => format!(
            "Clones {} into {session_database} on {}",
            mysql.database, mysql.server
        ),
        (DatabaseMode::Clone, Some(Connection::Sqlite(file))) => {
            format!("Copies the main checkout's SQLite database {file} into the session's worktree")
        }
        (DatabaseMode::Clone, None) => {
            format!("Clones the main checkout's database into {session_database}")
        }
        (DatabaseMode::Empty, Some(Connection::Mysql(mysql))) => {
            format!("Creates an empty {session_database} on {}", mysql.server)
        }
        (DatabaseMode::Empty, Some(Connection::Sqlite(file))) => {
            format!("Creates an empty SQLite database {file} in the session's worktree")
        }
        (DatabaseMode::Empty, None) => format!("Creates an empty {session_database}"),
    };
    match after {
        Some(after) => format!("{step}, then runs {after}."),
        None => format!("{step}."),
    }
}

/// Why the agent chosen in `choices` can't be the session's: it isn't one of `agents`, or
/// isn't detected. A single session needs one, and a first prompt needs one to go to.
fn agent_problem(
    agents: &[AgentView],
    mode: SessionMode,
    choices: &SessionChoices,
) -> Option<String> {
    let Some(key) = &choices.agent else {
        return match mode {
            SessionMode::Single => Some("a single session needs an agent".to_owned()),
            SessionMode::Worktree => choices
                .first_prompt
                .as_ref()
                .map(|_| "a first prompt needs an agent to send it to".to_owned()),
        };
    };
    match agents.iter().find(|agent| agent.key == *key) {
        None => Some(format!("there is no agent {key}")),
        Some(agent) if agent.found.is_none() => {
            Some(super::agent::not_detected(&agent.name, &agent.command))
        }
        Some(_) => None,
    }
}

/// The message of a refusal the user can fix; any other failure stays an error.
fn problem(error: ApiError) -> Result<String, ApiError> {
    match error.kind {
        ErrorKind::Invalid | ErrorKind::Conflict => Ok(error.message),
        _ => Err(error),
    }
}
