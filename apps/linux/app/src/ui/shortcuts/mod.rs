//! Keyboard Shortcuts: the list of every shortcut the app has, which where each is bound
//! reads, and the window that shows it.

#[cfg(test)]
mod keys_tests;
mod list;
mod shortcuts_window;

pub use self::list::{
    Binding, SHORTCUTS, add_window_shortcuts, all, capture_controller, find,
    set_application_accels, show_shortcut,
};
pub use self::shortcuts_window::shortcuts_window;
