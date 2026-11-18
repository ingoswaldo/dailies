//! A session's session shell (TN-1): the user's shell, as a login shell, in the session's
//! checkout, in a terminal like the agent's. A worktree session's has its `DAILIES_*`
//! variables, built as its processes' are; a single session has none. It lives only while
//! the host runs, and only these calls start it: never a session's start, restore or
//! creation.

use std::collections::BTreeMap;
use std::path::Path;

use dailies_agents::pty::PtyCommand;
use dailies_agents::runner::TerminalRunner;
use dailies_domain::events::{ShellChange, ShellEvent};
use dailies_domain::naming::SessionRef;
use dailies_domain::session::SetupState;
use dailies_domain::shell::{SHELL_ARGUMENTS, shell_env, shell_program};
use tokio::sync::watch;
use tracing::info;

use crate::api::ApiError;
use crate::app::Core;
use crate::store::{SessionEntry, SessionRecord};
use crate::view_models::SessionStatus;
use crate::workflows::values::SessionValues;

/// A session's session shell, running or exited, with its terminal. Cheap to clone.
#[derive(Debug, Clone)]
pub(crate) struct SessionShell {
    runner: TerminalRunner,
    /// True once its exit was published.
    reported: watch::Receiver<bool>,
}

impl SessionShell {
    pub(crate) fn runner(&self) -> &TerminalRunner {
        &self.runner
    }

    fn is_running(&self) -> bool {
        self.runner.exit().is_none()
    }

    /// Ends the shell and everything it started: SIGHUP, then SIGKILL after a grace
    /// period. Returns once its exit was published, so the next shell's start is published
    /// after it. A shell that already exited is left as it is.
    pub(crate) async fn end(&self) {
        self.runner.stop().await;
        let mut reported = self.reported.clone();
        // Fails only if the task that publishes the exit is gone, as at shutdown.
        let _ = reported.wait_for(|reported| *reported).await;
    }
}

/// What opening the session shell does with one that runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Opening {
    /// Leaves it running: the call changes nothing.
    KeepRunning,
    /// Ends it, then starts a fresh one.
    Fresh,
}

/// Starts the session shell of the session `reference` names, unless one runs and
/// `opening` keeps it. A shell that exited is replaced by a fresh one, with an empty
/// scrollback. Refused while a worktree session is being set up, when it is broken, and
/// when the session's checkout folder is missing.
pub(crate) async fn open(
    core: &Core,
    reference: &SessionRef,
    opening: Opening,
) -> Result<SessionEntry, ApiError> {
    // Refused before waiting for the workflow lock, which the setup holds until it ends.
    if let SessionEntry::Worktree(record) = core.entry(reference).await?
        && record.row.setup == SetupState::Creating
    {
        return Err(still_creating(reference));
    }
    let _workflow = core.begin_workflow().await?;
    let entry = core.entry(reference).await?;
    let (dir, variables) = match &entry {
        SessionEntry::Worktree(record) => {
            refuse_unless_open(core, reference, record)?;
            (record.row.worktree.clone(), Some(variables(core, record)?))
        }
        SessionEntry::Single(row) => (row.project.path.clone(), None),
    };
    if !is_folder(&dir).await {
        return Err(ApiError::conflict(format!(
            "the checkout of {reference}, {}, is missing, so its shell can't start",
            dir.display()
        )));
    }
    let id = entry.id();
    let current = core.shells().get(&id).cloned();
    if let Some(current) = current.filter(SessionShell::is_running) {
        match opening {
            Opening::KeepRunning => return Ok(entry),
            Opening::Fresh => current.end().await,
        }
    }
    let command = PtyCommand {
        program: shell_program(core.host_env.var("SHELL").as_deref()),
        arguments: SHELL_ARGUMENTS.map(str::to_owned).to_vec(),
        dir,
        env: shell_env(core.host_env.vars(), variables),
    };
    let runner = TerminalRunner::start(&command).map_err(|error| {
        ApiError::failed(format!("could not start the shell of {reference}"), &error)
    })?;
    info!(session = %reference, pid = runner.pid(), "started a session shell");
    core.events.publish(ShellEvent {
        session: reference.clone(),
        change: ShellChange::Started { pid: runner.pid() },
    });
    let shell = SessionShell {
        reported: follow(core, reference, &runner),
        runner,
    };
    core.shells().insert(id, shell);
    Ok(entry)
}

/// Publishes the exit of the shell in `runner` once it exits. Returns what says it was.
fn follow(core: &Core, reference: &SessionRef, runner: &TerminalRunner) -> watch::Receiver<bool> {
    let (sender, reported) = watch::channel(false);
    let (events, reference, runner) = (core.events.clone(), reference.clone(), runner.clone());
    tokio::spawn(async move {
        let exit = runner.exited().await;
        info!(session = %reference, exit = %exit, "a session shell exited");
        events.publish(ShellEvent {
            session: reference,
            change: ShellChange::Exited(exit),
        });
        sender.send_replace(true);
    });
    reported
}

/// Refuses a shell for the worktree session `record` while it is being set up or broken.
fn refuse_unless_open(
    core: &Core,
    reference: &SessionRef,
    record: &SessionRecord,
) -> Result<(), ApiError> {
    match core.status(record) {
        SessionStatus::Creating => Err(still_creating(reference)),
        SessionStatus::Broken => Err(ApiError::conflict(format!(
            "{reference} is broken, so its shell can't start"
        ))),
        SessionStatus::Running
        | SessionStatus::Crashing
        | SessionStatus::NoProcesses
        | SessionStatus::Stopped
        | SessionStatus::Failed => Ok(()),
    }
}

/// The `DAILIES_*` variables of the worktree session `record`, as its processes and hooks
/// get them, from its recorded slug, database and ports.
fn variables(core: &Core, record: &SessionRecord) -> Result<BTreeMap<String, String>, ApiError> {
    let session = &record.row;
    let values = SessionValues {
        home: &core.home,
        session,
        host: &session.host(),
        proxy_port: core.proxy_port,
        ports: &record.ports,
        tls: None,
        database: session.database.as_deref(),
    };
    values.variables().map_err(|clash| {
        ApiError::failed(
            format!(
                "could not give the shell of {} its variables",
                session.reference()
            ),
            &clash,
        )
    })
}

async fn is_folder(path: &Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .is_ok_and(|metadata| metadata.is_dir())
}

fn still_creating(reference: &SessionRef) -> ApiError {
    ApiError::conflict(format!(
        "{reference} is still being set up; its shell can start once setup is done"
    ))
}
