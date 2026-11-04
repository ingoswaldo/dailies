//! `dailies logs <project>/<slug> [process] [--follow]` (EN-9).

use std::thread;
use std::time::Duration;

use dailies_core::client::ControlClient;
use dailies_core::view_models::{LogLineView, LogSource, LogsView};

use crate::output;

/// How often `--follow` asks the host for new lines.
const FOLLOW_EVERY: Duration = Duration::from_millis(250);

/// Prints the logs kept of `process` of `session`, or of all its processes, each line
/// after its process's name. With `follow`, keeps printing new lines until interrupted.
pub(crate) fn run(session: &str, process: Option<&str>, follow: bool) -> anyhow::Result<()> {
    let client = super::client()?;
    let width = match process {
        Some(_) => None,
        None => Some(name_width(&client, session)?),
    };
    let mut logs = client.logs(session, process, None)?;
    loop {
        print(&logs, width)?;
        if !follow {
            return Ok(());
        }
        thread::sleep(FOLLOW_EVERY);
        logs = client.logs(session, process, Some(logs.next))?;
    }
}

/// The length of the session's longest process name, so the lines line up.
fn name_width(client: &ControlClient, session: &str) -> anyhow::Result<usize> {
    let session = client.session(session)?;
    Ok(session
        .processes
        .iter()
        .map(|process| process.name.len())
        .max()
        .unwrap_or_default())
}

/// Prints each line, after its process's name when `width` is set.
fn print(logs: &LogsView, width: Option<usize>) -> std::io::Result<()> {
    for line in &logs.lines {
        let text = text(line);
        match width {
            Some(width) => output::line(&format!("{:<width$} | {text}", line.process))?,
            None => output::line(&text)?,
        }
    }
    Ok(())
}

/// The line as it shows: Dailies' own notes are marked as such.
fn text(line: &LogLineView) -> String {
    match line.source {
        LogSource::Process => line.text.clone(),
        LogSource::Dailies => format!("[dailies] {}", line.text),
    }
}
