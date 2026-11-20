//! `dailies session …`.

use std::thread;
use std::time::Duration;

use anyhow::bail;
use dailies_core::api::{BeforeDelete, ErrorKind, KeepChoices, SessionChoices};
use dailies_core::client::{ClientError, ControlClient};
use dailies_core::view_models::{
    KeepCheckView, KeepConflictView, KeepOutcomeView, KeptView, LandingModeView, ListingView,
    LossView, LossesView, MergePlaceView, OwnedView, PreconditionKind, PreconditionView,
    SessionModeView, SessionStatus, SessionView, SourcedStateView,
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

/// `dailies session agent start <project>/<slug> [--new]`: resumes the agent's
/// conversation once it has launched before, or starts a new one with `new`.
pub(crate) fn start_agent(reference: &str, new: bool) -> anyhow::Result<()> {
    let client = super::client()?;
    if new {
        let session = client.start_new_conversation(reference)?;
        output::line(&format!(
            "Started the agent of {} in a new conversation",
            session.reference()
        ))?;
        return Ok(());
    }
    // Known before the start, which records the first launch.
    let resumes = client
        .session(reference)?
        .agent
        .is_some_and(|agent| agent.resumes);
    let session = client.start_agent(reference)?;
    let started = if resumes { "Resumed" } else { "Started" };
    output::line(&format!("{started} the agent of {}", session.reference()))?;
    Ok(())
}

/// `dailies session agent stop <project>/<slug>`.
pub(crate) fn stop_agent(reference: &str) -> anyhow::Result<()> {
    let session = super::client()?.stop_agent(reference)?;
    output::line(&format!("Stopped the agent of {}", session.reference()))?;
    Ok(())
}

/// `dailies session agent rebase <project>/<slug>`.
pub(crate) fn rebase_agent(reference: &str) -> anyhow::Result<()> {
    let asked = super::client()?.ask_agent_to_rebase(reference)?;
    output::line(&format!("Asked the agent of {} to rebase:", asked.session))?;
    output::line(&format!("  {}", asked.request))?;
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
            lost,
            pushed,
        } => {
            let (summary, commits) = match lost {
                ListingView::Listed { items } if items.is_empty() => (
                    format!("with no commits that aren't in {base_branch} or on a remote branch"),
                    items.as_slice(),
                ),
                ListingView::Listed { items } => (
                    format!(
                        "with {} that neither {base_branch} nor any remote branch has:",
                        counted(items.len(), "commit")
                    ),
                    items.as_slice(),
                ),
                ListingView::Unknown { problem } => (
                    format!(
                        "with commits that may be in neither {base_branch} nor a remote branch, \
                         which Dailies can't list: {problem}"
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
                .chain(pushed.iter().map(|remote| {
                    format!(
                        "{DETAIL}{remote} stays on the remote, with its pull request if it has one"
                    )
                }))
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

/// `dailies session keep <project>/<slug> --check`: the Keep check, changing nothing.
pub(crate) fn keep_check(reference: &str) -> anyhow::Result<()> {
    let check = super::client()?.keep_check(reference)?;
    for line in check_lines(&check) {
        output::line(&line)?;
    }
    Ok(())
}

/// `dailies session keep <project>/<slug> …`: prints what keeping merges and removes and
/// asks first, unless `yes`. A refusal prints every reason; a conflict prints the files and
/// how to ask the agent to rebase. When a `before_delete` hook fails after the merge, asks
/// whether to clean up without the hooks; `yes` says yes to both.
pub(crate) fn keep(reference: &str, choices: KeepChoices, yes: bool) -> anyhow::Result<()> {
    let client = super::client()?;
    let check = client.keep_check(reference)?;
    let needs_message = !check.is_merged
        && check.landing == LandingModeView::Merge
        && !check.uncommitted.is_empty();
    if needs_message && choices.commit_message.is_none() {
        let mut message = vec![format!(
            "{} has {} uncommitted, which Keep commits first; give --commit-message:",
            check.session,
            counted(check.uncommitted.len(), "session file")
        )];
        message.extend(check.uncommitted.iter().map(|file| format!("  {file}")));
        bail!(message.join("\n"));
    }
    let mut choices = choices;
    if let Some(reason) = check.confirm_merged.as_ref().filter(|_| check.can_keep)
        && !choices.merged_confirmed
    {
        if yes {
            bail!(
                "{reason}; pass --merged to confirm {} was merged on the code host",
                check.branch
            );
        }
        output::note(reason)?;
        if !output::confirm(&format!("Was {} merged on the code host?", check.branch))? {
            bail!("did not keep {}; nothing changed", check.session);
        }
        choices.merged_confirmed = true;
    }
    if !yes && check.can_keep {
        output::note(&check_lines(&check).join("\n"))?;
        if !output::confirm(&format!("Keep {}?", check.session))? {
            bail!("did not keep {}; nothing changed", check.session);
        }
    }
    let outcome = match client.keep_session(reference, &choices) {
        Err(ClientError::Api(failure)) if failure.kind == ErrorKind::HookFailed => {
            output::note(&failure.message)?;
            if !yes && !output::confirm(&format!("Clean up {reference} without the hooks?"))? {
                bail!(
                    "{reference} is merged, but nothing was removed; `dailies session keep \
                     {reference}` cleans it up"
                );
            }
            let skip = KeepChoices {
                before_delete: BeforeDelete::Skip,
                ..choices
            };
            client.keep_session(reference, &skip)?
        }
        outcome => outcome?,
    };
    match outcome {
        KeepOutcomeView::Conflict(conflict) => bail!(conflict_message(&conflict)),
        KeepOutcomeView::Kept(kept) => kept_lines(&kept),
    }
}

/// What keeping a session merges, where, and what it removes.
fn check_lines(check: &KeepCheckView) -> Vec<String> {
    if check.landing == LandingModeView::PullRequest {
        return landed_check_lines(check);
    }
    let mut lines = vec![format!(
        "Keep {} into {}: {}, {}, +{} -{}",
        check.session,
        check.base_branch,
        counted(check.commits as usize, "commit"),
        counted(check.files as usize, "file"),
        check.added,
        check.removed
    )];
    if check.is_merged {
        lines.push(format!(
            "Already merged into {}; keeping it again only cleans up.",
            check.base_branch
        ));
    } else if let Some(blocked) = &check.blocked {
        lines.push(format!("Dailies can't keep it: {blocked}"));
    } else if check.is_nothing_to_merge {
        lines.push("Its branch has nothing to merge; keeping it only cleans up.".to_owned());
    }
    match check.place {
        Some(MergePlaceView::MainCheckout) => {
            lines.push(format!(
                "The merge runs in the main checkout {}:",
                check.main_checkout.display()
            ));
            for precondition in &check.preconditions {
                lines.extend(precondition_lines(precondition, &check.base_branch));
            }
        }
        Some(MergePlaceView::WithoutCheckout) => lines.push(format!(
            "{} isn't checked out anywhere, so Dailies merges without a checkout.",
            check.base_branch
        )),
        None => {}
    }
    if !check.uncommitted.is_empty() && !check.is_merged {
        lines.push(format!(
            "{} uncommitted, committed first with --commit-message.",
            counted(check.uncommitted.len(), "session file")
        ));
    }
    lines.extend(cleanup_lines(check));
    lines
}

/// What keeping a session of a `pull-request` project does: merges nothing, and removes
/// what it removes.
fn landed_check_lines(check: &KeepCheckView) -> Vec<String> {
    let through = check.pull_request.as_ref().map_or_else(
        || "its pull request".to_owned(),
        |pull_request| format!("#{}", pull_request.number),
    );
    let mut lines = vec![format!(
        "Keep {}: {} lands in {} through {through}, so Keep merges nothing.",
        check.session, check.branch, check.base_branch
    )];
    if check.is_merged {
        lines.push("Kept before; keeping it again only cleans up.".to_owned());
    } else if let Some(blocked) = &check.blocked {
        lines.push("Dailies can't keep it yet:".to_owned());
        lines.extend(blocked.lines().map(|reason| format!("  {reason}")));
    } else if let Some(reason) = &check.confirm_merged {
        lines.push(format!("{reason}; --merged confirms it was."));
    } else {
        lines.push(format!("{through} is merged on the code host."));
    }
    lines.extend(cleanup_lines(check));
    lines
}

/// "Then clean up:" and one line per clean-up item.
fn cleanup_lines(check: &KeepCheckView) -> Vec<String> {
    let mut lines = vec!["Then clean up:".to_owned()];
    for item in &check.cleanup {
        let name = item.name.as_deref().unwrap_or("no session URL");
        let note = if item.is_required {
            "  (always: a kept session leaves Dailies)".to_owned()
        } else if item.requires.is_empty() {
            String::new()
        } else {
            format!("  (needs the {})", item.requires.join(" and the "))
        };
        lines.push(format!("  {:<9} {name}{note}", item.kind));
    }
    lines
}

/// One precondition with ✓ or ✗, and for a failed one what it found and the fix.
fn precondition_lines(precondition: &PreconditionView, base: &str) -> Vec<String> {
    let mark = if precondition.is_passed { "✓" } else { "✗" };
    let mut lines = Vec::new();
    match precondition.kind {
        PreconditionKind::OnBaseBranch => match &precondition.instead {
            None => lines.push(format!("  {mark} on {base}, the base branch")),
            Some(instead) => {
                let on = if precondition.is_detached {
                    format!("detached at {instead}")
                } else {
                    format!("on {instead}")
                };
                lines.push(format!("  {mark} {on}, not the base branch {base}"));
                lines.push(format!(
                    "      switch it to {base} yourself; Dailies never changes the main \
                     checkout's branch"
                ));
            }
        },
        PreconditionKind::NoUncommittedChanges if precondition.is_passed => {
            lines.push(format!("  {mark} no uncommitted changes"));
        }
        PreconditionKind::NoUncommittedChanges => {
            lines.push(format!(
                "  {mark} {}: {}",
                counted(precondition.files.len(), "uncommitted change"),
                precondition.files.join(", ")
            ));
            lines.push("      commit or stash them first".to_owned());
        }
        PreconditionKind::NoActiveSingleSession if precondition.is_passed => {
            lines.push(format!("  {mark} no active single session"));
        }
        PreconditionKind::NoActiveSingleSession => {
            for single in &precondition.sessions {
                lines.push(format!(
                    "  {mark} a single session is active: {} ({})",
                    single.name, single.session
                ));
                lines.push(format!(
                    "      end it first: dailies session end {}",
                    single.session
                ));
            }
        }
    }
    lines
}

/// Why keeping conflicted, and what to do.
fn conflict_message(conflict: &KeepConflictView) -> String {
    let mut lines = vec![format!(
        "nothing changed: merging {} into {} conflicts in:",
        conflict.session, conflict.base_branch
    )];
    lines.extend(conflict.files.iter().map(|file| format!("  {file}")));
    lines.push(format!(
        "`dailies session agent rebase {}` asks its agent to rebase onto {} and resolve them",
        conflict.session, conflict.base_branch
    ));
    lines.join("\n")
}

/// What keeping did: the merge, what it removed and left, and the reminder. Fails when it
/// couldn't remove everything it was to.
fn kept_lines(kept: &KeptView) -> anyhow::Result<()> {
    let merged = if let Some(pull_request) = &kept.pull_request {
        format!(
            "merged through #{} on the code host; Dailies merged nothing",
            pull_request.number
        )
    } else {
        match (&kept.commit, kept.strategy.as_str()) {
            (None, _) => format!("nothing to merge into {}", kept.base_branch),
            (Some(commit), "merge") => format!("merged into {} as {commit}", kept.base_branch),
            (Some(commit), "rebase") => format!("rebased onto {} at {commit}", kept.base_branch),
            (Some(commit), _) => format!("squashed into {} as {commit}", kept.base_branch),
        }
    };
    let done = if kept.failed.is_empty() {
        "Kept"
    } else {
        "Partly kept"
    };
    output::line(&format!("{done} {}: {merged}", kept.session))?;
    for resource in &kept.removed {
        output::line(&format!("  removed {}", resource_line(resource)))?;
    }
    for resource in &kept.left_behind {
        output::line(&format!(
            "  left    {}, no longer Dailies'",
            resource_line(resource)
        ))?;
    }
    output::line(&kept.reminder.general)?;
    for command in &kept.reminder.commands {
        output::line(&format!("  {}  ({})", command.command, command.reason))?;
    }
    if !kept.failed.is_empty() {
        let mut message = vec![format!(
            "could not remove all of {}; it stays, merged, and keeping it again retries what \
             is left:",
            kept.session
        )];
        message.extend(
            kept.failed
                .iter()
                .map(|left| format!("  {}: {}", resource_line(&left.resource), left.problem)),
        );
        bail!(message.join("\n"));
    }
    Ok(())
}
