//! Add project (architecture §4.13): a folder chooser, then the dialog with the core's
//! project preview of the folder.

mod add_project_dialog;
mod folder_chooser;
mod project_preview;

pub use self::add_project_dialog::AddProjectDialog;
pub use self::folder_chooser::choose_folder;
pub use self::project_preview::ProjectPreview;
