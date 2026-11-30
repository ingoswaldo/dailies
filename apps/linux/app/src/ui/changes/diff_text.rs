//! A file's diff in the Changes tab, unified: each hunk's header, then its lines, each
//! with its old and new line numbers and its mark, in the diff's colours from the tokens,
//! light or dark as the system is. It is a read-only text view, so its text can be selected
//! and copied, and a screen reader reads it; long lines scroll sideways rather than wrap,
//! so the numbers stay in their column.

use adw::subclass::prelude::*;
use dailies_linux_model::{DiffLineKind, FileDiff};
use gtk::prelude::*;
use gtk::{gdk, glib};

/// A diff's colours, as CSS colours from the tokens.
#[derive(Debug, Clone, Copy)]
pub struct DiffColours {
    pub added_background: &'static str,
    pub added_text: &'static str,
    pub added_mark: &'static str,
    pub removed_mark: &'static str,
    pub removed_background: &'static str,
    pub removed_text: &'static str,
    pub hunk_background: &'static str,
    pub hunk_text: &'static str,
    pub line_number: &'static str,
    pub context_text: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/diff_colours.rs"));

/// The text tags a diff is drawn with.
#[derive(Debug)]
struct Tags {
    context: gtk::TextTag,
    added: gtk::TextTag,
    removed: gtk::TextTag,
    hunk: gtk::TextTag,
    /// Made after the lines' tags, as the marks' are, so its colour wins over theirs.
    number: gtk::TextTag,
    added_mark: gtk::TextTag,
    removed_mark: gtk::TextTag,
    /// What isn't the diff's own text: no newline at the end, truncated.
    note: gtk::TextTag,
}

mod imp {
    use std::cell::{OnceCell, RefCell};

    use adw::subclass::prelude::*;
    use gtk::glib;
    use gtk::prelude::*;

    #[derive(Debug, Default)]
    pub struct DiffText {
        pub(super) text: gtk::TextView,
        /// Its only child, around the text view.
        pub(super) scrolled: gtk::ScrolledWindow,
        pub(super) tags: OnceCell<super::Tags>,
        /// The diff it shows.
        pub(super) shown: RefCell<Option<dailies_linux_model::FileDiff>>,
        pub(super) dark_handler: RefCell<Option<glib::SignalHandlerId>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DiffText {
        const NAME: &'static str = "DailiesDiffText";
        type Type = super::DiffText;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_layout_manager_type::<gtk::BinLayout>();
            klass.set_css_name("diff-text");
        }
    }

    impl ObjectImpl for DiffText {
        fn constructed(&self) {
            self.parent_constructed();
            let text = &self.text;
            text.set_editable(false);
            text.set_cursor_visible(false);
            text.set_monospace(true);
            text.set_wrap_mode(gtk::WrapMode::None);
            // The lines' backgrounds span its width but not its margins: the text starts
            // with a space instead.
            text.set_right_margin(14);
            text.set_hexpand(true);
            text.set_vexpand(true);
            text.add_css_class("diff-lines");
            let table = text.buffer().tag_table();
            let tag = |name: &str| {
                let tag = gtk::TextTag::new(Some(name));
                table.add(&tag);
                tag
            };
            let tags = super::Tags {
                context: tag("context"),
                added: tag("added"),
                removed: tag("removed"),
                hunk: tag("hunk"),
                number: tag("number"),
                added_mark: tag("added-mark"),
                removed_mark: tag("removed-mark"),
                note: tag("note"),
            };
            tags.note.set_scale(0.85);
            tags.note.set_style(gtk::pango::Style::Italic);
            self.tags.set(tags).expect("constructed once");
            self.scrolled.set_child(Some(text));
            self.scrolled.set_parent(&*self.obj());
            // Light and dark follow the system, as the stylesheets do.
            let style = adw::StyleManager::default();
            self.obj().apply_colours(style.is_dark());
            let handler = style.connect_dark_notify(glib::clone!(
                #[weak(rename_to = diff)]
                self.obj(),
                move |style| diff.apply_colours(style.is_dark())
            ));
            self.dark_handler.replace(Some(handler));
        }

        fn dispose(&self) {
            if let Some(handler) = self.dark_handler.take() {
                adw::StyleManager::default().disconnect(handler);
            }
            self.scrolled.unparent();
        }
    }

    impl WidgetImpl for DiffText {}
}

glib::wrapper! {
    pub struct DiffText(ObjectSubclass<imp::DiffText>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl DiffText {
    /// Shows `diff`, unless it shows it already. Read again, the same file keeps its place;
    /// another starts at the top.
    pub fn show(&self, diff: &FileDiff) {
        let imp = self.imp();
        if imp.shown.borrow().as_ref() == Some(diff) {
            return;
        }
        let is_same_file = imp
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|shown| shown.path == diff.path);
        let vertical = imp.scrolled.vadjustment();
        let place = is_same_file.then(|| vertical.value());
        imp.shown.replace(Some(diff.clone()));
        imp.text
            .update_property(&[gtk::accessible::Property::Label(&format!(
                "Diff of {}",
                diff.path
            ))]);
        self.fill(diff);
        if let Some(place) = place {
            // Once the new text is laid out, so the place is within it.
            glib::idle_add_local_once(move || vertical.set_value(place));
        } else {
            vertical.set_value(0.0);
            imp.scrolled.hadjustment().set_value(0.0);
        }
    }

    /// Writes `diff` into the buffer, each part with its tags.
    fn fill(&self, diff: &FileDiff) {
        let imp = self.imp();
        let tags = imp.tags.get().expect("constructed");
        let buffer = imp.text.buffer();
        buffer.set_text("");
        let width = diff
            .hunks
            .iter()
            .flat_map(|hunk| &hunk.lines)
            .flat_map(|line| [line.old, line.new])
            .flatten()
            .max()
            .map_or(1, |number| number.to_string().len());
        let number = |number: Option<u32>| match number {
            Some(number) => format!("{number:>width$} "),
            None => " ".repeat(width + 1),
        };
        let mut end = buffer.end_iter();
        for hunk in &diff.hunks {
            buffer.insert_with_tags(&mut end, &format!(" {}\n", hunk.header), &[&tags.hunk]);
            for line in &hunk.lines {
                let (tag, mark) = match line.kind {
                    DiffLineKind::Context => (&tags.context, &tags.context),
                    DiffLineKind::Added => (&tags.added, &tags.added_mark),
                    DiffLineKind::Removed => (&tags.removed, &tags.removed_mark),
                };
                let numbers = format!(" {}{}", number(line.old), number(line.new));
                buffer.insert_with_tags(&mut end, &numbers, &[tag, &tags.number]);
                buffer.insert_with_tags(&mut end, line.kind.mark(), &[tag, mark]);
                buffer.insert_with_tags(&mut end, &format!(" {}", line.text), &[tag]);
                if line.no_newline {
                    buffer.insert_with_tags(
                        &mut end,
                        "  no newline at end of file",
                        &[tag, &tags.number, &tags.note],
                    );
                }
                buffer.insert_with_tags(&mut end, "\n", &[tag]);
            }
        }
        if diff.truncated {
            buffer.insert_with_tags(
                &mut end,
                " Diff truncated at 10,000 lines\n",
                &[&tags.number, &tags.note],
            );
        }
    }

    /// The tokens' colours, light or dark.
    fn apply_colours(&self, is_dark: bool) {
        let colours = if is_dark { &DARK } else { &LIGHT };
        let rgba = |css: &str| gdk::RGBA::parse(css).expect("the colour tokens are CSS colours");
        let tags = self.imp().tags.get().expect("constructed");
        tags.context
            .set_foreground_rgba(Some(&rgba(colours.context_text)));
        for (tag, background, text) in [
            (&tags.added, colours.added_background, colours.added_text),
            (
                &tags.removed,
                colours.removed_background,
                colours.removed_text,
            ),
            (&tags.hunk, colours.hunk_background, colours.hunk_text),
        ] {
            tag.set_paragraph_background_rgba(Some(&rgba(background)));
            tag.set_foreground_rgba(Some(&rgba(text)));
        }
        tags.number
            .set_foreground_rgba(Some(&rgba(colours.line_number)));
        tags.added_mark
            .set_foreground_rgba(Some(&rgba(colours.added_mark)));
        tags.removed_mark
            .set_foreground_rgba(Some(&rgba(colours.removed_mark)));
    }
}
