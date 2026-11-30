//! Keep: the model's [`Keep`], its fields bound to it and the core's Keep check, conflicts
//! and refusals shown as it reports them. Keeping goes through the model; once the core kept
//! the session the dialog shows what keeping did, and emits `kept` for the window to say so.

use std::sync::LazyLock;

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{
    HostModel, Keep, KeepBody, KeepStrategy, KeptSummary, Landed, MergePlace, Precondition,
};
use glib::subclass::Signal;
use gtk::glib;

use crate::ui::shared::text::show;

/// Shows what a property of the model's [`Keep`] says.
type Show = fn(&KeepDialog, &Keep);

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};

    use adw::prelude::*;
    use adw::subclass::prelude::*;
    use dailies_linux_model::{HostModel, Keep};
    use gtk::glib;

    use super::{LazyLock, Signal};

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/keep/keep_dialog.ui")]
    pub struct KeepDialog {
        #[template_child]
        pub(super) cancel_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) keep_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) done_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) check_again_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) working: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) pages: TemplateChild<gtk::Stack>,
        #[template_child]
        pub(super) check_problem: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub(super) subtitle: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) conflict: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) conflict_files: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) conflict_asked: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) ask_agent_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) rebase_request_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) rebase_request: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) hook_failure: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) hook_output: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) skip_hooks_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) refused_banner: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) blocked: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) merge_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) nothing_to_merge: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) strategy_list: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) merge_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) squash_check: TemplateChild<gtk::CheckButton>,
        #[template_child]
        pub(super) merge_check: TemplateChild<gtk::CheckButton>,
        #[template_child]
        pub(super) rebase_check: TemplateChild<gtk::CheckButton>,
        #[template_child]
        pub(super) squash_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) squash_message: TemplateChild<gtk::TextView>,
        #[template_child]
        pub(super) uncommitted_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) uncommitted_heading: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) commit_message: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub(super) landed_merged: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) landed_confirm: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) confirm_reason: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) confirm_merged: TemplateChild<gtk::CheckButton>,
        #[template_child]
        pub(super) place_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) place_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) preconditions: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) refused_note: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) cleanup_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) cleanup: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) footnote: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) kept_subtitle: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) kept_removed: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) kept_left: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) kept_failed: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) kept_reminder: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) kept_commands: TemplateChild<gtk::ListBox>,
        pub(super) model: OnceCell<HostModel>,
        pub(super) keep: OnceCell<Keep>,
        /// The clean-up rows' check boxes, by the kind of item they tick.
        pub(super) cleanup_checks: RefCell<Vec<(String, gtk::CheckButton)>>,
        /// A check box is being set from the model, so its change isn't the user's.
        pub(super) is_syncing: Cell<bool>,
        pub(super) is_closed: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for KeepDialog {
        const NAME: &'static str = "DailiesKeepDialog";
        type Type = super::KeepDialog;
        type ParentType = adw::Dialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[gtk::template_callbacks]
    impl KeepDialog {
        #[template_callback]
        fn cancel(&self) {
            self.obj().close();
        }

        #[template_callback]
        fn keep(&self) {
            self.obj().keep(false);
        }

        #[template_callback]
        fn keep_without_hooks(&self) {
            self.obj().keep(true);
        }

        #[template_callback]
        fn check_again(&self) {
            self.obj().check_again();
        }

        #[template_callback]
        fn ask_agent(&self) {
            self.obj().ask_agent();
        }

        #[template_callback]
        fn copy_request(&self) {
            let obj = self.obj();
            obj.clipboard().set_text(&self.rebase_request.label());
            obj.announce(
                "Copied the rebase request",
                gtk::AccessibleAnnouncementPriority::Medium,
            );
        }
    }

    impl ObjectImpl for KeepDialog {
        fn signals() -> &'static [Signal] {
            static SIGNALS: LazyLock<Vec<Signal>> = LazyLock::new(|| {
                // The core kept the session: what to tell the user.
                vec![
                    Signal::builder("kept")
                        .param_types([String::static_type()])
                        .build(),
                ]
            });
            SIGNALS.as_ref()
        }
    }

    impl WidgetImpl for KeepDialog {}

    impl AdwDialogImpl for KeepDialog {
        /// Closed by Escape, Cancel or Done: the model closes Keep, which keeps nothing that
        /// wasn't kept already.
        fn closed(&self) {
            self.parent_closed();
            self.is_closed.set(true);
            let (Some(model), Some(keep)) = (self.model.get(), self.keep.get()) else {
                return;
            };
            if model.keep().as_ref() == Some(keep) {
                model.close_dialog();
            }
        }
    }
}

glib::wrapper! {
    pub struct KeepDialog(ObjectSubclass<imp::KeepDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl KeepDialog {
    /// The dialog showing `keep`, which `model` keeps.
    pub fn new(model: &HostModel, keep: &Keep) -> Self {
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        imp.model.set(model.clone()).expect("set once");
        imp.keep.set(keep.clone()).expect("set once");
        dialog.bind(keep);
        dialog
    }

    /// Closes the dialog, as the model did, unless the user closed it already.
    pub fn dismiss(&self) {
        if !self.imp().is_closed.get() {
            self.force_close();
        }
    }

    /// Calls `handler` with what to tell the user once the core kept the session.
    pub fn connect_kept<F: Fn(&Self, &str) + 'static>(&self, handler: F) -> glib::SignalHandlerId {
        self.connect_closure(
            "kept",
            false,
            glib::closure_local!(move |dialog: &Self, done: String| handler(dialog, &done)),
        )
    }

    /// Binds the fields to `keep`, and the rest to what it shows. Both live as long as the
    /// dialog, so the bindings and handlers need no disconnecting.
    fn bind(&self, keep: &Keep) {
        let imp = self.imp();
        keep.bind_property("squash-message", &imp.squash_message.buffer(), "text")
            .bidirectional()
            .sync_create()
            .build();
        keep.bind_property("commit-message", &*imp.commit_message, "text")
            .bidirectional()
            .sync_create()
            .build();
        keep.bind_property("is-merge-confirmed", &*imp.confirm_merged, "active")
            .bidirectional()
            .sync_create()
            .build();
        keep.bind_property("can-keep", &*imp.keep_button, "sensitive")
            .sync_create()
            .build();
        keep.bind_property("is-keeping", self, "can-close")
            .invert_boolean()
            .sync_create()
            .build();
        for (check, strategy) in [
            (&*imp.squash_check, KeepStrategy::Squash),
            (&*imp.merge_check, KeepStrategy::Merge),
            (&*imp.rebase_check, KeepStrategy::Rebase),
        ] {
            check.connect_toggled(glib::clone!(
                #[weak(rename_to = dialog)]
                self,
                #[weak]
                keep,
                move |check| {
                    if check.is_active() && !dialog.imp().is_syncing.get() {
                        keep.set_strategy(strategy);
                    }
                }
            ));
        }
        let shown: [(&str, Show); 9] = [
            ("strategy", Self::show_strategy),
            ("check", Self::show_check),
            ("check-problem", Self::show_page),
            ("kept", Self::show_kept),
            ("cleanup", Self::show_cleanup),
            ("conflict", Self::show_conflict),
            ("hook-failure", Self::show_hook_failure),
            ("problem", Self::show_problem),
            ("is-checking", Self::show_working),
        ];
        for (property, show) in shown {
            keep.connect_notify_local(
                Some(property),
                glib::clone!(
                    #[weak(rename_to = dialog)]
                    self,
                    move |keep, _| show(&dialog, keep)
                ),
            );
        }
        keep.connect_is_keeping_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |keep| dialog.show_working(keep)
        ));
        self.show_strategy(keep);
        self.show_check(keep);
        self.show_cleanup(keep);
        self.show_conflict(keep);
        self.show_hook_failure(keep);
        self.show_problem(keep);
        self.show_working(keep);
        self.show_kept(keep);
    }

    /// Shows the page for where Keep is: reading its check, why it couldn't, the form, or
    /// what keeping did.
    fn show_page(&self, keep: &Keep) {
        let imp = self.imp();
        let page = if keep.kept().is_some() {
            "kept"
        } else if keep.check().is_some() {
            "form"
        } else if let Some(problem) = keep.check_problem() {
            imp.check_problem.set_description(Some(&problem));
            "check-problem"
        } else {
            "checking"
        };
        imp.pages.set_visible_child_name(page);
    }

    /// Ticks the strategy the model has, and shows the squash message only for a squash.
    fn show_strategy(&self, keep: &Keep) {
        let imp = self.imp();
        let check = match keep.strategy() {
            KeepStrategy::Squash => &imp.squash_check,
            KeepStrategy::Merge => &imp.merge_check,
            KeepStrategy::Rebase => &imp.rebase_check,
        };
        self.syncing(|| check.set_active(true));
        let is_merging = keep.check().is_some_and(
            |check| matches!(&check.body, KeepBody::Merge(merging) if !merging.is_nothing_to_merge),
        );
        imp.squash_section
            .set_visible(is_merging && keep.strategy() == KeepStrategy::Squash);
    }

    /// Shows the Keep check: what keeping does, and the parts its body calls for.
    fn show_check(&self, keep: &Keep) {
        self.show_page(keep);
        let Some(check) = keep.check() else { return };
        let imp = self.imp();
        if keep.kept().is_none() {
            self.set_title(&check.title);
        }
        imp.subtitle.set_label(&check.subtitle);
        imp.keep_button.set_label(&check.keep_label);
        imp.check_again_button.set_visible(check.can_check_again);
        let (mut refusal, mut merging, mut landed, mut place, mut note) =
            (None, None, None, None, None);
        match &check.body {
            KeepBody::Merge(merge) => {
                merging = Some(merge);
                place = merge.place.as_ref();
            }
            KeepBody::Landed(how) => landed = Some(how),
            KeepBody::CleanUp => {}
            KeepBody::Refused(refused) => {
                refusal = Some(refused);
                place = refused.place.as_ref();
                note = refused.note.as_deref();
            }
        }
        show(
            &imp.refused_banner,
            refusal.map(|refused| refused.banner.as_str()),
        );
        show(
            &imp.blocked,
            refusal.and_then(|refused| refused.blocked.as_deref()),
        );
        imp.merge_section.set_visible(merging.is_some());
        if let Some(merging) = merging {
            imp.nothing_to_merge
                .set_visible(merging.is_nothing_to_merge);
            imp.strategy_list.set_visible(!merging.is_nothing_to_merge);
            imp.merge_row.set_subtitle(&merging.merge_detail);
            imp.uncommitted_section
                .set_visible(merging.uncommitted.is_some());
            imp.uncommitted_heading
                .set_label(merging.uncommitted.as_deref().unwrap_or_default());
        }
        show(
            &imp.landed_merged,
            landed.and_then(|landed| match landed {
                Landed::Merged(text) => Some(text.as_str()),
                Landed::Confirm { .. } => None,
            }),
        );
        let confirm = landed.and_then(|landed| match landed {
            Landed::Confirm { reason, label } => Some((reason, label)),
            Landed::Merged(_) => None,
        });
        imp.landed_confirm.set_visible(confirm.is_some());
        if let Some((reason, label)) = confirm {
            imp.confirm_reason.set_label(reason);
            imp.confirm_merged.set_label(Some(label));
        }
        self.show_place(place);
        show(&imp.refused_note, note);
        // Refused, nothing changes: there is nothing to clean up yet.
        let has_cleanup = refusal.is_none();
        imp.cleanup_section.set_visible(has_cleanup);
        show(
            &imp.footnote,
            has_cleanup.then_some(check.footnote.as_str()),
        );
        self.show_strategy(keep);
    }

    /// Lists where the merge runs and the main checkout's preconditions there, each with
    /// whether it passed, what to do, and End for an active single session.
    fn show_place(&self, place: Option<&MergePlace>) {
        let imp = self.imp();
        imp.place_section.set_visible(place.is_some());
        imp.preconditions.remove_all();
        let Some(place) = place else { return };
        imp.place_label.set_label(&place.label);
        imp.preconditions
            .set_visible(!place.preconditions.is_empty());
        for precondition in &place.preconditions {
            imp.preconditions
                .append(&self.precondition_row(precondition));
        }
    }

    fn precondition_row(&self, precondition: &Precondition) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&precondition.title))
            .activatable(false)
            .build();
        if let Some(fix) = &precondition.fix {
            row.set_subtitle(&glib::markup_escape_text(fix));
        }
        let (icon, class, said) = if precondition.is_passed {
            ("object-select-symbolic", "success", "Passed")
        } else {
            ("window-close-symbolic", "error", "Failed")
        };
        let mark = gtk::Image::from_icon_name(icon);
        mark.set_css_classes(&["keep-mark", class]);
        mark.update_property(&[gtk::accessible::Property::Label(said)]);
        mark.set_accessible_role(gtk::AccessibleRole::Img);
        row.add_prefix(&mark);
        for single in &precondition.endable {
            let end = gtk::Button::builder()
                .label("End")
                .valign(gtk::Align::Center)
                .build();
            end.update_property(&[gtk::accessible::Property::Label(&format!(
                "End {}",
                single.name
            ))]);
            let session = single.session.clone();
            end.connect_clicked(glib::clone!(
                #[weak(rename_to = dialog)]
                self,
                move |button| {
                    let Some(model) = dialog.imp().model.get().cloned() else {
                        return;
                    };
                    button.set_sensitive(false);
                    let session = session.clone();
                    glib::spawn_future_local(glib::clone!(
                        #[weak]
                        button,
                        async move {
                            model.end_for_keep(&session).await;
                            // Refused, End can be tried again; ended, its row goes.
                            button.set_sensitive(true);
                        }
                    ));
                }
            ));
            row.add_suffix(&end);
        }
        row
    }

    /// Lists the clean-up items with their check boxes, or ticks them as the model now has
    /// them, so the focus stays on the box just ticked.
    fn show_cleanup(&self, keep: &Keep) {
        let imp = self.imp();
        let Some(cleanup) = keep.cleanup() else {
            return;
        };
        let kinds: Vec<&str> = cleanup.rows.iter().map(|row| row.kind.as_str()).collect();
        let is_listed = imp
            .cleanup_checks
            .borrow()
            .iter()
            .map(|(kind, _)| kind.as_str())
            .eq(kinds.iter().copied());
        if is_listed {
            let checks = imp.cleanup_checks.borrow().clone();
            self.syncing(|| {
                for ((_, check), row) in checks.iter().zip(&cleanup.rows) {
                    check.set_active(row.is_ticked);
                }
            });
            return;
        }
        imp.cleanup.remove_all();
        let mut checks = Vec::new();
        for item in &cleanup.rows {
            let mut subtitle: Vec<&str> = item.name.iter().map(String::as_str).collect();
            subtitle.extend(item.required.as_deref());
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&item.title))
                .subtitle(glib::markup_escape_text(&subtitle.join("\n")))
                .subtitle_selectable(true)
                .build();
            let check = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                .active(item.is_ticked)
                .sensitive(item.required.is_none())
                .build();
            check.update_relation(&[gtk::accessible::Relation::LabelledBy(&[row.upcast_ref()])]);
            row.add_prefix(&check);
            row.set_activatable_widget(Some(&check));
            let kind = item.kind.clone();
            check.connect_toggled(glib::clone!(
                #[weak(rename_to = dialog)]
                self,
                #[weak]
                keep,
                move |_| {
                    if !dialog.imp().is_syncing.get() {
                        keep.toggle_cleanup(&kind);
                    }
                }
            ));
            imp.cleanup.append(&row);
            checks.push((item.kind.clone(), check));
        }
        imp.cleanup_checks.replace(checks);
    }

    /// Shows the conflict merging found, and asking the agent to rebase.
    fn show_conflict(&self, keep: &Keep) {
        let imp = self.imp();
        let conflict = keep.conflict();
        imp.conflict.set_visible(conflict.is_some());
        let Some(conflict) = conflict else { return };
        imp.conflict_files.set_label(&conflict.files.join("\n"));
        show(&imp.conflict_asked, conflict.asked.as_deref());
        imp.ask_agent_button
            .set_visible(conflict.can_ask_agent && conflict.asked.is_none());
        imp.ask_agent_button.set_sensitive(true);
        imp.rebase_request_box.set_visible(!conflict.can_ask_agent);
        imp.rebase_request.set_label(&conflict.rebase_request);
        if conflict.asked.is_none() {
            self.announce(
                &format!(
                    "Nothing changed: merging conflicts in {}",
                    conflict.files.join(", ")
                ),
                gtk::AccessibleAnnouncementPriority::High,
            );
        }
    }

    fn show_hook_failure(&self, keep: &Keep) {
        let imp = self.imp();
        let failure = keep.hook_failure();
        imp.hook_failure.set_visible(failure.is_some());
        imp.hook_output
            .set_label(failure.as_deref().unwrap_or_default());
        if failure.is_some() {
            self.announce(
                "The merge is done, but a before_delete hook failed, so nothing was removed",
                gtk::AccessibleAnnouncementPriority::High,
            );
        }
    }

    fn show_problem(&self, keep: &Keep) {
        let problem = keep.problem();
        show(&self.imp().problem, problem.as_deref());
        // Nothing has the focus on it: a screen reader says it now.
        if let Some(problem) = problem {
            self.announce(&problem, gtk::AccessibleAnnouncementPriority::High);
        }
    }

    fn show_working(&self, keep: &Keep) {
        let imp = self.imp();
        let is_working = keep.is_checking() || keep.is_keeping();
        imp.working.set_visible(is_working);
        imp.working.set_spinning(is_working);
        imp.check_again_button.set_sensitive(!is_working);
        imp.skip_hooks_button.set_sensitive(!keep.is_keeping());
    }

    /// Shows what keeping did in place of the form, and Done.
    fn show_kept(&self, keep: &Keep) {
        self.show_page(keep);
        let Some(kept) = keep.kept() else { return };
        let imp = self.imp();
        self.set_title(&kept.title);
        imp.cancel_button.set_visible(false);
        imp.keep_button.set_visible(false);
        imp.check_again_button.set_visible(false);
        imp.done_button.set_visible(true);
        self.set_default_widget(Some(&*imp.done_button));
        imp.done_button.grab_focus();
        self.show_summary(&kept);
    }

    fn show_summary(&self, kept: &KeptSummary) {
        let imp = self.imp();
        imp.kept_subtitle.set_label(&kept.subtitle);
        imp.kept_removed.set_label(&kept.removed);
        show(&imp.kept_left, kept.left_behind.as_deref());
        let failed = (!kept.failed.is_empty()).then(|| {
            format!(
                "Dailies couldn't remove everything; keep the session again to retry:\n{}",
                kept.failed.join("\n")
            )
        });
        show(&imp.kept_failed, failed.as_deref());
        imp.kept_reminder.set_label(&kept.reminder);
        imp.kept_commands.remove_all();
        imp.kept_commands.set_visible(!kept.commands.is_empty());
        for command in &kept.commands {
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&command.command))
                .subtitle(glib::markup_escape_text(&command.reason))
                .title_selectable(true)
                .build();
            row.add_css_class("monospace-title");
            let copy = gtk::Button::builder()
                .label("Copy")
                .valign(gtk::Align::Center)
                .build();
            copy.update_property(&[gtk::accessible::Property::Label(&format!(
                "Copy {}",
                command.command
            ))]);
            let text = command.command.clone();
            copy.connect_clicked(move |button| {
                button.clipboard().set_text(&text);
                button.announce(
                    &format!("Copied {text}"),
                    gtk::AccessibleAnnouncementPriority::Medium,
                );
            });
            row.add_suffix(&copy);
            imp.kept_commands.append(&row);
        }
        self.announce(
            &format!("{}. {}", kept.title, kept.removed),
            gtk::AccessibleAnnouncementPriority::Medium,
        );
    }

    /// Keeps the session, skipping the `before_delete` hooks when `skipping_hooks`.
    fn keep(&self, skipping_hooks: bool) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[strong(rename_to = dialog)]
            self,
            async move {
                if let Some(done) = model.confirm_keep(skipping_hooks).await {
                    dialog.emit_by_name::<()>("kept", &[&done]);
                }
            }
        ));
    }

    fn check_again(&self) {
        let Some(keep) = self.imp().keep.get().cloned() else {
            return;
        };
        glib::spawn_future_local(async move { keep.read_check().await });
    }

    fn ask_agent(&self) {
        let Some(keep) = self.imp().keep.get().cloned() else {
            return;
        };
        self.imp().ask_agent_button.set_sensitive(false);
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            async move {
                keep.ask_agent_to_rebase().await;
                // Refused, the user can ask again; asked, the button is gone.
                dialog.imp().ask_agent_button.set_sensitive(true);
            }
        ));
    }

    /// Runs `change`, which sets a check box from the model, so it doesn't pick it again.
    fn syncing(&self, change: impl FnOnce()) {
        let imp = self.imp();
        let was_syncing = imp.is_syncing.replace(true);
        change();
        imp.is_syncing.set(was_syncing);
    }
}
