//! `dailies session …`.

use anyhow::bail;
use dailies_core::api::{BeforeDelete, ErrorKind};
use dailies_core::client::ClientError;
use dailies_core::view_models::{OwnedView, SessionStatus, SessionView};

use crate::output;

/// `dailies session create <project> <branch>`.
pub(crate) fn create(project: &str, branch: &str) -> anyhow::Result<()> {
    let session = super::client()?.create_session(project, branch)?;
    output::line(&format!(
        "Created the session {} on the new branch {}, from {}",
        session.reference(),
        session.branch,
        session.base_branch
    ))?;
    details(&session)
}

/// `dailies session stop <project>/<slug>`.
pub(crate) fn stop(reference: &str) -> anyhow::Result<()> {
    let session = super::client()?.stop_session(reference)?;
    output::line(&format!("Stopped {}", session.reference()))?;
    Ok(())
}

/// `dailies session start <project>/<slug>`.
pub(crate) fn start(reference: &str) -> anyhow::Result<()> {
    let session = super::client()?.start_session(reference)?;
    output::line(&format!("Started {}", session.reference()))?;
    details(&session)
}

/// The status, URL, worktree and process ports of `session`, one per line.
fn details(session: &SessionView) -> anyhow::Result<()> {
    output::line(&format!("  status    {}", session.status.as_str()))?;
    let url = session
        .url
        .clone()
        .unwrap_or_else(|| "none: no process of the session receives it".to_owned());
    output::line(&format!("  url       {url}"))?;
    output::line(&format!("  worktree  {}", session.worktree.display()))?;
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
    let rows: Vec<[String; 4]> = sessions
        .iter()
        .map(|session| {
            [
                session.reference(),
                session.status.as_str().to_owned(),
                session.url.clone().unwrap_or_else(|| "-".to_owned()),
                session.branch.clone(),
            ]
        })
        .collect();
    let header = ["SESSION", "STATUS", "URL", "BRANCH"].map(str::to_owned);
    let widths: Vec<usize> = (0..header.len())
        .map(|column| {
            rows.iter()
                .chain([&header])
                .map(|row| row[column].len())
                .max()
                .unwrap_or_default()
        })
        .collect();
    output::line(&table_row(&header, &widths))?;
    for (row, session) in rows.iter().zip(&sessions) {
        output::line(&table_row(row, &widths))?;
        if matches!(
            session.status,
            SessionStatus::Failed | SessionStatus::Broken
        ) && let Some(problem) = &session.problem
        {
            for line in problem.lines() {
                output::line(&format!("    {line}"))?;
            }
        }
    }
    Ok(())
}

fn table_row(cells: &[String; 4], widths: &[usize]) -> String {
    cells
        .iter()
        .zip(widths)
        .map(|(cell, width)| format!("{cell:<width$}"))
        .collect::<Vec<_>>()
        .join("  ")
        .trim_end()
        .to_owned()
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

/// `dailies session cut <project>/<slug> [--yes]`. When a `before_delete` hook fails, asks
/// whether to cut without the hooks; `--yes` says yes to that too.
pub(crate) fn cut(reference: &str, yes: bool) -> anyhow::Result<()> {
    let client = super::client()?;
    if !yes {
        let session = client.session(reference)?;
        output::note(&removal_list(&session))?;
        if !output::confirm(&format!("Cut {}?", session.reference()))? {
            bail!("did not cut {}; nothing was removed", session.reference());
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
    output::line(&format!("Cut {}", cut.session))?;
    for resource in &cut.removed {
        output::line(&format!("  removed {}", resource_line(resource)))?;
    }
    Ok(())
}

/// What cutting `session` stops and removes, in the order it happens.
fn removal_list(session: &SessionView) -> String {
    let mut list = format!(
        "Cutting {} stops its processes and removes:",
        session.reference()
    );
    for resource in session.owned.iter().rev() {
        list.push_str("\n  ");
        list.push_str(&resource_line(resource));
    }
    if session.owned.is_empty() {
        list.push_str("\n  nothing else: Dailies created nothing for it");
    }
    list
}

fn resource_line(resource: &OwnedView) -> String {
    format!("{:<9} {}", resource.kind, resource.name)
}
