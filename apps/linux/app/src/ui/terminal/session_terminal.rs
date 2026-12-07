//! One of a session's terminals, its agent's or its shell's, in a VTE terminal fed by the
//! core's terminal API, the way `SwiftTerm` is fed on macOS. The core owns the
//! pseudo-terminal and the program in it, so the widget never starts one: it attaches
//! through the model, feeds what the core kept and then the live output, sends what is
//! typed, and resizes the core's terminal to its grid. Dropping it detaches.
//!
//! It holds a plain `vte4::Terminal`, in a scrolled window, rather than subclassing it:
//! `vte4` 0.10's `commit` class handler takes ownership of the text VTE lends it and frees
//! it, which crashes the app with a double free on the first key typed. It allocates its
//! child itself, with no layout manager (as `adw::Bin` has, which never calls
//! `size_allocate`), so it reads VTE's new grid right after.
//!
//! `terminal.copy` (Ctrl+Shift+C) copies the selection, `terminal.paste` (Ctrl+Shift+V)
//! pastes the clipboard, which VTE sends as typed, and `terminal.select-all` selects it all;
//! its right-click menu offers the three. The keys are caught before VTE sees them, so its
//! program never gets them, even with nothing selected to copy. Ctrl+C stays the program's,
//! and VTE pastes the primary selection on a middle click.

use adw::subclass::prelude::*;
use dailies_linux_model::{HostModel, TerminalId, TerminalInput, TerminalStream};
use gtk::prelude::*;
use gtk::{gdk, glib};
use tracing::{debug, warn};
use vte4::prelude::*;

/// How many lines a terminal keeps above the screen: bounded, as several agents run at
/// once.
const SCROLLBACK: i64 = 10_000;

/// A terminal's colours, as CSS colours.
pub struct TerminalColours {
    pub background: &'static str,
    pub foreground: &'static str,
    pub highlight: &'static str,
    pub highlight_text: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/terminal_colours.rs"));

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};

    use adw::prelude::*;
    use adw::subclass::prelude::*;
    use dailies_linux_model::{HostModel, TerminalId, TerminalInput, TerminalStream};
    use gtk::{gio, glib};
    use vte4::prelude::*;

    use super::SCROLLBACK;
    use crate::ui::shortcuts::{self, Binding};

    #[derive(Debug, Default)]
    pub struct SessionTerminal {
        pub(super) vte: vte4::Terminal,
        /// Its only child, around the terminal.
        pub(super) scrolled: gtk::ScrolledWindow,
        pub(super) model: OnceCell<HostModel>,
        /// The terminal it shows, once it was asked to show one.
        pub(super) shown: RefCell<Option<TerminalId>>,
        /// The viewer it reads, while attached.
        pub(super) stream: RefCell<Option<TerminalStream>>,
        /// The loop feeding the viewer's output.
        pub(super) reader: RefCell<Option<glib::JoinHandle<()>>>,
        /// The grid last sent to the core, so a size allocation that changes nothing sends
        /// nothing.
        pub(super) sent_size: Cell<Option<(u16, u16)>>,
        /// Counts attaches, so one that finishes after a later one is dropped.
        pub(super) attaches: Cell<u64>,
        /// Connected to the style manager, which outlives the terminal.
        pub(super) dark_handler: RefCell<Option<glib::SignalHandlerId>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SessionTerminal {
        const NAME: &'static str = "DailiesSessionTerminal";
        type Type = super::SessionTerminal;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            // Enabled with nothing selected too, so Ctrl+Shift+C never reaches the program.
            klass.install_action("terminal.copy", None, |terminal, _, _| {
                let vte = &terminal.imp().vte;
                if vte.has_selection() {
                    vte.copy_clipboard_format(vte4::Format::Text);
                }
            });
            klass.install_action("terminal.paste", None, |terminal, _, _| {
                terminal.imp().vte.paste_clipboard();
            });
            klass.install_action("terminal.select-all", None, |terminal, _, _| {
                terminal.imp().vte.select_all();
            });
        }
    }

    impl ObjectImpl for SessionTerminal {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            let vte = &self.vte;
            vte.set_scrollback_lines(SCROLLBACK);
            vte.set_audible_bell(false);
            vte.set_mouse_autohide(true);
            vte.set_hexpand(true);
            vte.set_vexpand(true);
            vte.add_css_class("session-terminal");
            let menu = gio::Menu::new();
            menu.append(Some("Copy"), Some("terminal.copy"));
            menu.append(Some("Paste"), Some("terminal.paste"));
            menu.append(Some("Select All"), Some("terminal.select-all"));
            vte.set_context_menu_model(Some(&menu));
            obj.add_controller(shortcuts::capture_controller(Binding::Terminal));
            // What the user typed or pasted.
            vte.connect_commit(glib::clone!(
                #[weak]
                obj,
                move |_, text, _| {
                    obj.send(TerminalInput::Typed(text.as_bytes().to_vec()));
                }
            ));
            // A scroll bar for the scrollback, and no natural height of VTE's default 24
            // rows: the terminal takes the height its card gives it.
            self.scrolled.set_hscrollbar_policy(gtk::PolicyType::Never);
            self.scrolled.set_child(Some(vte));
            self.scrolled.set_parent(&*obj);
            // Light and dark follow the system, as the stylesheets do.
            let style = adw::StyleManager::default();
            obj.apply_colours(style.is_dark());
            let handler = style.connect_dark_notify(glib::clone!(
                #[weak]
                obj,
                move |style| obj.apply_colours(style.is_dark())
            ));
            self.dark_handler.replace(Some(handler));
        }

        fn dispose(&self) {
            if let Some(handler) = self.dark_handler.take() {
                adw::StyleManager::default().disconnect(handler);
            }
            self.obj().detach();
            self.scrolled.unparent();
        }
    }

    impl WidgetImpl for SessionTerminal {
        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            self.scrolled.measure(orientation, for_size)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.scrolled.allocate(width, height, baseline, None);
            // VTE has laid its grid out for the new size.
            self.obj().send_size();
        }

        // The terminal, not the widgets around it, takes the keyboard.
        fn grab_focus(&self) -> bool {
            self.vte.grab_focus()
        }
    }
}

glib::wrapper! {
    pub struct SessionTerminal(ObjectSubclass<imp::SessionTerminal>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl SessionTerminal {
    /// A terminal that attaches through `model`, named `label` for screen readers.
    pub fn new(model: &HostModel, label: &str) -> Self {
        let terminal: Self = glib::Object::new();
        let imp = terminal.imp();
        imp.model
            .set(model.clone())
            .expect("a terminal attaches through one model");
        imp.vte
            .update_property(&[gtk::accessible::Property::Label(label)]);
        terminal
    }

    /// Shows `terminal`: attaches to it, unless it shows it already. A new launch of its
    /// program has a new terminal in the core: the view is cleared, then shows what the core
    /// kept and what comes next. `None` detaches and keeps what it showed.
    pub fn show(&self, terminal: Option<&TerminalId>) {
        let imp = self.imp();
        if imp.shown.borrow().as_ref() == terminal {
            return;
        }
        self.detach();
        imp.shown.replace(terminal.cloned());
        let Some(terminal) = terminal.cloned() else {
            return;
        };
        let Some(model) = imp.model.get().cloned() else {
            return;
        };
        // Clears what an earlier launch showed, before the core sends it all again.
        imp.vte.reset(true, true);
        let attach = imp.attaches.get() + 1;
        imp.attaches.set(attach);
        let view = self.downgrade();
        glib::spawn_future_local(async move {
            let attached = model.attach_terminal(&terminal).await;
            let Some(view) = view.upgrade() else { return };
            if view.imp().attaches.get() != attach {
                return;
            }
            match attached {
                Ok(stream) => view.read(stream),
                Err(error) => {
                    warn!(
                        %error,
                        session = %terminal.session,
                        kind = ?terminal.kind,
                        "could not attach to a terminal"
                    );
                    // Where its output would be, dimmed.
                    let note = format!("\x1b[2mCouldn't show this terminal: {error}\x1b[0m\r\n");
                    view.imp().vte.feed(note.as_bytes());
                }
            }
        });
    }

    /// Feeds `stream`'s output until it closes, and sends what is typed to it.
    fn read(&self, stream: TerminalStream) {
        let imp = self.imp();
        let output = stream.output();
        imp.stream.replace(Some(stream));
        // The core's terminal may have another size: send this one again.
        imp.sent_size.set(None);
        self.send_size();
        let view = self.downgrade();
        let reader = glib::spawn_future_local(async move {
            while let Ok(bytes) = output.recv().await {
                let Some(view) = view.upgrade() else { break };
                view.imp().vte.feed(&bytes);
            }
        });
        if let Some(previous) = imp.reader.replace(Some(reader)) {
            previous.abort();
        }
    }

    /// Stops reading and drops the viewer, which detaches it in the core.
    fn detach(&self) {
        let imp = self.imp();
        if let Some(reader) = imp.reader.take() {
            reader.abort();
        }
        imp.stream.take();
    }

    /// Sends the grid VTE laid out to the core's terminal, once it is on screen: a terminal
    /// that was never allocated has VTE's default 80 × 24.
    fn send_size(&self) {
        let imp = self.imp();
        if !imp.vte.is_mapped() {
            return;
        }
        let (Ok(cols), Ok(rows)) = (
            u16::try_from(imp.vte.column_count()),
            u16::try_from(imp.vte.row_count()),
        ) else {
            return;
        };
        if cols == 0 || rows == 0 || imp.sent_size.get() == Some((cols, rows)) {
            return;
        }
        if self.send(TerminalInput::Resize { cols, rows }) {
            imp.sent_size.set(Some((cols, rows)));
        }
    }

    /// Sends `input` to the attached terminal; whether it took it.
    fn send(&self, input: TerminalInput) -> bool {
        let stream = self.imp().stream.borrow();
        let Some(stream) = stream.as_ref() else {
            return false;
        };
        let is_sent = stream.send(input);
        if !is_sent {
            debug!("a terminal didn't take what was typed: its program isn't reading");
        }
        is_sent
    }

    /// The tokens' colours, light or dark; VTE keeps its own ANSI palette.
    fn apply_colours(&self, is_dark: bool) {
        let vte = &self.imp().vte;
        let colours = if is_dark { &DARK } else { &LIGHT };
        let rgba = |css: &str| gdk::RGBA::parse(css).expect("the colour tokens are CSS colours");
        let foreground = rgba(colours.foreground);
        vte.set_colors(Some(&foreground), Some(&rgba(colours.background)), &[]);
        vte.set_color_cursor(Some(&foreground));
        vte.set_color_highlight(Some(&rgba(colours.highlight)));
        vte.set_color_highlight_foreground(Some(&rgba(colours.highlight_text)));
    }
}
