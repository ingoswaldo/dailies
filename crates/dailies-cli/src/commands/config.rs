//! `dailies config …`.

use std::io::{self, Write};

use crate::output;

/// `dailies config show <project>`: the effective config, as the host reads it, and on
/// stderr a note when new worktree sessions won't read the same.
pub(crate) fn show(project: &str) -> anyhow::Result<()> {
    let config = super::client()?.config(project)?;
    io::stdout().lock().write_all(config.text.as_bytes())?;
    if let Some(note) = &config.note {
        output::note(&format!("note: {note}"))?;
    }
    Ok(())
}
