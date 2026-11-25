//! The main window.

#[expect(
    clippy::module_inception,
    reason = "each widget's file is named after it (.ai/rules/linux-structure.md)"
)]
mod window;

pub use self::window::DailiesWindow;
