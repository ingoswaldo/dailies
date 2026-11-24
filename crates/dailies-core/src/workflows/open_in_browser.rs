//! Open a URL in the user's browser (EN-7), as the browser setting says: a worktree
//! session's session URL, or a project's main checkout URL. Only a running worktree session
//! with a route has something serving its session URL, so any other is refused. The main
//! checkout URL is the user's own setup: Dailies never runs the main checkout (ADR-0004), so
//! it opens it without checking that anything serves it. A single session has no session
//! URL, so it opens its project's main checkout URL.

use dailies_domain::naming::{ProjectName, SessionRef};
use dailies_domain::session::{ResourceKind, SetupState};
use dailies_domain::session_url::SessionHost;

use crate::api::{ApiError, ErrorKind};
use crate::app::Core;
use crate::platform::BrowserError;
use crate::store::{ProjectRow, SessionEntry, SessionRecord};
use crate::view_models::BrowserOpenedView;

/// Opens the URL of the session `reference` names: a worktree session's session URL, or a
/// single session's main checkout URL.
pub(crate) async fn session(
    core: &Core,
    reference: &SessionRef,
) -> Result<BrowserOpenedView, ApiError> {
    let url = match core.entry(reference).await? {
        SessionEntry::Worktree(record) => session_url(core, reference, &record)?,
        SessionEntry::Single(row) => main_checkout_url(&row.project).map_err(|refusal| {
            ApiError::invalid(format!(
                "{reference} is a single session, which opens its project's main checkout \
                 URL, but {refusal}"
            ))
        })?,
    };
    open(core, url).await
}

/// Opens the main checkout URL of the project `name` names.
pub(crate) async fn main_checkout(
    core: &Core,
    name: &ProjectName,
) -> Result<BrowserOpenedView, ApiError> {
    let project = {
        let lookup = name.clone();
        core.store
            .run(move |store| store.project_by_name(&lookup))
            .await?
            .ok_or_else(|| ApiError::not_found(format!("there is no project {name}")))?
    };
    let url = main_checkout_url(&project).map_err(ApiError::invalid)?;
    open(core, url).await
}

/// The session URL of the worktree session `record`, refused unless it is running with a
/// route.
fn session_url(
    core: &Core,
    reference: &SessionRef,
    record: &SessionRecord,
) -> Result<String, ApiError> {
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
    Ok(url)
}

/// The main checkout URL of `project`, or why it has none and how to set one.
fn main_checkout_url(project: &ProjectRow) -> Result<String, String> {
    let name = &project.name;
    project
        .main_checkout_url
        .as_ref()
        .map(ToString::to_string)
        .ok_or_else(|| {
            format!(
                "{name} has no main checkout URL: set where your own setup serves it with \
                 `dailies project url {name} <url>`"
            )
        })
}

/// Opens `url` in the browser the browser setting names.
async fn open(core: &Core, url: String) -> Result<BrowserOpenedView, ApiError> {
    let browser = core.stored_settings().await?.browser;
    core.platform
        .open_url(&core.host_env, browser, &url)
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
    Ok(BrowserOpenedView { url })
}
