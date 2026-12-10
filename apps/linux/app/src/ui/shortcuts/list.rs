//! Every keyboard shortcut the app has, in the groups Keyboard Shortcuts shows them in.
//! Where each one is bound reads it from here too, so the list and the keys can't drift
//! apart.

use gtk::gio;
use gtk::prelude::*;

/// Where a shortcut is bound, which decides where it works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    /// The application's accelerators, which work in every window, even from inside a
    /// terminal: GTK catches them on the way down to the focused widget.
    Application,
    /// The main window's, while the keyboard focus isn't in a terminal, which takes the
    /// keys first: agent CLIs and shells use them (Ctrl+N is the next line in history,
    /// Ctrl+W deletes a word).
    Window,
    /// The main window's, caught on the way down to the focused widget, so they work even
    /// from inside a terminal: keys its programs don't use.
    WindowCapture,
    /// The Agent tab's, caught on the way down, so they work from inside its terminals.
    AgentTab,
    /// Each terminal's, caught on the way down, so the terminal never sends them to its
    /// program.
    Terminal,
}

/// A keyboard shortcut: what it does, its keys and the action they activate.
#[derive(Debug)]
pub struct Shortcut {
    /// What it does, as Keyboard Shortcuts lists it.
    pub title: &'static str,
    /// Its keys, in GTK's accelerator syntax (`<Control><Alt>k`).
    pub accelerator: &'static str,
    /// The action it activates.
    pub action: &'static str,
    /// The action's string target, if it takes one.
    pub target: Option<&'static str>,
    pub binding: Binding,
}

/// Shortcuts listed under one heading.
#[derive(Debug)]
pub struct ShortcutGroup {
    pub title: &'static str,
    pub shortcuts: &'static [Shortcut],
}

/// Every shortcut, grouped as Keyboard Shortcuts lists them.
pub const SHORTCUTS: &[ShortcutGroup] = &[
    ShortcutGroup {
        title: "General",
        shortcuts: &[
            Shortcut {
                title: "New session",
                accelerator: "<Control>n",
                action: "win.new-session",
                target: None,
                binding: Binding::Window,
            },
            Shortcut {
                title: "Settings",
                accelerator: "<Control>comma",
                action: "win.settings",
                target: None,
                binding: Binding::WindowCapture,
            },
            Shortcut {
                title: "Keyboard shortcuts",
                accelerator: "<Control>question",
                action: "win.show-help-overlay",
                target: None,
                binding: Binding::Window,
            },
            Shortcut {
                title: "Close the window",
                accelerator: "<Control>w",
                action: "window.close",
                target: None,
                binding: Binding::Window,
            },
            Shortcut {
                title: "Quit",
                accelerator: "<Control>q",
                action: "app.quit",
                target: None,
                binding: Binding::Application,
            },
        ],
    },
    // The selected session's outcomes are Ctrl+Alt and a letter, as ⌥⌘ and a letter on
    // macOS. Cut is Ctrl+Alt+X, not macOS's ⌥⌘⌫: Ctrl+Alt+Backspace kills the X server where
    // it is enabled.
    ShortcutGroup {
        title: "Session",
        shortcuts: &[
            Shortcut {
                title: "Keep the session",
                accelerator: "<Control><Alt>k",
                action: "win.keep-session",
                target: None,
                binding: Binding::WindowCapture,
            },
            Shortcut {
                title: "Stop the session",
                accelerator: "<Control><Alt>s",
                action: "win.stop-session",
                target: None,
                binding: Binding::WindowCapture,
            },
            Shortcut {
                title: "Start the session",
                accelerator: "<Control><Alt>r",
                action: "win.start-session",
                target: None,
                binding: Binding::WindowCapture,
            },
            Shortcut {
                title: "Cut the session",
                accelerator: "<Control><Alt>x",
                action: "win.cut-session",
                target: None,
                binding: Binding::WindowCapture,
            },
            Shortcut {
                title: "End the session",
                accelerator: "<Control><Alt>e",
                action: "win.end-session",
                target: None,
                binding: Binding::WindowCapture,
            },
            Shortcut {
                title: "Show or hide the shell",
                accelerator: "<Control>grave",
                action: "shell.toggle",
                target: None,
                binding: Binding::AgentTab,
            },
        ],
    },
    // The agent's terminal and the session shell, as GNOME's terminals copy and paste:
    // Ctrl+C stays the program's, which it interrupts.
    ShortcutGroup {
        title: "Terminal",
        shortcuts: &[
            Shortcut {
                title: "Copy the selection",
                accelerator: "<Control><Shift>c",
                action: "terminal.copy",
                target: None,
                binding: Binding::Terminal,
            },
            Shortcut {
                title: "Paste",
                accelerator: "<Control><Shift>v",
                action: "terminal.paste",
                target: None,
                binding: Binding::Terminal,
            },
        ],
    },
    // The selected session's tabs, as GNOME's tabbed apps switch tabs.
    ShortcutGroup {
        title: "Tabs",
        shortcuts: &[
            Shortcut {
                title: "Agent",
                accelerator: "<Alt>1",
                action: "win.session-tab",
                target: Some("agent"),
                binding: Binding::WindowCapture,
            },
            Shortcut {
                title: "Changes",
                accelerator: "<Alt>2",
                action: "win.session-tab",
                target: Some("changes"),
                binding: Binding::WindowCapture,
            },
            Shortcut {
                title: "Environment",
                accelerator: "<Alt>3",
                action: "win.session-tab",
                target: Some("environment"),
                binding: Binding::WindowCapture,
            },
        ],
    },
];

impl Shortcut {
    /// Its keys as a tooltip names them: `Ctrl+Alt+K`.
    pub fn label(&self) -> String {
        let (modifiers, key) = self.keys();
        let mut words: Vec<&str> = modifiers
            .iter()
            .map(|modifier| match *modifier {
                "Control" => "Ctrl",
                other => other,
            })
            .collect();
        let key = key_label(key);
        words.push(&key);
        words.join("+")
    }

    /// Its keys as a screen reader names them, in ARIA's `key-shortcuts` form:
    /// `Control+Alt+K`.
    pub fn key_shortcuts(&self) -> String {
        let (modifiers, key) = self.keys();
        let mut words: Vec<&str> = modifiers;
        let key = if key.chars().count() == 1 {
            key.to_uppercase()
        } else {
            key.to_owned()
        };
        words.push(&key);
        words.join("+")
    }

    /// Its modifiers as the accelerator names them (`Control`, `Alt`), and its key's name.
    fn keys(&self) -> (Vec<&'static str>, &'static str) {
        let mut modifiers = Vec::new();
        let mut rest = self.accelerator;
        while let Some(after) = rest.strip_prefix('<') {
            let (modifier, after) = after
                .split_once('>')
                .expect("a shortcut's modifier ends with >");
            modifiers.push(modifier);
            rest = after;
        }
        (modifiers, rest)
    }

    /// It as a GTK shortcut, for a shortcut controller or a widget class.
    pub fn to_gtk(&self) -> gtk::Shortcut {
        let trigger = gtk::ShortcutTrigger::parse_string(self.accelerator)
            .unwrap_or_else(|| panic!("{} is a GTK accelerator", self.accelerator));
        let shortcut = gtk::Shortcut::new(Some(trigger), Some(gtk::NamedAction::new(self.action)));
        if let Some(target) = self.target {
            shortcut.set_arguments(Some(&target.to_variant()));
        }
        shortcut
    }
}

/// Every shortcut, group after group.
pub fn all() -> impl Iterator<Item = &'static Shortcut> {
    SHORTCUTS.iter().flat_map(|group| group.shortcuts)
}

/// Every shortcut bound by `binding`.
pub fn bound_by(binding: Binding) -> impl Iterator<Item = &'static Shortcut> {
    all().filter(move |shortcut| shortcut.binding == binding)
}

/// The shortcut that activates `action` with `target`, if one does.
pub fn find(action: &str, target: Option<&str>) -> Option<&'static Shortcut> {
    all().find(|shortcut| shortcut.action == action && shortcut.target == target)
}

/// The shortcuts bound by `binding`, caught on the way down to the focused widget, so they
/// work even from inside a terminal, which would take the keys otherwise.
pub fn capture_controller(binding: Binding) -> gtk::ShortcutController {
    let controller = gtk::ShortcutController::new();
    controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    for shortcut in bound_by(binding) {
        controller.add_shortcut(shortcut.to_gtk());
    }
    controller
}

/// Binds the main window's shortcuts on `window`: those it catches on the way down to the
/// focused widget, and those it leaves to a focused terminal.
pub fn add_window_shortcuts(window: &impl IsA<gtk::Widget>) {
    window.add_controller(capture_controller(Binding::WindowCapture));
    let controller = gtk::ShortcutController::new();
    for shortcut in bound_by(Binding::Window) {
        controller.add_shortcut(shortcut.to_gtk());
    }
    window.add_controller(controller);
}

/// Sets the application's accelerators on `application`.
pub fn set_application_accels(application: &impl IsA<gtk::Application>) {
    for shortcut in bound_by(Binding::Application) {
        let target = shortcut.target.map(ToVariant::to_variant);
        let action = gio::Action::print_detailed_name(shortcut.action, target.as_ref());
        application.set_accels_for_action(&action, &[shortcut.accelerator]);
    }
}

/// Names the shortcut that activates `action` on `widget`: in its tooltip, after
/// `tooltip`, and to a screen reader. Without one, its tooltip is `tooltip`.
pub fn show_shortcut(widget: &impl IsA<gtk::Widget>, tooltip: &str, action: &str) {
    let Some(shortcut) = find(action, None) else {
        widget.set_tooltip_text(Some(tooltip));
        return;
    };
    widget.set_tooltip_text(Some(&format!("{tooltip} ({})", shortcut.label())));
    let widget = widget.upcast_ref::<gtk::Widget>();
    widget.update_property(&[gtk::accessible::Property::KeyShortcuts(
        &shortcut.key_shortcuts(),
    )]);
}

/// How a key reads on its keycap: `k` is `K`, `comma` is `,`.
fn key_label(name: &str) -> String {
    match name {
        "comma" => ",".to_owned(),
        "grave" => "`".to_owned(),
        "question" => "?".to_owned(),
        other => other.to_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Binding, SHORTCUTS, Shortcut, bound_by, find};

    #[test]
    fn it_lists_every_shortcut_the_app_has_grouped() {
        let listed: Vec<(&str, Vec<(&str, String)>)> = SHORTCUTS
            .iter()
            .map(|group| {
                let shortcuts = group
                    .shortcuts
                    .iter()
                    .map(|shortcut| (shortcut.title, shortcut.label()))
                    .collect();
                (group.title, shortcuts)
            })
            .collect();
        let expected: Vec<(&str, Vec<(&str, String)>)> = vec![
            (
                "General",
                vec![
                    ("New session", "Ctrl+N".into()),
                    ("Settings", "Ctrl+,".into()),
                    ("Keyboard shortcuts", "Ctrl+?".into()),
                    ("Close the window", "Ctrl+W".into()),
                    ("Quit", "Ctrl+Q".into()),
                ],
            ),
            (
                "Session",
                vec![
                    ("Keep the session", "Ctrl+Alt+K".into()),
                    ("Stop the session", "Ctrl+Alt+S".into()),
                    ("Start the session", "Ctrl+Alt+R".into()),
                    ("Cut the session", "Ctrl+Alt+X".into()),
                    ("End the session", "Ctrl+Alt+E".into()),
                    ("Show or hide the shell", "Ctrl+`".into()),
                ],
            ),
            (
                "Terminal",
                vec![
                    ("Copy the selection", "Ctrl+Shift+C".into()),
                    ("Paste", "Ctrl+Shift+V".into()),
                ],
            ),
            (
                "Tabs",
                vec![
                    ("Agent", "Alt+1".into()),
                    ("Changes", "Alt+2".into()),
                    ("Environment", "Alt+3".into()),
                ],
            ),
        ];
        assert_eq!(listed, expected);
    }

    /// Agent CLIs and shells use Ctrl+N (next in history), Ctrl+W (delete a word) and
    /// Ctrl+? (some terminals send it as Delete, or readline's undo), so a terminal with the
    /// focus keeps them; the window's other shortcuts are caught before it.
    #[test]
    fn a_terminal_keeps_only_the_keys_its_programs_use() {
        let labels = |binding| bound_by(binding).map(Shortcut::label).collect::<Vec<_>>();
        assert_eq!(labels(Binding::Window), ["Ctrl+N", "Ctrl+?", "Ctrl+W"]);
        assert_eq!(
            labels(Binding::WindowCapture),
            [
                "Ctrl+,",
                "Ctrl+Alt+K",
                "Ctrl+Alt+S",
                "Ctrl+Alt+R",
                "Ctrl+Alt+X",
                "Ctrl+Alt+E",
                "Alt+1",
                "Alt+2",
                "Alt+3",
            ]
        );
        assert_eq!(labels(Binding::Application), ["Ctrl+Q"]);
    }

    #[test]
    fn a_screen_reader_names_a_shortcut_as_aria_does() {
        let named = [
            ("win.keep-session", None),
            ("win.session-tab", Some("changes")),
            ("shell.toggle", None),
            ("terminal.copy", None),
        ]
        .map(|(action, target)| find(action, target).map(Shortcut::key_shortcuts));
        assert_eq!(
            named,
            [
                Some("Control+Alt+K".to_owned()),
                Some("Alt+2".to_owned()),
                Some("Control+grave".to_owned()),
                Some("Control+Shift+C".to_owned()),
            ]
        );
    }

    #[test]
    fn an_action_without_a_shortcut_has_none() {
        assert!(find("win.open-in-editor", None).is_none());
        assert!(find("win.session-tab", Some("logs")).is_none());
    }
}
