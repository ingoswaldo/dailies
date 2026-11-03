//! `dailies open <project>/<slug>`.

use crate::output;

/// `dailies open`: the session URL in the browser (EN-7).
pub(crate) fn run(reference: &str) -> anyhow::Result<()> {
    let session = super::client()?.open_session(reference)?;
    if let Some(url) = &session.url {
        output::line(&format!("Opened {url}"))?;
    }
    Ok(())
}
