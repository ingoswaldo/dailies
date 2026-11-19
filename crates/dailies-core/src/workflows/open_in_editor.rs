//! Open a checkout, or a file or folder inside it, in the user's editor (RV-3), as the
//! editor setting says. A session's checkout is its own: a worktree session's worktree, a
//! single session's main checkout; a project's is its main checkout, which the editor only
//! reads (ADR-0004). The session's status doesn't matter, but its checkout must exist.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use dailies_domain::checkout_path::CheckoutPath;
use dailies_domain::naming::{NameError, ProjectName, SessionRef};
use dailies_domain::session::SetupState;
use dailies_domain::settings::{Editor, EditorSetting, one_of};
use tracing::info;

use crate::api::{ApiError, ErrorKind};
use crate::app::Core;
use crate::apps;
use crate::store::SessionEntry;
use crate::view_models::{EditorOpenedView, KnownAppView};

/// Whose checkout to open: `<project>` or `<project>/<slug>`.
#[derive(Debug, Clone)]
pub(crate) enum EditorTarget {
    /// The project's main checkout.
    Project(ProjectName),
    /// The session's own checkout.
    Session(SessionRef),
}

impl FromStr for EditorTarget {
    type Err = NameError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.contains('/') {
            text.parse().map(Self::Session)
        } else {
            text.parse().map(Self::Project)
        }
    }
}

/// Opens the checkout `target` names, or `path` inside it, in the editor. Everything is
/// checked before the editor starts, so a refusal opens nothing.
pub(crate) async fn run(
    core: &Core,
    target: &EditorTarget,
    path: Option<&CheckoutPath>,
) -> Result<EditorOpenedView, ApiError> {
    let checkout = checkout(core, target).await?;
    let opened = match path {
        None => checkout.clone(),
        Some(path) => inside(&checkout, path).await?,
    };
    let editor = editor(core).await?;
    // The checkout first, so editors that take a folder and a file show the file in the
    // checkout's window.
    let mut arguments: Vec<&OsStr> = vec![checkout.as_os_str()];
    if opened != checkout {
        arguments.push(opened.as_os_str());
    }
    apps::open_in(&core.host_env, editor.bundle_id(), &arguments)
        .await
        .map_err(|error| {
            ApiError::failed(
                format!("could not open {} in {editor}", opened.display()),
                &error,
            )
        })?;
    info!(opened = %opened.display(), editor = editor.key(), "opened in the editor");
    Ok(EditorOpenedView {
        editor: KnownAppView::from(editor),
        checkout,
        opened,
    })
}

/// The folder of the checkout `target` names, refused when it doesn't exist.
async fn checkout(core: &Core, target: &EditorTarget) -> Result<PathBuf, ApiError> {
    let (dir, missing) = match target {
        EditorTarget::Project(name) => {
            let lookup = name.clone();
            let project = core
                .store
                .run(move |store| store.project_by_name(&lookup))
                .await?
                .ok_or_else(|| ApiError::not_found(format!("there is no project {name}")))?;
            let missing = format!(
                "the main checkout of {name}, {}, is missing",
                project.path.display()
            );
            (project.path, missing)
        }
        EditorTarget::Session(reference) => match core.entry(reference).await? {
            SessionEntry::Worktree(record) => {
                let row = record.row;
                let missing = if row.setup == SetupState::Creating {
                    format!("{reference} is still being set up, and its worktree doesn't exist yet")
                } else {
                    format!(
                        "the worktree of {reference}, {}, is gone{}",
                        row.worktree.display(),
                        row.broken
                            .map(|why| format!(" ({reference} is broken: {why})"))
                            .unwrap_or_default()
                    )
                };
                (row.worktree, missing)
            }
            SessionEntry::Single(row) => {
                let missing = format!(
                    "the main checkout of {}, {}, is missing",
                    row.project.name,
                    row.project.path.display()
                );
                (row.project.path, missing)
            }
        },
    };
    if tokio::fs::metadata(&dir)
        .await
        .is_ok_and(|metadata| metadata.is_dir())
    {
        Ok(dir)
    } else {
        Err(ApiError::invalid(format!(
            "{missing}, so it can't open in the editor"
        )))
    }
}

/// `path` inside `checkout`, refused when it doesn't exist or a symlink leads it out.
async fn inside(checkout: &Path, path: &CheckoutPath) -> Result<PathBuf, ApiError> {
    let joined = checkout.join(path.as_path());
    let real = match tokio::fs::canonicalize(&joined).await {
        Ok(real) => real,
        // `src/app.php/x` is not a directory: the path names nothing.
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Err(ApiError::invalid(format!(
                "`{path}` doesn't exist in {}",
                checkout.display()
            )));
        }
        Err(error) => {
            return Err(ApiError::invalid(format!(
                "`{path}` in {} can't be opened: {error}",
                checkout.display()
            )));
        }
    };
    let real_checkout = tokio::fs::canonicalize(checkout).await.map_err(|error| {
        ApiError::failed(format!("could not read {}", checkout.display()), &error)
    })?;
    if !real.starts_with(&real_checkout) {
        return Err(ApiError::invalid(format!(
            "`{path}` leads out of the checkout through a symlink, to {}",
            real.display()
        )));
    }
    Ok(joined)
}

/// The editor to open in: the chosen one, if installed, or else the first detected one.
/// Never falls back from a chosen editor to another.
async fn editor(core: &Core) -> Result<Editor, ApiError> {
    match core.stored_settings().await?.editor {
        EditorSetting::Chosen(editor) => {
            if apps::may_be_installed(&core.host_env, editor.bundle_id()).await {
                Ok(editor)
            } else {
                Err(ApiError::new(
                    ErrorKind::Failed,
                    format!(
                        "{editor} isn't installed: install it, or choose another editor with \
                         `dailies settings editor`"
                    ),
                ))
            }
        }
        EditorSetting::FirstDetected => core.first_detected_editor().await.ok_or_else(|| {
            ApiError::new(
                ErrorKind::Failed,
                format!(
                    "no editor found: install {}, or choose one with `dailies settings editor`",
                    one_of(&Editor::ALL.map(Editor::name))
                ),
            )
        }),
    }
}
