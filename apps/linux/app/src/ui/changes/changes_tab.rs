//! A session's Changes tab: the model's [`ChangesTab`] of the selected session, shown
//! again each time it changes, which the core's events make it do as the agent edits. Its
//! rows stay while the view lists the same files, so the row with the focus keeps it
//! through every update. Choosing a row shows its diff; `changes.open-in-editor` opens the
//! selected file in the editor. Its Unified / Split buttons lay every session's diffs out,
//! which the model remembers.
//!
//! In the uncommitted view, a row's check box activates `changes.toggle-staged`,
//! `changes.stage-all` and `changes.unstage-all` move every file, and `changes.discard`
//! discards the selected file once the user confirms. The commit bar's `changes.commit`,
//! `changes.commit-and-push` and `changes.push` send the branch; Enter in the message
//! commits. Each is a focusable button, and a screen reader hears what each did.

use std::future::{Future, ready};

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{
    BranchCommit, ChangesKind, ChangesTab as ChangesTabModel, CommitBar, DiffLayout, DiffPane,
    DiscardConfirmation, FileAction, HostModel, PushButton,
};
use gtk::glib;

/// What the commit bar sends.
#[derive(Debug, Clone, Copy)]
enum Sending {
    /// Commit, with the message typed.
    Commit,
    /// Commit & push, with the message typed.
    CommitAndPush,
    /// Push.
    Push,
}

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
    use dailies_linux_model::{BranchCommit, ChangesKind, DiffLayout, FileAction, HostModel};
    use gtk::glib;
    use gtk::prelude::*;

    use super::Sending;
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
        pub(super) unified_button: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub(super) split_button: TemplateChild<gtk::ToggleButton>,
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
        pub(super) action_problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) body: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) file_count: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) unstage_all_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) stage_all_button: TemplateChild<gtk::Button>,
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
        pub(super) discard_button: TemplateChild<gtk::Button>,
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
        #[template_child]
        pub(super) commit_bar: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) commit_failure_scroll: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub(super) commit_failure: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) push_refused: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) commit_form: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) message: TemplateChild<gtk::Entry>,
        #[template_child]
        pub(super) commit_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) commit_and_push_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) push_spacer: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) push_button: TemplateChild<gtk::Button>,
        pub(super) model: OnceCell<HostModel>,
        pub(super) rows: RefCell<super::ShownRows>,
        /// The session whose commit message the message field holds: another session's
        /// tab starts with an empty one.
        pub(super) message_session: RefCell<String>,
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
            klass.install_action(
                "changes.toggle-staged",
                Some(glib::VariantTy::STRING),
                |tab, _, path| {
                    if let Some(path) = path.and_then(glib::Variant::get::<String>) {
                        tab.toggle_staged(path);
                    }
                },
            );
            klass.install_action("changes.stage-all", None, |tab, _, _| {
                tab.act_on_all(FileAction::Stage);
            });
            klass.install_action("changes.unstage-all", None, |tab, _, _| {
                tab.act_on_all(FileAction::Unstage);
            });
            klass.install_action("changes.discard", None, |tab, _, _| tab.discard());
            klass.install_action("changes.commit", None, |tab, _, _| {
                tab.send(Sending::Commit);
            });
            klass.install_action("changes.commit-and-push", None, |tab, _, _| {
                tab.send(Sending::CommitAndPush);
            });
            klass.install_action("changes.push", None, |tab, _, _| tab.send(Sending::Push));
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
            // Commit and Commit & push need a message.
            self.message.connect_changed(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |_| {
                    let tab = imp.obj();
                    let bar = tab.tab_model().and_then(|shown| shown.commit_bar);
                    tab.enable_commit_actions(bar.as_ref());
                }
            ));
            self.message.connect_activate(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |_| imp.obj().send(Sending::Commit)
            ));
            for (button, layout) in self.layout_buttons() {
                button.connect_toggled(glib::clone!(
                    #[weak(rename_to = imp)]
                    self,
                    move |button| {
                        if !button.is_active() || imp.is_showing.get() {
                            return;
                        }
                        imp.obj().with_model(move |model| async move {
                            model.set_diff_layout(layout).await;
                        });
                    }
                ));
            }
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
        /// Each diff layout's button, and its layout.
        pub(super) fn layout_buttons(&self) -> [(&gtk::ToggleButton, DiffLayout); 2] {
            [
                (&self.unified_button, DiffLayout::Unified),
                (&self.split_button, DiffLayout::Split),
            ]
        }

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
        let laid_out = model.connect_diff_layout_notify(glib::clone!(
            #[weak(rename_to = tab)]
            self,
            move |model| tab.show_layout(model.diff_layout())
        ));
        imp.handlers.borrow_mut().extend([
            (model.clone().upcast(), changed),
            (model.clone().upcast(), laid_out),
        ]);
        self.show_layout(model.diff_layout());
        self.show(model.changes_tab().as_ref());
    }

    /// Lays diffs out as `layout`, and shows which it is.
    fn show_layout(&self, layout: DiffLayout) {
        let imp = self.imp();
        let was_showing = imp.is_showing.replace(true);
        for (button, shown) in imp.layout_buttons() {
            button.set_active(shown == layout);
        }
        imp.is_showing.set(was_showing);
        imp.diff_text.set_layout(layout);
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
        if *imp.message_session.borrow() != tab.session {
            imp.message_session.replace(tab.session.clone());
            imp.message.set_text("");
        }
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
        let was = imp.action_problem.label();
        text::show(&imp.action_problem, tab.action_problem.as_deref());
        if let Some(problem) = &tab.action_problem
            && was != *problem
        {
            self.announce(problem, gtk::AccessibleAnnouncementPriority::High);
        }
        text::show(&imp.problem, tab.problem.as_deref());
        imp.body.set_visible(is_readable);
        imp.file_count.set_label(&tab.file_count());
        for (button, action, is_offered) in [
            (
                &imp.stage_all_button,
                "changes.stage-all",
                tab.can_stage_all(),
            ),
            (
                &imp.unstage_all_button,
                "changes.unstage-all",
                tab.can_unstage_all(),
            ),
        ] {
            button.set_visible(is_offered);
            self.action_set_enabled(action, is_offered);
        }
        text::show(&imp.empty_notice, tab.empty_notice.as_deref());
        imp.files_scroll.set_visible(!tab.files.is_empty());
        self.show_rows(tab);
        self.show_commits(tab.commits.as_deref());
        self.show_diff(tab);
        self.show_commit_bar(tab.commit_bar.as_ref());
        imp.is_showing.set(false);
    }

    /// Shows `bar`, the commit bar, or hides it when the tab has none: the commit form in
    /// the uncommitted view, Push while there is something to push, why Dailies won't push,
    /// and why the last commit or push failed, which a screen reader hears.
    fn show_commit_bar(&self, bar: Option<&CommitBar>) {
        let imp = self.imp();
        imp.commit_bar.set_visible(bar.is_some());
        self.enable_commit_actions(bar);
        let Some(bar) = bar else { return };
        imp.commit_form.set_visible(bar.staged.is_some());
        imp.push_spacer.set_visible(bar.staged.is_none());
        imp.commit_button.set_label(&bar.commit_label());
        imp.commit_button
            .set_tooltip_text(Some(bar.commit_tooltip()));
        imp.commit_and_push_button
            .set_tooltip_text(Some(bar.commit_and_push_tooltip()));
        imp.push_button.set_visible(bar.push.is_some());
        if let Some(push) = &bar.push {
            imp.push_button.set_label(&push.label);
            imp.push_button.set_tooltip_text(Some(&push.tooltip));
        }
        let refused = bar.push.as_ref().and_then(PushButton::refusal_notice);
        text::show(&imp.push_refused, refused.as_deref());
        let was = imp.commit_failure.label();
        imp.commit_failure_scroll.set_visible(bar.failure.is_some());
        imp.commit_failure
            .set_label(bar.failure.as_deref().unwrap_or_default());
        if let Some(failure) = &bar.failure
            && was != *failure
        {
            self.announce(failure, gtk::AccessibleAnnouncementPriority::High);
        }
    }

    /// Enables Commit, Commit & push and Push as `bar` offers them with the message typed.
    fn enable_commit_actions(&self, bar: Option<&CommitBar>) {
        let message = self.imp().message.text();
        let offers =
            |offers: fn(&CommitBar, &str) -> bool| bar.is_some_and(|bar| offers(bar, &message));
        self.action_set_enabled("changes.commit", offers(CommitBar::can_commit));
        self.action_set_enabled(
            "changes.commit-and-push",
            offers(CommitBar::can_commit_and_push),
        );
        self.action_set_enabled("changes.push", offers(|bar, _| bar.can_push()));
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
        let can_discard = file.is_some_and(|file| file.actions().contains(&FileAction::Discard));
        imp.discard_button.set_visible(can_discard);
        self.action_set_enabled("changes.discard", can_discard);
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

impl ChangesTab {
    /// The model's Changes tab of the selected session, as it is now.
    fn tab_model(&self) -> Option<ChangesTabModel> {
        self.imp().model.get().and_then(HostModel::changes_tab)
    }

    /// Stages or unstages the file at `path`, as its check box does.
    fn toggle_staged(&self, path: String) {
        let toggle = self.tab_model().and_then(|tab| tab.file(&path)?.toggle());
        let Some(action) = toggle else { return };
        // Staging never asks.
        self.with_model(move |model| async move {
            model.act_on_file(&path, action, |_| ready(false)).await;
        });
    }

    /// Stages or unstages every file, as Stage all and Unstage all do.
    fn act_on_all(&self, action: FileAction) {
        self.with_model(move |model| async move { model.act_on_all(action).await });
    }

    /// Discards the selected file once the user confirms, as Discard file does.
    fn discard(&self) {
        let Some(path) = self.tab_model().and_then(|tab| tab.selected) else {
            return;
        };
        let asking = self.clone();
        self.with_model(move |model| async move {
            model
                .act_on_file(&path, FileAction::Discard, move |confirmation| {
                    ask_discard(asking, confirmation)
                })
                .await;
        });
    }

    /// Has the model do `sending` with the message typed, and a screen reader hears what
    /// was done. A commit that went in clears the message, unless the field has since
    /// moved to another session or been typed in.
    fn send(&self, sending: Sending) {
        let imp = self.imp();
        let message = imp.message.text().to_string();
        let session = imp.message_session.borrow().clone();
        let tab = self.clone();
        self.with_model(move |model| async move {
            let (done, is_commit) = match sending {
                Sending::Commit => (model.commit(&message).await, true),
                Sending::CommitAndPush => (model.commit_and_push(&message).await, true),
                Sending::Push => (model.push().await, false),
            };
            let Some(done) = done else { return };
            let imp = tab.imp();
            if is_commit
                && *imp.message_session.borrow() == session
                && imp.message.text() == message
            {
                imp.message.set_text("");
            }
            tab.announce(&done, gtk::AccessibleAnnouncementPriority::Medium);
        });
    }
}

/// Asks over `tab` whether to discard a file, as `confirmation` says; whether the user
/// confirmed. Cancel is the default.
async fn ask_discard(tab: ChangesTab, confirmation: DiscardConfirmation) -> bool {
    let dialog = adw::AlertDialog::new(Some(&confirmation.heading), Some(&confirmation.body));
    dialog.add_responses(&[("cancel", "Cancel"), ("discard", "Discard")]);
    dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.choose_future(Some(&tab)).await == "discard"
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
