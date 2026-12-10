//! Presses the window's and the application's shortcuts, as a user would, on a window bound
//! as the main window is, once with a terminal focused and once with a button focused.

use std::cell::RefCell;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gio, glib};
use vte4::prelude::*;

use super::list::{Binding, Shortcut, add_window_shortcuts, bound_by, set_application_accels};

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
    /// Each action activated, by its detailed name: `win.session-tab('changes')`.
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

/// How a fired action is recorded: its detailed name, `win.session-tab('changes')`.
fn fired_name(action: &str, target: Option<&str>) -> String {
    let target = target.map(ToVariant::to_variant);
    gio::Action::print_detailed_name(action, target.as_ref()).into()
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

/// Records each activation of `action` (`win.keep-session`) into `fired`, with a string
/// target if `with_target`.
fn recorder(
    action: &str,
    with_target: bool,
    fired: &Rc<RefCell<Vec<String>>>,
) -> gio::SimpleAction {
    let (_, name) = action.split_once('.').expect("an action has a group");
    let recorded = gio::SimpleAction::new(name, with_target.then_some(glib::VariantTy::STRING));
    let action = action.to_owned();
    let fired = fired.clone();
    recorded.connect_activate(move |_, target| {
        let target = target.and_then(glib::Variant::get::<String>);
        fired
            .borrow_mut()
            .push(fired_name(&action, target.as_deref()));
    });
    recorded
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
                Some(("win", _)) => {
                    window.add_action(&recorder(shortcut.action, with_target, &fired));
                }
                Some(("app", _)) => {
                    application.add_action(&recorder(shortcut.action, with_target, &fired));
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

    /// Presses `keys` and asserts they reached the terminal's program and fired nothing.
    fn assert_reaches_the_terminal(&self, keys: &str) {
        self.forget();
        assert!(
            self.press(keys, |w| !w.typed.borrow().is_empty()),
            "{keys} reached the terminal's program"
        );
        assert!(
            self.fired.borrow().is_empty(),
            "{keys} fired {:?}",
            self.fired.borrow()
        );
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
                window.assert_reaches_the_terminal(&keys);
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
            "ctrl+c", "ctrl+d", "ctrl+r", "ctrl+l", "Up", "Down", "Left", "Right", "Tab", "Escape",
        ];
        for keys in keys {
            window.assert_reaches_the_terminal(keys);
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
        window.assert_reaches_the_terminal("ctrl+alt+k");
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
