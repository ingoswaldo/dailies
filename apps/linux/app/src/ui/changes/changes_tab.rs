//! A session's Changes tab: the model's [`ChangesTab`] of the selected session, shown
//! again each time it changes, which the core's events make it do as the agent edits. Its
//! rows stay while the view lists the same files, so the row with the focus keeps it
//! through every update. Choosing a row shows its diff; `changes.open-in-editor` opens the
//! selected file in the editor.

use std::future::Future;

use adw::subclass::prelude::*;
use dailies_linux_model::{
    BranchCommit, ChangesKind, ChangesTab as ChangesTabModel, DiffPane, HostModel,
};
use gtk::glib;
use gtk::prelude::*;

use crate::ui::changes::ChangedFileRow;
use crate::ui::shared::text;

/// The rows the tab shows, in order, and the session and view whose files they are.
#[derive(Debug, Default)]
struct ShownRows {
    session: String,
    view: Option<ChangesKind>,
    rows: Vec<ChangedFileRow>,
}

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};

    use adw::subclass::prelude::*;
    use dailies_linux_model::{BranchCommit, ChangesKind, HostModel};
    use gtk::glib;
    use gtk::prelude::*;

    use crate::ui::changes::{ChangedFileRow, DiffText, LineCounts};

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/changes/changes_tab.ui")]
    pub struct ChangesTab {
        #[template_child]
        pub(super) pages: TemplateChild<gtk::Stack>,
        #[template_child]
        pub(super) reading: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) views: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) uncommitted_button: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub(super) branch_button: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub(super) totals: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) totals_counts: TemplateChild<LineCounts>,
        #[template_child]
        pub(super) totals_scope: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) live: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) read_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) open_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) body: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) file_count: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) files_scroll: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub(super) files: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) empty_notice: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) commits: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) commits_title: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) commits_empty: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) commits_scroll: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub(super) commits_list: TemplateChild<gtk::ListBox>,
        /// The commits the list shows, so an update that changes none keeps its rows.
        pub(super) shown_commits: RefCell<Vec<BranchCommit>>,
        #[template_child]
        pub(super) diff_head: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) diff_path: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) diff_counts: TemplateChild<LineCounts>,
        #[template_child]
        pub(super) open_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) diff_pages: TemplateChild<gtk::Stack>,
        #[template_child]
        pub(super) diff_title: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) diff_detail: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) diff_reading: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) diff_text: TemplateChild<DiffText>,
        pub(super) model: OnceCell<HostModel>,
        pub(super) rows: RefCell<super::ShownRows>,
        /// It is showing what the model says, which isn't the user choosing a row or a
        /// view.
        pub(super) is_showing: Cell<bool>,
        /// Connected to the model, which outlives the tab's widgets.
        pub(super) handlers: RefCell<Vec<(glib::Object, glib::SignalHandlerId)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ChangesTab {
        const NAME: &'static str = "DailiesChangesTab";
        type Type = super::ChangesTab;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            ChangedFileRow::ensure_type();
            DiffText::ensure_type();
            LineCounts::ensure_type();
            klass.bind_template();
            klass.install_action("changes.open-in-editor", None, |tab, _, _| {
                tab.open_in_editor();
            });
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ChangesTab {
        fn constructed(&self) {
            self.parent_constructed();
            self.files.connect_row_selected(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |_, row| {
                    let Some(row) = row.and_then(|row| row.downcast_ref::<ChangedFileRow>()) else {
                        return;
                    };
                    if imp.is_showing.get() {
                        return;
                    }
                    let path = row.file().to_owned();
                    imp.obj().with_model(|model| async move {
                        model.select_changed_file(&path).await;
                    });
                }
            ));
            for (button, view) in self.view_buttons() {
                button.connect_toggled(glib::clone!(
                    #[weak(rename_to = imp)]
                    self,
                    move |button| {
                        if !button.is_active() || imp.is_showing.get() {
                            return;
                        }
                        imp.obj().with_model(move |model| async move {
                            model.show_changes(view).await;
                        });
                    }
                ));
            }
        }

        fn dispose(&self) {
            for (object, handler) in self.handlers.take() {
                object.disconnect(handler);
            }
        }
    }

    impl WidgetImpl for ChangesTab {}
    impl BinImpl for ChangesTab {}

    impl ChangesTab {
        /// Each view's button, and its view.
        pub(super) fn view_buttons(&self) -> [(&gtk::ToggleButton, ChangesKind); 2] {
            [
                (&self.uncommitted_button, ChangesKind::Uncommitted),
                (&self.branch_button, ChangesKind::Branch),
            ]
        }
    }
}

glib::wrapper! {
    pub struct ChangesTab(ObjectSubclass<imp::ChangesTab>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl ChangesTab {
    /// Shows the Changes tab of the session `model` selects, as the core reports it.
    pub fn set_model(&self, model: &HostModel) {
        let imp = self.imp();
        imp.model
            .set(model.clone())
            .expect("the tab shows one model");
        let changed = model.connect_changes_tab_notify(glib::clone!(
            #[weak(rename_to = tab)]
            self,
            move |model| tab.show(model.changes_tab().as_ref())
        ));
        imp.handlers
            .borrow_mut()
            .push((model.clone().upcast(), changed));
        self.show(model.changes_tab().as_ref());
    }

    /// Shows `tab`; a spinner until the core was read, and on Home.
    fn show(&self, tab: Option<&ChangesTabModel>) {
        let imp = self.imp();
        let Some(tab) = tab else {
            imp.pages.set_visible_child_name("reading");
            imp.reading.set_spinning(true);
            return;
        };
        imp.reading.set_spinning(false);
        imp.pages.set_visible_child_name("tab");
        imp.is_showing.set(true);
        self.show_views(tab);
        let is_readable = tab.problem.is_none();
        imp.totals.set_visible(tab.totals.is_some());
        if let Some(totals) = tab.totals {
            imp.totals_counts.show(Some(totals.lines));
            imp.totals_scope.set_label(totals.scope());
            imp.totals
                .update_property(&[gtk::accessible::Property::Label(&format!(
                    "{} added, {} removed {}",
                    totals.lines.added,
                    totals.lines.removed,
                    totals.scope()
                ))]);
        }
        imp.live.set_visible(tab.is_live && is_readable);
        text::show(&imp.read_problem, tab.read_problem.as_deref());
        let was = imp.open_problem.label();
        text::show(&imp.open_problem, tab.open_problem.as_deref());
        // The focus stays where it was: a screen reader says it now.
        if let Some(problem) = &tab.open_problem
            && was != *problem
        {
            self.announce(problem, gtk::AccessibleAnnouncementPriority::High);
        }
        text::show(&imp.problem, tab.problem.as_deref());
        imp.body.set_visible(is_readable);
        imp.file_count.set_label(&tab.file_count());
        text::show(&imp.empty_notice, tab.empty_notice.as_deref());
        imp.files_scroll.set_visible(!tab.files.is_empty());
        self.show_rows(tab);
        self.show_commits(tab.commits.as_deref());
        self.show_diff(tab);
        imp.is_showing.set(false);
    }

    /// Shows the views `tab` offers, with their counts, the one it shows chosen.
    fn show_views(&self, tab: &ChangesTabModel) {
        let imp = self.imp();
        imp.views.set_visible(!tab.views.is_empty());
        for (button, view) in imp.view_buttons() {
            if let Some(choice) = tab.views.iter().find(|choice| choice.kind == view) {
                button.set_label(&choice.title);
            }
            button.set_active(tab.view == view);
        }
    }

    /// Shows `tab`'s files in their rows, made again only when it lists others, and
    /// selects the row whose diff shows. A list that had the focus gives it to that row.
    fn show_rows(&self, tab: &ChangesTabModel) {
        let imp = self.imp();
        let is_same = {
            let shown = imp.rows.borrow();
            shown.session == tab.session
                && shown.view == Some(tab.view)
                && shown
                    .rows
                    .iter()
                    .map(ChangedFileRow::file)
                    .eq(tab.files.iter().map(|file| file.path.as_str()))
        };
        let had_focus = imp.files.focus_child().is_some();
        if !is_same {
            imp.files.remove_all();
            let rows: Vec<ChangedFileRow> = tab
                .files
                .iter()
                .map(|file| ChangedFileRow::new(&file.path))
                .collect();
            for row in &rows {
                imp.files.append(row);
            }
            imp.rows.replace(ShownRows {
                session: tab.session.clone(),
                view: Some(tab.view),
                rows,
            });
        }
        let rows = imp.rows.borrow().rows.clone();
        for (widget, file) in rows.iter().zip(&tab.files) {
            widget.show(file);
        }
        let selected = tab
            .selected
            .as_deref()
            .and_then(|path| rows.iter().find(|row| row.file() == path));
        imp.files.select_row(selected);
        if !is_same
            && had_focus
            && let Some(row) = selected
        {
            row.grab_focus();
        }
    }

    /// Shows `commits`, the branch view's, in their card, made again only when they
    /// change; no card in the uncommitted view.
    fn show_commits(&self, commits: Option<&[BranchCommit]>) {
        let imp = self.imp();
        imp.commits.set_visible(commits.is_some());
        let Some(commits) = commits else { return };
        imp.commits_title
            .set_label(&format!("COMMITS ON THIS BRANCH \u{b7} {}", commits.len()));
        imp.commits_title
            .update_property(&[gtk::accessible::Property::Label(&format!(
                "Commits on this branch: {}",
                commits.len()
            ))]);
        imp.commits_empty.set_visible(commits.is_empty());
        imp.commits_scroll.set_visible(!commits.is_empty());
        if *imp.shown_commits.borrow() == commits {
            return;
        }
        imp.shown_commits.replace(commits.to_vec());
        imp.commits_list.remove_all();
        let now = glib::DateTime::now_utc().map_or(0, |now| now.to_unix());
        for commit in commits {
            imp.commits_list.append(&commit_row(commit, now));
        }
    }

    /// Shows the diff pane of `tab`: the selected file's path, counts and Open in editor
    /// over its diff, or what stands in for it.
    fn show_diff(&self, tab: &ChangesTabModel) {
        let imp = self.imp();
        let file = tab.selected_file();
        imp.diff_head.set_visible(file.is_some());
        if let Some(file) = file {
            imp.diff_path.set_label(&file.path);
            imp.diff_path.set_tooltip_text(Some(&file.tooltip()));
            imp.diff_counts.show(file.lines);
            let tooltip = if file.can_open() {
                format!("Open {} in your editor", file.path)
            } else {
                "Deleted, so there is no file to open".to_owned()
            };
            imp.open_button.set_tooltip_text(Some(&tooltip));
            imp.open_button
                .update_property(&[gtk::accessible::Property::Description(&tooltip)]);
        }
        self.action_set_enabled(
            "changes.open-in-editor",
            file.is_some_and(dailies_linux_model::ChangedFile::can_open),
        );
        let message = |title: &str, detail: &str| {
            imp.diff_title.set_label(title);
            imp.diff_detail.set_label(detail);
            imp.diff_pages.set_visible_child_name("message");
        };
        imp.diff_reading
            .set_spinning(matches!(tab.diff, DiffPane::Reading));
        match &tab.diff {
            DiffPane::NoFile => message(
                "No changes",
                "Files the agent changes show up here as it edits.",
            ),
            DiffPane::Reading => imp.diff_pages.set_visible_child_name("reading"),
            DiffPane::Problem(problem) => message("Could not read the diff", problem),
            DiffPane::Binary => message("Binary file", "Its changes can't be shown as lines."),
            DiffPane::NoLineChanges => {
                message("No line changes", "Only the file's mode or name changed.");
            }
            DiffPane::Lines(diff) => {
                imp.diff_text.show(diff);
                imp.diff_pages.set_visible_child_name("lines");
            }
        }
    }

    /// Runs `call` with the model on the main loop.
    fn with_model<F, Call>(&self, call: F)
    where
        F: FnOnce(HostModel) -> Call,
        Call: Future<Output = ()> + 'static,
    {
        if let Some(model) = self.imp().model.get().cloned() {
            glib::spawn_future_local(call(model));
        }
    }

    /// Opens the selected file in the editor the settings name.
    fn open_in_editor(&self) {
        let Some(path) = self
            .imp()
            .model
            .get()
            .and_then(HostModel::changes_tab)
            .and_then(|tab| tab.selected)
        else {
            return;
        };
        self.with_model(|model| async move { model.open_in_editor(&path).await });
    }
}

/// A commit's row: its hash, over its subject and who made it how long ago, read as one.
fn commit_row(commit: &BranchCommit, now: i64) -> gtk::ListBoxRow {
    let id = gtk::Label::builder()
        .label(&commit.id)
        .valign(gtk::Align::Start)
        .selectable(true)
        .css_classes(["monospace", "commit-id"])
        .build();
    let subject = gtk::Label::builder()
        .label(&commit.subject)
        .xalign(0.0)
        .wrap(true)
        .build();
    let byline = commit.byline(now);
    let by = gtk::Label::builder()
        .label(&byline)
        .xalign(0.0)
        .css_classes(["dim-label", "caption"])
        .build();
    let text = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .build();
    text.append(&subject);
    text.append(&by);
    let line = gtk::Box::builder().spacing(10).build();
    line.append(&id);
    line.append(&text);
    let row = gtk::ListBoxRow::builder()
        .child(&line)
        .activatable(false)
        .build();
    row.update_property(&[gtk::accessible::Property::Label(&format!(
        "{} {}, {byline}",
        commit.id, commit.subject
    ))]);
    row
}
