//! `dailies open <project>[/<slug>]`.

use crate::output;

/// `dailies open`: a session URL, or a main checkout URL, in the browser (EN-7). A target
/// with a `/` names a session, as everywhere `dailies` takes `<project>/<slug>`.
pub(crate) fn run(target: &str) -> anyhow::Result<()> {
    let client = super::client()?;
    let opened = if target.contains('/') {
        client.open_session(target)?
    } else {
        client.open_main_checkout(target)?
    };
    output::line(&format!("Opened {}", opened.url))?;
    Ok(())
}
