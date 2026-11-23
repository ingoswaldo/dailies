//! `dailies project …`.

use std::path::Path;

use dailies_core::api::ProjectChoices;

use crate::output;

/// `dailies project add <path> [--name <name>] [--stack <stack>] [--default-mode <mode>]
/// [--url <url>]`.
pub(crate) fn add(path: &Path, choices: ProjectChoices) -> anyhow::Result<()> {
    let added = super::client()?.add_project(path, choices)?;
    let project = &added.project;
    output::line(&format!(
        "Added the project {} ({})",
        project.name,
        project.path.display()
    ))?;
    if let Some(url) = &project.main_checkout_url {
        output::line(&format!("  main checkout URL  {url}"))?;
    }
    if let Some(file) = &added.written_file {
        output::line(&format!("Wrote {}", file.display()))?;
    }
    if let Some(note) = &added.note {
        output::note(&format!("note: {note}"))?;
    }
    Ok(())
}

/// `dailies project url <project> <url>`, or `--clear` when `url` is `None`.
pub(crate) fn url(project: &str, url: Option<&str>) -> anyhow::Result<()> {
    let project = super::client()?.set_main_checkout_url(project, url)?;
    match &project.main_checkout_url {
        Some(url) => output::line(&format!(
            "The main checkout of {} is served at {url}",
            project.name
        )),
        None => output::line(&format!(
            "Cleared the main checkout URL of {}",
            project.name
        )),
    }?;
    Ok(())
}

/// `dailies project remove <project>`: Dailies forgets it; its folder stays on disk.
pub(crate) fn remove(project: &str) -> anyhow::Result<()> {
    let project = super::client()?.remove_project(project)?;
    output::line(&format!(
        "Removed the project {}; {} stays on disk",
        project.name,
        project.path.display()
    ))?;
    Ok(())
}

/// `dailies project list`: each project with its stack preset, main checkout, the main
/// checkout's current branch and its URL.
pub(crate) fn list() -> anyhow::Result<()> {
    let overview = super::client()?.overview()?;
    if overview.projects.is_empty() {
        output::line("No projects.")?;
        return Ok(());
    }
    let none = || "-".to_owned();
    let rows: Vec<[String; 5]> = overview
        .projects
        .iter()
        .map(|project| {
            let main = &project.main_checkout;
            [
                project.name.clone(),
                project.preset.clone().unwrap_or_else(none),
                main.path.display().to_string(),
                main.branch
                    .clone()
                    .or_else(|| main.problem.clone())
                    .unwrap_or_else(none),
                main.url.clone().unwrap_or_else(none),
            ]
        })
        .collect();
    for line in output::table(["NAME", "PRESET", "PATH", "BRANCH", "URL"], &rows) {
        output::line(&line)?;
    }
    Ok(())
}
