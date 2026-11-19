//! Open a session's URL in the user's browser (EN-7), as the browser setting says. Only a
//! running session with a route has something serving its URL, so any other is refused.

use dailies_domain::naming::SessionRef;
use dailies_domain::session::{ResourceKind, SetupState};
use dailies_domain::session_url::SessionHost;

use crate::api::{ApiError, ErrorKind, WorktreeCall};
use crate::app::Core;
use crate::browser::{self, BrowserError};
use crate::store::SessionRecord;

/// Opens the URL of the session `reference` names, and returns the session.
pub(crate) async fn run(core: &Core, reference: &SessionRef) -> Result<SessionRecord, ApiError> {
    let record = core.record_for(reference, WorktreeCall::Open).await?;
    let session = &record.row;
    if !record
        .owned
        .iter()
        .any(|resource| resource.kind == ResourceKind::Route)
    {
        return Err(ApiError::invalid(format!(
            "{reference} has no session URL: none of its processes receives it"
        )));
    }
    let url = SessionHost::new(&session.project.name, &session.slug).url(core.url_port());
    let running =
        session.setup == SetupState::Ready && core.environments().contains_key(&session.id);
    if !running {
        return Err(ApiError::invalid(format!(
            "{reference} isn't running, so nothing serves {url}"
        )));
    }
    let browser = core.stored_settings().await?.browser;
    browser::open(&core.host_env, browser, &url)
        .await
        .map_err(|error| match error {
            BrowserError::NotInstalled(browser) => ApiError::new(
                ErrorKind::Failed,
                format!(
                    "{browser} isn't installed, so it can't open {url}: install it, or choose \
                     another browser with `dailies settings browser`"
                ),
            ),
            BrowserError::Launch(_) => ApiError::failed(format!("could not open {url}"), &error),
        })?;
    Ok(record)
}
