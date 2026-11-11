//! `dailies project …`.

use std::path::Path;

use crate::output;

/// `dailies project add <path> [--url <url>]`.
pub(crate) fn add(path: &Path, url: Option<&str>) -> anyhow::Result<()> {
    let project = super::client()?.add_project(path, url)?;
    output::line(&format!(
        "Added the project {} ({})",
        project.name,
        project.path.display()
    ))?;
    if let Some(url) = &project.main_checkout_url {
        output::line(&format!("  main checkout URL  {url}"))?;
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
