//! `dailies project …`.

use std::path::Path;

use crate::output;

/// `dailies project add <path>`.
pub(crate) fn add(path: &Path) -> anyhow::Result<()> {
    let project = super::client()?.add_project(path, None)?;
    output::line(&format!(
        "Added the project {} ({})",
        project.name,
        project.path.display()
    ))?;
    Ok(())
}
