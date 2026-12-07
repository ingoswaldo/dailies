//! Preview adding a project: what Add project would name it, the `.dailies.toml` it would
//! write or find, and the effective config that results. Reads only, so it runs beside
//! other workflows and stores and writes nothing. A folder, name or config the user can fix
//! is a problem in the preview, not an error.

use std::path::Path;

use dailies_domain::config::FILE;
use dailies_domain::config::draft::draft;
use dailies_domain::config::presets::Stack;
use dailies_domain::session::SessionMode;

use super::add_project::{check_folder, check_name, suggested_name};
use super::findings::{self, LARAVEL_MARKER};
use crate::api::{ApiError, Chain, ErrorKind};
use crate::app::Core;
use crate::config;
use crate::view_models::{ConfigFileView, ProjectPreviewView};

pub(crate) async fn run(
    core: &Core,
    path: &Path,
    name: Option<&str>,
    stack: Option<Stack>,
    mode: SessionMode,
) -> Result<ProjectPreviewView, ApiError> {
    let mut preview = ProjectPreviewView {
        path: path.to_owned(),
        ..ProjectPreviewView::default()
    };
    let path = match check_folder(core, path).await {
        Ok(path) => path,
        Err(error) => {
            preview.folder_problem = Some(problem(error)?);
            return Ok(preview);
        }
    };
    preview.path.clone_from(&path);
    preview.suggested_name = Some(suggested_name(core, &path).await?.to_string());
    if let Some(name) = name {
        preview.name_problem = check_name(core, name)
            .await
            .err()
            .map(problem)
            .transpose()?;
    }

    let shown_failed = |error: &config::ConfigError| Chain(error).to_string();
    let top_level = match config::file_names(&path).await {
        Ok(names) => names,
        Err(error) => {
            preview.folder_problem = Some(shown_failed(&error));
            return Ok(preview);
        }
    };
    let suggested = top_level.contains(LARAVEL_MARKER).then_some(Stack::Laravel);
    preview.suggested_stack = suggested.map(|stack| stack.to_string());

    let file_path = path.join(FILE);
    let file = match config::read_text(&file_path).await {
        Ok(Some(text)) => ConfigFileView {
            text,
            is_existing: true,
        },
        Ok(None) => ConfigFileView {
            text: draft(stack, mode),
            is_existing: false,
        },
        Err(error) => {
            preview.config_problem = Some(shown_failed(&error));
            return Ok(preview);
        }
    };
    let effective = match config::parse_layer(&file_path, &file.text) {
        Ok(layer) => config::load_over(layer, &path, &path).await,
        Err(error) => Err(error),
    };
    match effective {
        Ok(config) => {
            preview.effective_config = Some(config.to_string());
            preview.findings = findings::findings(&config, suggested, &path, &top_level).await;
        }
        Err(error) => preview.config_problem = Some(shown_failed(&error)),
    }
    preview.config_file = Some(file);
    Ok(preview)
}

/// The message of a refusal the user can fix; any other failure stays an error.
fn problem(error: ApiError) -> Result<String, ApiError> {
    match error.kind {
        ErrorKind::Invalid | ErrorKind::Conflict => Ok(error.message),
        _ => Err(error),
    }
}
