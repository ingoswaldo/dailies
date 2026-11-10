//! Open a session's URL in the user's browser (EN-7). Only a running session with a route
//! has something serving its URL, so any other is refused.

use dailies_domain::naming::SessionRef;
use dailies_domain::session::{ResourceKind, SetupState};
use dailies_domain::session_url::SessionHost;

use crate::api::ApiError;
use crate::app::Core;
use crate::browser;
use crate::store::SessionRecord;

/// Opens the URL of the session `reference` names, and returns the session.
pub(crate) async fn run(core: &Core, reference: &SessionRef) -> Result<SessionRecord, ApiError> {
    let lookup = reference.clone();
    let record = core
        .store
        .run(move |store| store.session_record(&lookup))
        .await?
        .ok_or_else(|| ApiError::not_found(format!("there is no session {reference}")))?;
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
    let url = SessionHost::new(&session.project.name, &session.slug).url(core.proxy_port);
    let running =
        session.setup == SetupState::Ready && core.environments().contains_key(&session.id);
    if !running {
        return Err(ApiError::invalid(format!(
            "{reference} isn't running, so nothing serves {url}"
        )));
    }
    browser::open(&core.host_env, &url)
        .await
        .map_err(|error| ApiError::failed(format!("could not open {url}"), &error))?;
    Ok(record)
}
