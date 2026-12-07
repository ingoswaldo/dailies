//! Keyboard Shortcuts (Ctrl+?), the main window's help overlay: every shortcut in
//! [`SHORTCUTS`], in its groups. Built from the list rather than from a template, so it
//! shows the keys the app binds.

use super::SHORTCUTS;

/// Keyboard Shortcuts, listing every shortcut the app has.
pub fn shortcuts_window() -> gtk::ShortcutsWindow {
    let section = gtk::ShortcutsSection::builder()
        .section_name("shortcuts")
        .build();
    for group in SHORTCUTS {
        let shown = gtk::ShortcutsGroup::builder().title(group.title).build();
        for shortcut in group.shortcuts {
            shown.add_shortcut(
                &gtk::ShortcutsShortcut::builder()
                    .title(shortcut.title)
                    .accelerator(shortcut.accelerator)
                    .build(),
            );
        }
        section.add_group(&shown);
    }
    let window = gtk::ShortcutsWindow::builder().modal(true).build();
    window.add_section(&section);
    window
}
