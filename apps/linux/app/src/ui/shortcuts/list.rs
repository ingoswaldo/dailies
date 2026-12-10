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

/// Presses the window's and the application's shortcuts, as a user would, on a window bound
/// as the main window is, once with a terminal focused and once with a button focused.
#[cfg(test)]
mod keys_tests {
    use std::cell::RefCell;
    use std::process::Command;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use gtk::prelude::*;
    use gtk::{gio, glib};
    use vte4::prelude::*;

    use super::{Binding, Shortcut, add_window_shortcuts, bound_by, set_application_accels};

    /// The shortcuts whose keys agent CLIs and shells use, which a focused terminal keeps.
    const LEFT_TO_A_TERMINAL: [&str; 3] = ["Ctrl+N", "Ctrl+?", "Ctrl+W"];

    /// The window's title, by which xdotool finds it.
    const TITLE: &str = "dailies-shortcut-keys-test";

    /// A window bound as the main window is, with a terminal and a button to focus, which
    /// records the actions its shortcuts activate and what the terminal sends its program.
    struct KeysWindow {
        window: gtk::ApplicationWindow,
        terminal: vte4::Terminal,
        button: gtk::Button,
        /// Each action activated, with its target: `win.session-tab::changes`.
        fired: Rc<RefCell<Vec<String>>>,
        /// The bytes the terminal sent its program.
        typed: Rc<RefCell<Vec<u8>>>,
    }

    /// The shortcuts this test presses: those the window and the application bind.
    fn window_and_application_shortcuts() -> impl Iterator<Item = &'static Shortcut> {
        [
            Binding::Window,
            Binding::WindowCapture,
            Binding::Application,
        ]
        .into_iter()
        .flat_map(bound_by)
    }

    /// How a fired action is recorded: its name, and its target after `::`.
    fn fired_name(action: &str, target: Option<&str>) -> String {
        match target {
            Some(target) => format!("{action}::{target}"),
            None => action.to_owned(),
        }
    }

    /// `shortcut`'s keys as xdotool names them: `ctrl+alt+k`.
    fn xdotool_keys(shortcut: &Shortcut) -> String {
        let mut keys = Vec::new();
        let mut rest = shortcut.accelerator;
        while let Some(after) = rest.strip_prefix('<') {
            let (modifier, after) = after.split_once('>').expect("a modifier ends with >");
            keys.push(match modifier {
                "Control" => "ctrl",
                "Alt" => "alt",
                "Shift" => "shift",
                other => panic!("no xdotool name for {other}"),
            });
            rest = after;
        }
        keys.push(rest);
        keys.join("+")
    }

    /// Records an activation of the action `name` in `group`, with a string target if
    /// `with_target`.
    fn recorder(
        name: &str,
        with_target: bool,
        fired: &Rc<RefCell<Vec<String>>>,
    ) -> gio::SimpleAction {
        let action = gio::SimpleAction::new(name, with_target.then_some(glib::VariantTy::STRING));
        let fired = fired.clone();
        action.connect_activate(move |action, target| {
            let target = target.and_then(glib::Variant::get::<String>);
            let group = if action.name() == "quit" {
                "app"
            } else {
                "win"
            };
            let name = format!("{group}.{}", action.name());
            fired
                .borrow_mut()
                .push(fired_name(&name, target.as_deref()));
        });
        action
    }

    thread_local! {
        /// The test application, registered once: GTK's test thread runs every test, and a
        /// second application without an id can't register beside the first.
        static APPLICATION: gtk::Application = {
            let application =
                gtk::Application::new(None::<&str>, gio::ApplicationFlags::NON_UNIQUE);
            application
                .register(None::<&gio::Cancellable>)
                .expect("the test application registers");
            application
        };
    }

    impl KeysWindow {
        fn new() -> Self {
            let application = APPLICATION.with(Clone::clone);
            set_application_accels(&application);
            let window = gtk::ApplicationWindow::new(&application);
            window.set_title(Some(TITLE));
            add_window_shortcuts(&window);
            let fired = Rc::new(RefCell::new(Vec::new()));
            for shortcut in window_and_application_shortcuts() {
                let with_target = shortcut.target.is_some();
                // Added again for each shortcut that names it, which replaces it; the shared
                // application's, so it records into this window's list.
                match shortcut.action.split_once('.') {
                    Some(("win", name)) => window.add_action(&recorder(name, with_target, &fired)),
                    Some(("app", name)) => {
                        application.add_action(&recorder(name, with_target, &fired));
                    }
                    Some(("window", "close")) => {}
                    _ => panic!("the test can't record {}", shortcut.action),
                }
            }
            // window.close is GtkWindow's own: it asks to close.
            window.connect_close_request(glib::clone!(
                #[strong]
                fired,
                move |_| {
                    fired.borrow_mut().push("window.close".to_owned());
                    glib::Propagation::Stop
                }
            ));
            let terminal = vte4::Terminal::new();
            terminal.set_size_request(400, 200);
            let typed = Rc::new(RefCell::new(Vec::new()));
            terminal.connect_commit(glib::clone!(
                #[strong]
                typed,
                move |_, text, _| typed.borrow_mut().extend_from_slice(text.as_bytes())
            ));
            let button = gtk::Button::with_label("Elsewhere");
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            column.append(&terminal);
            column.append(&button);
            window.set_child(Some(&column));
            window.present();
            Self {
                window,
                terminal,
                button,
                fired,
                typed,
            }
        }

        /// Presses `keys` on the window, then runs the main loop until `done` holds, for up
        /// to five seconds; whether it did.
        fn press(&self, keys: &str, done: impl Fn(&Self) -> bool) -> bool {
            let pressed = Command::new("sh")
                .arg("-c")
                .arg(format!(
                    "id=$(xdotool search --name '^{TITLE}$' | head -n 1) && \
                     xdotool windowfocus --sync \"$id\" && xdotool key --clearmodifiers {keys}"
                ))
                .status()
                .expect("xdotool runs");
            assert!(pressed.success(), "xdotool pressed {keys}");
            settles(|| done(self))
        }

        /// Clears what was recorded, before the next key.
        fn forget(&self) {
            self.fired.borrow_mut().clear();
            self.typed.borrow_mut().clear();
        }
    }

    /// Closed even when a test fails, so the next test's xdotool finds only its own.
    impl Drop for KeysWindow {
        fn drop(&mut self) {
            self.window.destroy();
        }
    }

    /// Runs the main loop until `condition` holds, for up to five seconds; whether it did.
    fn settles(condition: impl Fn() -> bool) -> bool {
        let context = glib::MainContext::default();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            while context.iteration(false) {}
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// Runs `test` on GTK's test thread with a [`KeysWindow`]. Without a display, as
    /// `cargo test` has on a Mac, or without xdotool, it says so and passes; CI runs the
    /// Linux app's tests under `xvfb-run`, with xdotool installed.
    fn with_keys_window(test: impl FnOnce(&KeysWindow) + Send + std::panic::UnwindSafe + 'static) {
        if std::env::var_os("DISPLAY").is_none() {
            eprintln!("no X display: skipping a test that presses keys");
            return;
        }
        if Command::new("xdotool").arg("version").output().is_err() {
            eprintln!("no xdotool: skipping a test that presses keys");
            return;
        }
        gtk::test_synced(move || {
            gtk::init().expect("GTK starts on the display");
            let window = KeysWindow::new();
            assert!(
                settles(|| window.window.is_active()),
                "the window became active"
            );
            test(&window);
        });
    }

    #[test]
    fn a_focused_terminal_keeps_its_programs_keys_and_the_rest_act() {
        with_keys_window(|window| {
            window.terminal.grab_focus();
            for shortcut in window_and_application_shortcuts() {
                window.forget();
                let keys = xdotool_keys(shortcut);
                let expected = fired_name(shortcut.action, shortcut.target);
                if LEFT_TO_A_TERMINAL.contains(&shortcut.label().as_str()) {
                    assert!(
                        window.press(&keys, |w| !w.typed.borrow().is_empty()),
                        "{keys} reached the terminal's program"
                    );
                    assert!(
                        window.fired.borrow().is_empty(),
                        "{keys} fired {:?}",
                        window.fired.borrow()
                    );
                } else {
                    assert!(
                        window.press(&keys, |w| w.fired.borrow().contains(&expected)),
                        "{keys} fired {expected} from the terminal"
                    );
                    assert!(
                        window.typed.borrow().is_empty(),
                        "{keys} reached the terminal's program"
                    );
                }
            }
        });
    }

    #[test]
    fn a_focused_terminal_keeps_the_keys_agents_and_shells_use() {
        with_keys_window(|window| {
            window.terminal.grab_focus();
            let keys = [
                "ctrl+c", "ctrl+d", "ctrl+r", "ctrl+l", "Up", "Down", "Left", "Right", "Tab",
                "Escape",
            ];
            for keys in keys {
                window.forget();
                assert!(
                    window.press(keys, |w| !w.typed.borrow().is_empty()),
                    "{keys} reached the terminal's program"
                );
                assert!(
                    window.fired.borrow().is_empty(),
                    "{keys} fired {:?}",
                    window.fired.borrow()
                );
            }
        });
    }

    /// With no session selected, its outcomes' actions are disabled: their keys go on to the
    /// terminal rather than vanish.
    #[test]
    fn a_disabled_action_leaves_its_keys_to_a_focused_terminal() {
        with_keys_window(|window| {
            let keep = window
                .window
                .lookup_action("keep-session")
                .and_downcast::<gio::SimpleAction>()
                .expect("the window records win.keep-session");
            keep.set_enabled(false);
            window.terminal.grab_focus();
            assert!(
                window.press("ctrl+alt+k", |w| !w.typed.borrow().is_empty()),
                "ctrl+alt+k reached the terminal's program"
            );
            assert!(
                window.fired.borrow().is_empty(),
                "ctrl+alt+k fired {:?}",
                window.fired.borrow()
            );
        });
    }

    #[test]
    fn outside_a_terminal_every_shortcut_acts() {
        with_keys_window(|window| {
            window.button.grab_focus();
            for shortcut in window_and_application_shortcuts() {
                window.forget();
                let keys = xdotool_keys(shortcut);
                let expected = fired_name(shortcut.action, shortcut.target);
                assert!(
                    window.press(&keys, |w| w.fired.borrow().contains(&expected)),
                    "{keys} fired {expected}"
                );
            }
        });
    }
}
