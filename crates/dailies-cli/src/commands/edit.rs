//! `dailies edit <project>[/<slug>] [<path>]`.

use crate::output;

/// `dailies edit`: a checkout, or a path inside it, in the editor (RV-3).
pub(crate) fn run(target: &str, path: Option<&str>) -> anyhow::Result<()> {
    let opened = super::client()?.open_in_editor(target, path)?;
    output::line(&format!(
        "Opened {} in {}",
        output::shown_path(&opened.opened),
        opened.editor.name
    ))?;
    Ok(())
}
