//! One process's logs, in a read-only text view that lines are appended to as the core
//! sends them, so a chatty process never has the whole log laid out again. It follows new
//! lines while scrolled to the bottom and holds its place once scrolled up; its text can be
//! selected, and a screen reader reads it. It attaches through the model, the way a
//! session terminal does, and dropping it detaches.

use adw::subclass::prelude::*;
use dailies_linux_model::{HostModel, LogLine, LogStream, LogsId};
use gtk::glib;
use gtk::prelude::*;
use tracing::warn;

/// Lines shown at most; the core keeps 2,000 per process.
const MAX_LINES: i32 = 4_000;

/// How close to the bottom, in pixels, still counts as at the bottom.
const BOTTOM_SLACK: f64 = 8.0;

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};

    use adw::subclass::prelude::*;
    use dailies_linux_model::{HostModel, LogStream, LogsId};
    use gtk::glib;
    use gtk::prelude::*;

    #[derive(Debug, Default)]
    pub struct LogConsole {
        pub(super) text: gtk::TextView,
        /// Its only child, around the text view.
        pub(super) scrolled: gtk::ScrolledWindow,
        /// Dailies' own lines about the process, set apart from the process's.
        pub(super) dailies_tag: OnceCell<gtk::TextTag>,
        /// It keeps the newest line in view: until the user scrolls up, and again once
        /// they scroll back to the bottom.
        pub(super) follows: Cell<bool>,
        pub(super) model: OnceCell<HostModel>,
        /// The logs it shows, once it was asked to show some.
        pub(super) shown: RefCell<Option<LogsId>>,
        /// The viewer it reads, while attached.
        pub(super) stream: RefCell<Option<LogStream>>,
        /// The loop appending the viewer's lines.
        pub(super) reader: RefCell<Option<glib::JoinHandle<()>>>,
        /// Counts attaches, so one that finishes after a later one is dropped.
        pub(super) attaches: Cell<u64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LogConsole {
        const NAME: &'static str = "DailiesLogConsole";
        type Type = super::LogConsole;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_layout_manager_type::<gtk::BinLayout>();
            klass.set_css_name("log-console");
        }
    }

    impl ObjectImpl for LogConsole {
        fn constructed(&self) {
            self.parent_constructed();
            let text = &self.text;
            text.set_editable(false);
            text.set_cursor_visible(false);
            text.set_monospace(true);
            text.set_wrap_mode(gtk::WrapMode::WordChar);
            text.set_hexpand(true);
            text.set_vexpand(true);
            text.add_css_class("log-text");
            let buffer = text.buffer();
            let tag = buffer
                .create_tag(Some("dailies"), &[("weight", &700)])
                .expect("a new buffer has no dailies tag");
            self.dailies_tag.set(tag).expect("constructed once");
            self.scrolled.set_hscrollbar_policy(gtk::PolicyType::Never);
            self.scrolled.set_child(Some(text));
            self.scrolled.set_parent(&*self.obj());
            // The text grows once GTK has laid the new lines out, after they were added:
            // following goes to the bottom then. Scrolling decides whether it follows.
            self.follows.set(true);
            let adjustment = self.scrolled.vadjustment();
            adjustment.connect_value_changed(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |adjustment| imp.follows.set(super::is_at_bottom(adjustment))
            ));
            for property in ["upper", "page-size"] {
                adjustment.connect_notify_local(
                    Some(property),
                    glib::clone!(
                        #[weak(rename_to = imp)]
                        self,
                        move |adjustment, _| {
                            if imp.follows.get() {
                                adjustment.set_value(adjustment.upper() - adjustment.page_size());
                            }
                        }
                    ),
                );
            }
        }

        fn dispose(&self) {
            self.obj().detach();
            self.scrolled.unparent();
        }
    }

    impl WidgetImpl for LogConsole {}
}

glib::wrapper! {
    pub struct LogConsole(ObjectSubclass<imp::LogConsole>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl LogConsole {
    /// Attaches through `model` from now on.
    pub fn set_model(&self, model: &HostModel) {
        self.imp()
            .model
            .set(model.clone())
            .expect("a log console attaches through one model");
    }

    /// Shows `logs`: attaches to them, unless it shows them already, after clearing what
    /// it showed; the core sends the lines it kept, then each new one. `None` detaches and
    /// keeps what it showed.
    pub fn show(&self, logs: Option<&LogsId>) {
        let imp = self.imp();
        if imp.shown.borrow().as_ref() == logs {
            return;
        }
        self.detach();
        imp.shown.replace(logs.cloned());
        let Some(logs) = logs.cloned() else {
            return;
        };
        let Some(model) = imp.model.get().cloned() else {
            return;
        };
        imp.text
            .update_property(&[gtk::accessible::Property::Label(&format!(
                "{} logs",
                logs.process
            ))]);
        imp.text.buffer().set_text("");
        imp.follows.set(true);
        let attach = imp.attaches.get() + 1;
        imp.attaches.set(attach);
        let console = self.downgrade();
        glib::spawn_future_local(async move {
            let attached = model.attach_logs(&logs).await;
            let Some(console) = console.upgrade() else {
                return;
            };
            if console.imp().attaches.get() != attach {
                return;
            }
            match attached {
                Ok(stream) => console.read(stream),
                Err(error) => {
                    warn!(
                        %error,
                        session = %logs.session,
                        process = %logs.process,
                        "could not follow a process's logs"
                    );
                    console.append(&[LogLine {
                        text: format!("Couldn't show these logs: {error}"),
                        is_dailies: true,
                    }]);
                }
            }
        });
    }

    /// Appends `stream`'s lines until it closes.
    fn read(&self, stream: LogStream) {
        let imp = self.imp();
        let lines = stream.lines();
        imp.stream.replace(Some(stream));
        let console = self.downgrade();
        let reader = glib::spawn_future_local(async move {
            while let Ok(batch) = lines.recv().await {
                let Some(console) = console.upgrade() else {
                    break;
                };
                console.append(&batch);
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

    /// Appends `lines`, Dailies' own marked as such, and drops the oldest past
    /// [`MAX_LINES`]. The view follows them while it follows.
    fn append(&self, lines: &[LogLine]) {
        let imp = self.imp();
        if lines.is_empty() {
            return;
        }
        let buffer = imp.text.buffer();
        let tag = imp.dailies_tag.get().expect("constructed");
        let mut end = buffer.end_iter();
        for line in lines {
            if line.is_dailies {
                buffer.insert_with_tags(&mut end, &format!("[dailies] {}\n", line.text), &[tag]);
            } else {
                buffer.insert(&mut end, &format!("{}\n", line.text));
            }
        }
        // The text ends with a newline, so it has one line more than it shows.
        let excess = buffer.line_count() - 1 - MAX_LINES;
        if excess > 0
            && let Some(mut cut) = buffer.iter_at_line(excess)
        {
            buffer.delete(&mut buffer.start_iter(), &mut cut);
        }
    }
}

/// Whether `adjustment` shows the end of what it scrolls.
fn is_at_bottom(adjustment: &gtk::Adjustment) -> bool {
    adjustment.value() + adjustment.page_size() >= adjustment.upper() - BOTTOM_SLACK
}
