//! The folder chooser Add project opens first, and again from its dialog.

use std::path::PathBuf;

use gtk::prelude::*;
use gtk::{gio, glib};
use tracing::warn;

/// The folder the user chooses in the folder chooser over `widget`'s window, starting in
/// their home folder; `None` when they cancel it.
pub async fn choose_folder(widget: &impl IsA<gtk::Widget>) -> Option<PathBuf> {
    let window = widget.root().and_downcast::<gtk::Window>();
    let chooser = gtk::FileDialog::builder()
        .title("Choose a git repository")
        .accept_label("Choose")
        .modal(true)
        .initial_folder(&gio::File::for_path(glib::home_dir()))
        .build();
    match chooser.select_folder_future(window.as_ref()).await {
        Ok(folder) => folder.path(),
        Err(error) if error.matches(gtk::DialogError::Dismissed) => None,
        Err(error) => {
            warn!(%error, "could not choose a folder");
            None
        }
    }
}
