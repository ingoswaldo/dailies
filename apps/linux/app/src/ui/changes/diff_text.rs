//! A file's diff in the Changes tab, unified or split. Unified: each hunk's header, then its
//! lines, each with its old and new line numbers and its mark. Split: two columns, the old
//! lines on the left and the new on the right, as the core paired them, each hunk's header
//! across both, an empty side for a line only one side has, and each side's line numbers.
//! In the diff's colours from the tokens, light or dark as the system is. Each column is a
//! read-only text view, so its text can be selected and copied, and a screen reader reads
//! it; long lines scroll sideways rather than wrap, so the numbers stay in their column and
//! the two sides' rows stay level. Each side scrolls sideways on its own, and both scroll up
//! and down together.
//!
//! A text view tells only its own scroll adjustments how wide its text is, and a scrolled
//! window passes it those only when the text view is its direct child: so each side has its
//! own scrolled window, and the two share one vertical adjustment.

use adw::subclass::prelude::*;
use dailies_linux_model::{DiffLayout, DiffLine, DiffLineKind, FileDiff};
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

/// Where a diff is scrolled to: down, and across on each side.
#[derive(Debug, Default, Clone, Copy)]
struct Place {
    down: f64,
    /// The unified diff's, or a split diff's old side's.
    left_across: f64,
    /// A split diff's new side's.
    right_across: f64,
}

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};

    use adw::subclass::prelude::*;
    use dailies_linux_model::DiffLayout;
    use gtk::glib;
    use gtk::prelude::*;

    #[derive(Debug, Default)]
    pub struct DiffText {
        /// The unified diff, or a split diff's old side.
        pub(super) text: gtk::TextView,
        /// A split diff's new side.
        pub(super) right: gtk::TextView,
        /// Around the left text view, its only child.
        pub(super) left_scroll: gtk::ScrolledWindow,
        /// Around the right text view, its only child; in a split diff, it shares the left
        /// one's vertical adjustment.
        pub(super) right_scroll: gtk::ScrolledWindow,
        /// Its only child: the two sides, as wide as each other.
        pub(super) columns: gtk::Box,
        pub(super) tags: OnceCell<super::Tags>,
        /// The diff it shows.
        pub(super) shown: RefCell<Option<dailies_linux_model::FileDiff>>,
        pub(super) layout: Cell<DiffLayout>,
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
            // Both sides draw with the same tags.
            let table = gtk::TextTagTable::new();
            for text in [&self.text, &self.right] {
                text.set_buffer(Some(&gtk::TextBuffer::new(Some(&table))));
                text.set_editable(false);
                text.set_cursor_visible(false);
                text.set_monospace(true);
                text.set_wrap_mode(gtk::WrapMode::None);
                // The lines' backgrounds span its width but not its margins: the text
                // starts with a space instead.
                text.set_right_margin(14);
                text.set_hexpand(true);
                text.set_vexpand(true);
                text.add_css_class("diff-lines");
            }
            for (scroll, text) in [
                (&self.left_scroll, &self.text),
                (&self.right_scroll, &self.right),
            ] {
                scroll.set_child(Some(text));
                scroll.set_hexpand(true);
                scroll.set_vexpand(true);
                self.columns.append(scroll);
            }
            self.right_scroll.add_css_class("split-side");
            self.right_scroll.set_visible(false);
            self.columns.set_homogeneous(true);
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
            self.columns.set_parent(&*self.obj());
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
            self.columns.unparent();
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
    /// Lays the diff out as `layout`, keeping its place: as far down, and each side as far
    /// across as the left side was.
    pub fn set_layout(&self, layout: DiffLayout) {
        let imp = self.imp();
        if imp.layout.replace(layout) == layout {
            return;
        }
        let across = imp.left_scroll.hadjustment().value();
        let place = Place {
            down: imp.left_scroll.vadjustment().value(),
            left_across: across,
            right_across: across,
        };
        let is_split = layout == DiffLayout::Split;
        imp.right_scroll.set_visible(is_split);
        // In a split diff both sides scroll down together, and the right one's scroll bar
        // stands for both; unified, the right side is hidden and empty, so it would
        // otherwise make the shared adjustment as short as its empty text.
        let shared = is_split.then(|| imp.left_scroll.vadjustment());
        imp.right_scroll.set_vadjustment(shared.as_ref());
        imp.left_scroll.set_vscrollbar_policy(if is_split {
            gtk::PolicyType::External
        } else {
            gtk::PolicyType::Automatic
        });
        let shown = imp.shown.borrow().clone();
        if let Some(shown) = shown {
            self.draw(&shown, Some(place));
        }
    }

    /// Shows `diff`, unless it shows it already. Read again, the same file keeps its place;
    /// another starts at the top and the far left.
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
        imp.shown.replace(Some(diff.clone()));
        self.draw(diff, is_same_file.then(|| self.place()));
    }

    /// Where the diff is scrolled to now.
    fn place(&self) -> Place {
        let imp = self.imp();
        Place {
            down: imp.left_scroll.vadjustment().value(),
            left_across: imp.left_scroll.hadjustment().value(),
            right_across: imp.right_scroll.hadjustment().value(),
        }
    }

    /// Scrolls the diff to `place`.
    fn go_to(&self, place: Place) {
        let imp = self.imp();
        imp.left_scroll.vadjustment().set_value(place.down);
        imp.left_scroll.hadjustment().set_value(place.left_across);
        imp.right_scroll.hadjustment().set_value(place.right_across);
    }

    /// Draws `diff` in the layout chosen, at `place`, else at the top and the far left.
    fn draw(&self, diff: &FileDiff, place: Option<Place>) {
        let imp = self.imp();
        let (left, right) = match imp.layout.get() {
            DiffLayout::Unified => (format!("Diff of {}", diff.path), String::new()),
            DiffLayout::Split => (
                format!("Old lines of {}", diff.path),
                format!("New lines of {}", diff.path),
            ),
        };
        imp.text
            .update_property(&[gtk::accessible::Property::Label(&left)]);
        imp.right
            .update_property(&[gtk::accessible::Property::Label(&right)]);
        match imp.layout.get() {
            DiffLayout::Unified => self.fill(diff),
            DiffLayout::Split => self.fill_split(diff),
        }
        if let Some(place) = place {
            // Once the new text is laid out, so the place is within it.
            glib::idle_add_local_once(glib::clone!(
                #[weak(rename_to = diff)]
                self,
                move || diff.go_to(place)
            ));
        } else {
            self.go_to(Place::default());
        }
    }

    /// Writes `diff` unified into the left buffer, each part with its tags.
    fn fill(&self, diff: &FileDiff) {
        let imp = self.imp();
        let tags = imp.tags.get().expect("constructed");
        let buffer = imp.text.buffer();
        buffer.set_text("");
        imp.right.buffer().set_text("");
        let number = numbers_of(diff);
        let mut end = buffer.end_iter();
        for hunk in &diff.hunks {
            buffer.insert_with_tags(&mut end, &format!(" {}\n", hunk.header), &[&tags.hunk]);
            for line in &hunk.lines {
                let numbers = format!(" {}{}", number(line.old), number(line.new));
                write_line(&buffer, &mut end, tags, line, &numbers);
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

    /// Writes `diff` split: its old side into the left buffer, its new side into the
    /// right, a row of each in line, each part with its tags.
    fn fill_split(&self, diff: &FileDiff) {
        let imp = self.imp();
        let tags = imp.tags.get().expect("constructed");
        let (left, right) = (imp.text.buffer(), imp.right.buffer());
        left.set_text("");
        right.set_text("");
        let number = numbers_of(diff);
        let (mut left_end, mut right_end) = (left.end_iter(), right.end_iter());
        for hunk in &diff.hunks {
            // Across both sides.
            let header = format!(" {}\n", hunk.header);
            left.insert_with_tags(&mut left_end, &header, &[&tags.hunk]);
            right.insert_with_tags(&mut right_end, " \n", &[&tags.hunk]);
            // A side without a line is empty, so the rows stay level.
            for row in &hunk.split {
                match &row.left {
                    Some(line) => {
                        let numbers = format!(" {}", number(line.old));
                        write_line(&left, &mut left_end, tags, line, &numbers);
                    }
                    None => left.insert(&mut left_end, "\n"),
                }
                match &row.right {
                    Some(line) => {
                        let numbers = format!(" {}", number(line.new));
                        write_line(&right, &mut right_end, tags, line, &numbers);
                    }
                    None => right.insert(&mut right_end, "\n"),
                }
            }
        }
        if diff.truncated {
            left.insert_with_tags(
                &mut left_end,
                " Diff truncated at 10,000 lines\n",
                &[&tags.number, &tags.note],
            );
            // As tall, so both sides scroll down as far, sharing one adjustment.
            right.insert_with_tags(&mut right_end, " \n", &[&tags.number, &tags.note]);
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

/// How `diff`'s line numbers read: right-aligned in the width of its longest, then a
/// space; blank for a line that side doesn't have.
fn numbers_of(diff: &FileDiff) -> impl Fn(Option<u32>) -> String {
    let width = diff
        .hunks
        .iter()
        .flat_map(|hunk| &hunk.lines)
        .flat_map(|line| [line.old, line.new])
        .flatten()
        .max()
        .map_or(1, |number| number.to_string().len());
    move |number: Option<u32>| match number {
        Some(number) => format!("{number:>width$} "),
        None => " ".repeat(width + 1),
    }
}

/// Writes `line` at `end` of `buffer`, after `numbers`, its line numbers: its old and new
/// ones unified, its side's split.
fn write_line(
    buffer: &gtk::TextBuffer,
    end: &mut gtk::TextIter,
    tags: &Tags,
    line: &DiffLine,
    numbers: &str,
) {
    let (tag, mark) = match line.kind {
        DiffLineKind::Context => (&tags.context, &tags.context),
        DiffLineKind::Added => (&tags.added, &tags.added_mark),
        DiffLineKind::Removed => (&tags.removed, &tags.removed_mark),
    };
    buffer.insert_with_tags(end, numbers, &[tag, &tags.number]);
    buffer.insert_with_tags(end, line.kind.mark(), &[tag, mark]);
    buffer.insert_with_tags(end, &format!(" {}", line.text), &[tag]);
    if line.no_newline {
        buffer.insert_with_tags(
            end,
            "  no newline at end of file",
            &[tag, &tags.number, &tags.note],
        );
    }
    buffer.insert_with_tags(end, "\n", &[tag]);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use adw::subclass::prelude::*;
    use dailies_linux_model::{DiffHunk, DiffLayout, DiffLine, DiffLineKind, FileDiff, SplitRow};
    use gtk::glib;
    use gtk::prelude::*;

    use super::DiffText;

    /// Runs `test` on GTK's test thread in a 500 px window, as the issue measured it; without
    /// a display, as `cargo test` has on a Mac or in a plain terminal, it says so and passes.
    /// CI runs the Linux app's tests under `xvfb-run`.
    fn in_a_window(test: impl FnOnce(&DiffText) + Send + std::panic::UnwindSafe + 'static) {
        if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
            eprintln!("no display: skipping a test that lays out a diff");
            return;
        }
        gtk::test_synced(move || {
            adw::init().expect("libadwaita starts on the display");
            let diff = glib::Object::new::<DiffText>();
            let window = gtk::Window::builder()
                .default_width(500)
                .default_height(300)
                .child(&diff)
                .build();
            window.present();
            test(&diff);
            window.destroy();
        });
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

    /// Whether `scroll` has more to show sideways than fits.
    fn scrolls_sideways(scroll: &gtk::ScrolledWindow) -> bool {
        let across = scroll.hadjustment();
        across.page_size() > 0.0 && across.upper() > across.page_size()
    }

    /// Whether `adjustment` is scrolled to `value`, give or take a pixel's fraction.
    fn is_at(adjustment: &gtk::Adjustment, value: f64) -> bool {
        (adjustment.value() - value).abs() < 0.5
    }

    fn line(kind: DiffLineKind, old: Option<u32>, new: Option<u32>, text: &str) -> DiffLine {
        DiffLine {
            kind,
            old,
            new,
            text: text.to_owned(),
            no_newline: false,
        }
    }

    /// A short line replaced by one 300 characters long, as in the issue.
    fn long_new_line(truncated: bool) -> FileDiff {
        let old = line(DiffLineKind::Removed, Some(1), None, "short");
        let new = line(DiffLineKind::Added, None, Some(1), &"x".repeat(300));
        FileDiff {
            path: "notes.txt".to_owned(),
            hunks: vec![DiffHunk {
                header: "@@ -1 +1 @@".to_owned(),
                lines: vec![old.clone(), new.clone()],
                split: vec![SplitRow {
                    left: Some(old),
                    right: Some(new),
                }],
            }],
            truncated,
        }
    }

    #[test]
    fn a_unified_line_wider_than_the_pane_scrolls_sideways() {
        in_a_window(|diff| {
            diff.show(&long_new_line(false));
            let imp = diff.imp();
            assert!(
                settles(|| scrolls_sideways(&imp.left_scroll)),
                "the long line can't be scrolled to"
            );
        });
    }

    #[test]
    fn split_sides_scroll_sideways_on_their_own_and_down_together() {
        in_a_window(|diff| {
            diff.set_layout(DiffLayout::Split);
            diff.show(&long_new_line(false));
            let imp = diff.imp();
            assert!(
                settles(|| scrolls_sideways(&imp.right_scroll)),
                "the new side's long line can't be scrolled to"
            );
            assert!(
                !scrolls_sideways(&imp.left_scroll),
                "the new side's long line widens the old side"
            );
            imp.right_scroll.hadjustment().set_value(100.0);
            assert!(is_at(&imp.left_scroll.hadjustment(), 0.0));
            assert_eq!(
                imp.left_scroll.vadjustment(),
                imp.right_scroll.vadjustment()
            );
        });
    }

    #[test]
    fn switching_to_split_keeps_the_place_down_and_across() {
        in_a_window(|diff| {
            let mut tall = long_new_line(false);
            let context = line(DiffLineKind::Context, Some(2), Some(2), "context");
            for _ in 0..200 {
                tall.hunks[0].lines.push(context.clone());
                tall.hunks[0].split.push(SplitRow {
                    left: Some(context.clone()),
                    right: Some(context.clone()),
                });
            }
            diff.show(&tall);
            let imp = diff.imp();
            let (down, across) = (imp.left_scroll.vadjustment(), imp.left_scroll.hadjustment());
            assert!(settles(|| down.upper() > 1000.0 && across.upper() > 1000.0));
            down.set_value(500.0);
            across.set_value(300.0);
            diff.set_layout(DiffLayout::Split);
            let right_across = imp.right_scroll.hadjustment();
            assert!(
                settles(|| is_at(&down, 500.0) && is_at(&right_across, 300.0)),
                "Split is at {} down and {} across on the new side",
                down.value(),
                right_across.value()
            );
        });
    }

    #[test]
    fn a_truncated_split_diff_has_as_many_rows_on_each_side() {
        in_a_window(|diff| {
            diff.set_layout(DiffLayout::Split);
            diff.show(&long_new_line(true));
            let imp = diff.imp();
            assert_eq!(
                imp.text.buffer().line_count(),
                imp.right.buffer().line_count()
            );
        });
    }
}
