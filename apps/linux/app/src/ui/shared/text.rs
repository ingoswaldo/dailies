//! What dialogs say under their fields: a label shown only with text, and the accessible
//! description that lets a screen reader read it with its field.

use gtk::prelude::*;

/// Shows `text` in `label`, or hides it.
pub fn show(label: &gtk::Label, text: Option<&str>) {
    label.set_label(text.unwrap_or_default());
    label.set_visible(text.is_some());
}

/// Gives `widget` `text` as its accessible description, so a screen reader reads what the
/// core says of what it shows, such as why it refuses it.
pub fn describe(widget: &impl IsA<gtk::Accessible>, text: Option<&str>) {
    match text {
        Some(text) => {
            widget.update_property(&[gtk::accessible::Property::Description(text)]);
        }
        None => widget.reset_property(gtk::AccessibleProperty::Description),
    }
}
