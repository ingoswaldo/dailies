//! `dailies env …` (EN-9): a worktree session's environment as the Environment tab shows it,
//! and stopping, starting and restarting it or one of its processes, leaving its agent alone.
//! Never prints the session database's connection URL.

use dailies_core::view_models::{
    DatabaseEngine, DatabaseModeView, DatabaseView, EnvValuesView, EnvironmentView,
    ProcessStateView, ProcessView, SetupStepOutcome, SetupStepView,
};

use crate::output;

/// Shown where there is no value.
const NONE: &str = "-";

/// `dailies env show <project>/<slug>`.
pub(crate) fn show(reference: &str) -> anyhow::Result<()> {
    let view = super::client()?.environment(reference)?;
    for line in render(&view) {
        output::line(&line)?;
    }
    Ok(())
}

/// `dailies env stop <project>/<slug> [process]`.
pub(crate) fn stop(reference: &str, process: Option<&str>) -> anyhow::Result<()> {
    let session = super::client()?.stop_environment(reference, process)?;
    output::line(&match process {
        Some(process) => format!(
            "Stopped {process} of {}; it stays down until it is started",
            session.reference()
        ),
        None => format!(
            "Stopped the environment of {}; its agent keeps running",
            session.reference()
        ),
    })?;
    Ok(())
}

/// `dailies env start <project>/<slug> [process]`.
pub(crate) fn start(reference: &str, process: Option<&str>) -> anyhow::Result<()> {
    let session = super::client()?.start_environment(reference, process)?;
    output::line(&match process {
        Some(process) => format!("Started {process} of {}", session.reference()),
        None => format!("Started the environment of {}", session.reference()),
    })?;
    Ok(())
}

/// `dailies env restart <project>/<slug> [process]`.
pub(crate) fn restart(reference: &str, process: Option<&str>) -> anyhow::Result<()> {
    let session = super::client()?.restart(reference, process)?;
    output::line(&match process {
        Some(process) => format!("Restarted {process} of {}", session.reference()),
        None => format!("Restarted every process of {}", session.reference()),
    })?;
    Ok(())
}

/// The lines `env show` prints for `view`.
fn render(view: &EnvironmentView) -> Vec<String> {
    let mut lines = vec![header(view)];
    let mut about = Vec::new();
    if let Some(preset) = &view.preset {
        about.push(format!("{preset} preset"));
    }
    about.extend(view.config_files.iter().cloned());
    if let Some(source) = &view.process_source {
        about.push(format!("processes from {source}"));
    }
    if !about.is_empty() {
        lines.push(format!("  {}", about.join(" · ")));
    }
    if let Some(problem) = &view.problem {
        lines.extend(problem.lines().map(|line| format!("  {line}")));
    }
    lines.push(String::new());
    lines.push("Processes".to_owned());
    if view.processes.is_empty() {
        lines.push("  none".to_owned());
    } else {
        let rows: Vec<[String; 4]> = view.processes.iter().map(process_row).collect();
        lines.extend(indent(output::table(
            ["NAME", "STATE", "PORT", "COMMAND"],
            &rows,
        )));
    }
    lines.push(String::new());
    lines.push("Database".to_owned());
    lines.extend(indent(database(view.database.as_ref())));
    if let Some(env) = &view.env {
        lines.push(String::new());
        lines.push(format!("{} — rewritten for this session", env.file));
        lines.extend(indent(env_values(env)));
    }
    lines.push(String::new());
    lines.push("Setup".to_owned());
    lines.extend(indent(setup(&view.setup_steps, view.ready_in_ms)));
    lines
}

/// `shop/feat-x  running · ready in 21 s · 2 of 3 processes running`.
fn header(view: &EnvironmentView) -> String {
    let mut parts = vec![view.status.as_str().to_owned()];
    if let Some(ready_in) = view.ready_in_ms {
        parts.push(format!("ready in {}", duration(ready_in)));
    }
    let running = view
        .processes
        .iter()
        .filter(|process| process.is_running())
        .count();
    if running != view.processes.len() {
        parts.push(format!(
            "{running} of {} processes running",
            view.processes.len()
        ));
    }
    format!("{}  {}", view.session, parts.join(" · "))
}

fn process_row(process: &ProcessView) -> [String; 4] {
    let state = match &process.state {
        ProcessStateView::Running => "running".to_owned(),
        ProcessStateView::Crashed {
            status,
            restart_in_ms,
            ..
        } => format!(
            "crashed ({status}), starts again in {}",
            duration(*restart_in_ms)
        ),
        ProcessStateView::GaveUp { status, .. } => format!("gave up ({status})"),
        ProcessStateView::Stopped => "stopped".to_owned(),
    };
    [
        process.name.clone(),
        state,
        format!(":{}", process.port),
        process.command.clone().unwrap_or_else(|| NONE.to_owned()),
    ]
}

fn database(database: Option<&DatabaseView>) -> Vec<String> {
    let Some(database) = database else {
        return vec!["none: the config gives the session no database".to_owned()];
    };
    let name = database.name.clone().unwrap_or_else(|| NONE.to_owned());
    let engine = database.engine.map(DatabaseEngine::as_str);
    let server = match (engine, &database.server) {
        (Some(engine), Some(server)) => format!("{engine} · {server}"),
        (Some(engine), None) => engine.to_owned(),
        (None, Some(server)) => server.clone(),
        (None, None) => NONE.to_owned(),
    };
    let then = database
        .after
        .as_ref()
        .map(|after| format!(", then {after}"))
        .unwrap_or_default();
    let mode = match (database.mode, &database.source) {
        (Some(DatabaseModeView::Clone), Some(source)) => format!("clone of {source}{then}"),
        (Some(DatabaseModeView::Shared), _) => {
            format!("shared: the main checkout's database {name}; migrations here change it")
        }
        (Some(mode), _) => format!("{}{then}", mode.as_str()),
        (None, _) => NONE.to_owned(),
    };
    let owner = if database.is_owned {
        "created by Dailies; cutting the session removes it"
    } else {
        "not created by Dailies; cutting the session leaves it"
    };
    output::table(
        ["NAME", "VALUE"],
        &[
            ["name".to_owned(), name],
            ["server".to_owned(), server],
            ["mode".to_owned(), mode],
            ["owner".to_owned(), owner.to_owned()],
        ],
    )
    .into_iter()
    .skip(1)
    .collect()
}

fn env_values(env: &EnvValuesView) -> Vec<String> {
    let rows: Vec<[String; 3]> = env
        .values
        .iter()
        .map(|value| {
            [
                value.key.clone(),
                value.session.clone().unwrap_or_else(|| NONE.to_owned()),
                value
                    .main_checkout
                    .clone()
                    .unwrap_or_else(|| NONE.to_owned()),
            ]
        })
        .collect();
    output::table(["KEY", "THIS SESSION", "MAIN CHECKOUT"], &rows)
}

fn setup(steps: &[SetupStepView], ready_in_ms: Option<u64>) -> Vec<String> {
    if steps.is_empty() {
        return vec![
            "no recorded steps: the session was set up before Dailies recorded them".to_owned(),
        ];
    }
    let mut lines = Vec::new();
    for step in steps {
        let took = step.duration_ms.map(duration).unwrap_or_default();
        let (mark, error) = match &step.outcome {
            SetupStepOutcome::Done => ("done", None),
            SetupStepOutcome::Running => ("...", None),
            SetupStepOutcome::Failed { error } => ("FAIL", Some(error)),
        };
        lines.push(
            format!("{mark:<4}  {:<40}  {took}", step.label)
                .trim_end()
                .to_owned(),
        );
        if !step.detail.is_empty() {
            lines.push(format!("      {}", step.detail));
        }
        if let Some(error) = error {
            lines.extend(error.lines().map(|line| format!("      {line}")));
        }
    }
    if let Some(ready_in) = ready_in_ms {
        lines.push(format!("ready in {}", duration(ready_in)));
    }
    lines
}

/// `120 ms`, `2.4 s`, `21 s`, `3 min 5 s`.
fn duration(millis: u64) -> String {
    match millis {
        0..1_000 => format!("{millis} ms"),
        1_000..10_000 => format!("{}.{} s", millis / 1_000, millis % 1_000 / 100),
        10_000..60_000 => format!("{} s", millis / 1_000),
        _ => format!("{} min {} s", millis / 60_000, millis % 60_000 / 1_000),
    }
}

fn indent(lines: Vec<String>) -> impl Iterator<Item = String> {
    lines.into_iter().map(|line| format!("  {line}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_as_people_say_them() {
        assert_eq!(duration(120), "120 ms");
        assert_eq!(duration(2_450), "2.4 s");
        assert_eq!(duration(21_300), "21 s");
        assert_eq!(duration(185_000), "3 min 5 s");
    }
}
