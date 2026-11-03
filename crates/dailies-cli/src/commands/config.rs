//! `dailies config …`.

use std::io::{self, Write};

/// `dailies config show <project>`: the effective config, as the host reads it.
pub(crate) fn show(project: &str) -> anyhow::Result<()> {
    let config = super::client()?.config(project)?;
    io::stdout().lock().write_all(config.text.as_bytes())?;
    Ok(())
}
