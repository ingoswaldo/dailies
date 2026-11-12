//! `dailies session …`.

use std::thread;
use std::time::Duration;

use anyhow::bail;
use dailies_core::api::{BeforeDelete, ErrorKind, SessionChoices};
use dailies_core::client::{ClientError, ControlClient};
use dailies_core::view_models::{
    ListingView, LossView, LossesView, OwnedView, SessionModeView, SessionStatus, SessionView,
    SourcedStateView,
};

use crate::output;

/// How long `create` and `start` watch a session's processes before they report, so a
/// process that crashes as it starts, such as one whose command isn't installed, is warned
/// about instead of found later.
const STARTUP_WATCH: Duration = Duration::from_secs(2);

/// Where a single session works, in place of a worktree and session URL.
const IN_MAIN_CHECKOUT: &str = "in the main checkout";

/// `dailies session create <project> <branch> [--base <branch>] [--database <mode>]
/// [--agent <key> [--prompt <text>]]`.
pub(crate) fn create(project: &str, branch: &str, choices: &SessionChoices) -> anyhow::Result<()> {
    let client = super::client()?;
    let created = client.create_session(project, branch, choices)?;
    let session = watch_startup(&client, created)?;
    let base = session.base_branch.as_deref().unwrap_or("-");
    let is_branch_owned = session
        .owned
        .iter()
        .any(|resource| resource.kind == "branch" && resource.name == session.branch);
    let created = if is_branch_owned {
        format!(
            "on the branch {}, which Dailies created, with the base branch {base}; cutting \
             the session removes it",
            session.branch
        )
    } else {
        format!(
            "on the existing branch {}, with the base branch {base}; Dailies didn't create \
             it, so cutting the session keeps it",
            session.branch
        )
    };
    output::line(&format!(
        "Created the session {} {created}",
        session.reference()
    ))?;
    details(&session)
}

/// `dailies session create <project> --single --agent <key> [--prompt <text>] [--anyway]`.
/// Without `--anyway`, refused while another single session of the project is active.
pub(crate) fn create_single(
    project: &str,
    agent: &str,
    prompt: Option<&str>,
    anyway: bool,
) -> anyhow::Result<()> {
    let client = super::client()?;
    let session = match client.create_single_session(project, agent, prompt, anyway) {
        Err(ClientError::Api(failure)) if failure.kind == ErrorKind::SingleSessionActive => {
            let active = client.active_single_sessions(project)?;
            let mut message = vec![format!(
                "{project} already has an active single session in its main checkout:"
            )];
            message.extend(
                active
                    .iter()
                    .map(|single| format!("  {}  {}", single.session, single.name)),
            );
            message
                .push("--anyway starts another one, working in the same main checkout".to_owned());
            bail!(message.join("\n"));
        }
        session => session?,
    };
    output::line(&format!(
        "Created the single session {} ({}), in the main checkout",
        session.reference(),
        session.name
    ))?;
    details(&session)
}

/// `dailies session end <project>/<slug>`.
pub(crate) fn end(reference: &str) -> anyhow::Result<()> {
    let ended = super::client()?.end_session(reference)?;
    output::line(&format!(
        "Ended {} ({}); the main checkout is as its agent left it",
        ended.session, ended.name
    ))?;
    Ok(())
}

/// `dailies session agent start <project>/<slug>`.
pub(crate) fn start_agent(reference: &str) -> anyhow::Result<()> {
    let session = super::client()?.start_agent(reference)?;
    output::line(&format!("Started the agent of {}", session.reference()))?;
    Ok(())
}

/// `dailies session agent stop <project>/<slug>`.
pub(crate) fn stop_agent(reference: &str) -> anyhow::Result<()> {
    let session = super::client()?.stop_agent(reference)?;
    output::line(&format!("Stopped the agent of {}", session.reference()))?;
    Ok(())
}

/// `dailies session stop <project>/<slug>`.
pub(crate) fn stop(reference: &str) -> anyhow::Result<()> {
    let session = super::client()?.stop_session(reference)?;
    output::line(&format!("Stopped {}", session.reference()))?;
    Ok(())
}

/// `dailies session start <project>/<slug>`.
pub(crate) fn start(reference: &str) -> anyhow::Result<()> {
    let client = super::client()?;
    let session = watch_startup(&client, client.start_session(reference)?)?;
    output::line(&format!("Started {}", session.reference()))?;
    details(&session)
}

/// `session` as it is after [`STARTUP_WATCH`], when its processes just started, with a
/// warning on stderr for each process that crashed in that time. The session is still
/// created or started: the crash is for the user to fix.
fn watch_startup(client: &ControlClient, session: SessionView) -> anyhow::Result<SessionView> {
    let session = if session.status == Some(SessionStatus::Running) {
        thread::sleep(STARTUP_WATCH);
        client.session(&session.reference())?
    } else {
        session
    };
    if session.status == Some(SessionStatus::Crashing)
        && let Some(problem) = &session.problem
    {
        output::note("warning: a process crashed as it started:")?;
        for line in problem.lines() {
            output::note(&format!("  {line}"))?;
        }
    }
    Ok(session)
}

/// `dailies session show <project>/<slug>`.
pub(crate) fn show(reference: &str) -> anyhow::Result<()> {
    let session = super::client()?.session(reference)?;
    output::line(&session.reference())?;
    details(&session)
}

/// The mode, status, URL, worktree, agent and process ports of `session`, one per line. A
/// single session is in the main checkout instead of a worktree, without status or URL.
fn details(session: &SessionView) -> anyhow::Result<()> {
    output::line(&format!("  mode      {}", session.mode.as_str()))?;
    match session.mode {
        SessionModeView::Worktree => {
            if let Some(status) = session.status {
                output::line(&format!("  status    {}", status.as_str()))?;
            }
            let url = session
                .url
                .clone()
                .unwrap_or_else(|| "none: no process of the session receives it".to_owned());
            output::line(&format!("  url       {url}"))?;
            if let Some(worktree) = &session.worktree {
                output::line(&format!("  worktree  {}", worktree.display()))?;
            }
        }
        SessionModeView::Single => {
            let path = session
                .main_checkout
                .as_ref()
                .map(|path| format!(", {}", path.display()))
                .unwrap_or_default();
            output::line(&format!("  {IN_MAIN_CHECKOUT}{path}"))?;
        }
    }
    if let Some(agent) = &session.agent {
        output::line(&format!(
            "  agent     {} ({})",
            agent.name,
            agent.run.describe()
        ))?;
        if let Some(state) = &agent.state {
            output::line(&format!("  state     {}", state.describe()))?;
        }
    }
    for process in &session.processes {
        output::line(&format!("  {:<9} port {}", process.name, process.port))?;
    }
    Ok(())
}

/// `dailies session list`.
pub(crate) fn list() -> anyhow::Result<()> {
    let sessions = super::client()?.sessions()?;
    if sessions.is_empty() {
        output::line("No sessions.")?;
        return Ok(());
    }
    let rows: Vec<[String; 7]> = sessions
        .iter()
        .map(|session| {
            [
                session.reference(),
                session.mode.as_str().to_owned(),
                session
                    .status
                    .map_or_else(|| "-".to_owned(), |status| status.as_str().to_owned()),
                session.agent.as_ref().map_or_else(
                    || "-".to_owned(),
                    |agent| format!("{} {}", agent.key, agent.run.describe()),
                ),
                session
                    .agent
                    .as_ref()
                    .and_then(|agent| agent.state.as_ref())
                    .map_or_else(|| "-".to_owned(), SourcedStateView::describe),
                match session.mode {
                    SessionModeView::Worktree => {
                        session.url.clone().unwrap_or_else(|| "-".to_owned())
                    }
                    SessionModeView::Single => IN_MAIN_CHECKOUT.to_owned(),
                },
                session.branch.clone(),
            ]
        })
        .collect();
    let mut lines = output::table(
        [
            "SESSION",
            "MODE",
            "STATUS",
            "AGENT",
            "AGENT STATE",
            "URL",
            "BRANCH",
        ],
        &rows,
    )
    .into_iter();
    if let Some(header) = lines.next() {
        output::line(&header)?;
    }
    for (row, session) in lines.zip(&sessions) {
        output::line(&row)?;
        if matches!(
            session.status,
            Some(SessionStatus::Failed | SessionStatus::Broken | SessionStatus::Crashing)
        ) && let Some(problem) = &session.problem
        {
            for line in problem.lines() {
                output::line(&format!("    {line}"))?;
            }
        }
    }
    Ok(())
}

/// `dailies session restart <project>/<slug> [process]`.
pub(crate) fn restart(reference: &str, process: Option<&str>) -> anyhow::Result<()> {
    let session = super::client()?.restart(reference, process)?;
    match process {
        Some(process) => output::line(&format!("Restarted {process} of {}", session.reference())),
        None => output::line(&format!(
            "Restarted every process of {}",
            session.reference()
        )),
    }?;
    Ok(())
}

/// `dailies session cut <project>/<slug> [--yes]`: lists exactly what the cut loses and
/// asks first (NF-6). When a `before_delete` hook fails, asks whether to cut without the
/// hooks; `--yes` says yes to both. A cut that leaves something it couldn't remove fails,
/// naming what is left.
pub(crate) fn cut(reference: &str, yes: bool) -> anyhow::Result<()> {
    let client = super::client()?;
    if !yes {
        let losses = client.cut_losses(reference)?;
        output::note(&loss_list(&losses))?;
        if !output::confirm(&format!("Cut {}?", losses.session))? {
            bail!("did not cut {}; nothing was removed", losses.session);
        }
    }
    let cut = match client.cut_session(reference, BeforeDelete::Run) {
        Err(ClientError::Api(failure)) if failure.kind == ErrorKind::HookFailed => {
            output::note(&failure.message)?;
            if !yes && !output::confirm(&format!("Cut {reference} anyway?"))? {
                bail!("did not cut {reference}; nothing was removed");
            }
            client.cut_session(reference, BeforeDelete::Skip)?
        }
        cut => cut?,
    };
    let done = if cut.left.is_empty() {
        "Cut"
    } else {
        "Partly cut"
    };
    output::line(&format!("{done} {}", cut.session))?;
    for resource in &cut.removed {
        output::line(&format!("  removed {}", resource_line(resource)))?;
    }
    if let Some(branch) = &cut.kept_branch {
        output::line(&format!(
            "  kept    branch {branch}, which existed before the session"
        ))?;
    }
    if !cut.left.is_empty() {
        let mut message = vec![format!(
            "could not remove all of {}; it stays, stopped, and cutting it again retries what \
             is left:",
            cut.session
        )];
        message.extend(
            cut.left
                .iter()
                .map(|left| format!("{}: {}", resource_line(&left.resource), left.problem))
                .map(|line| format!("  {line}")),
        );
        bail!(message.join("\n"));
    }
    Ok(())
}

/// What cutting a session stops and loses, in the order it happens.
fn loss_list(losses: &LossesView) -> String {
    let mut lines = vec![format!(
        "Cutting {} stops its processes and removes:",
        losses.session
    )];
    for loss in &losses.losses {
        lines.extend(loss_lines(loss));
    }
    if losses.losses.is_empty() {
        lines.push("  nothing else: Dailies created nothing for it".to_owned());
    }
    if let Some(branch) = &losses.kept_branch {
        lines.push(format!(
            "It keeps the branch {branch}: it existed before the session, so Dailies didn't \
             create it"
        ));
    }
    lines.join("\n")
}

/// Where the details of a loss start, under its name.
const DETAIL: &str = "            ";

/// One loss: its kind and name, then what goes with it, one item a line.
fn loss_lines(loss: &LossView) -> Vec<String> {
    let named = |kind: &str, name: &str| format!("  {kind:<9} {name}");
    match loss {
        LossView::SessionUrl { url } => vec![named("url", url)],
        LossView::Database {
            engine,
            name,
            server,
        } => {
            let engine = engine.as_str();
            let what = match server {
                Some(server) => format!("{engine} database {name} on {server}"),
                None => format!("{engine} file {name}"),
            };
            vec![named("database", &what)]
        }
        LossView::Worktree { path, uncommitted } => {
            let (summary, files) = match uncommitted {
                ListingView::Listed { items } if items.is_empty() => {
                    ("with no uncommitted changes".to_owned(), items.as_slice())
                }
                ListingView::Listed { items } => (
                    format!(
                        "with the uncommitted changes to {}:",
                        counted(items.len(), "file")
                    ),
                    items.as_slice(),
                ),
                ListingView::Unknown { problem } => (
                    format!("with uncommitted changes Dailies can't list: {problem}"),
                    [].as_slice(),
                ),
            };
            [
                named("worktree", &path.display().to_string()),
                format!("{DETAIL}{summary}"),
            ]
            .into_iter()
            .chain(files.iter().map(|file| format!("{DETAIL}  {file}")))
            .collect()
        }
        LossView::Branch {
            name,
            base_branch,
            unmerged,
        } => {
            let (summary, commits) = match unmerged {
                ListingView::Listed { items } if items.is_empty() => (
                    format!("with no commits {base_branch} doesn't have"),
                    items.as_slice(),
                ),
                ListingView::Listed { items } => (
                    format!(
                        "with {} {base_branch} doesn't have:",
                        counted(items.len(), "commit")
                    ),
                    items.as_slice(),
                ),
                ListingView::Unknown { problem } => (
                    format!(
                        "with commits {base_branch} may not have, which Dailies can't list: {problem}"
                    ),
                    [].as_slice(),
                ),
            };
            [named("branch", name), format!("{DETAIL}{summary}")]
                .into_iter()
                .chain(
                    commits
                        .iter()
                        .map(|commit| format!("{DETAIL}  {} {}", commit.id, commit.subject)),
                )
                .collect()
        }
        LossView::Unreadable { resource } => vec![
            format!("  {}", resource_line(resource)),
            format!("{DETAIL}a record Dailies can't read; the cut tries to remove it"),
        ],
    }
}

/// `1 file`, `2 files`.
fn counted(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

fn resource_line(resource: &OwnedView) -> String {
    format!("{:<9} {}", resource.kind, resource.name)
}
