//! Cut: the model's [`Cut`], listing exactly what cutting loses as the core lists it, and
//! cutting only when the user asks. Cutting goes through the model; once the core cut the
//! session entirely the model closes the dialog, which emits `cut` for the window to say
//! so. A failing hook offers to cut without the hooks; a partly done cut shows what is left.

use std::sync::LazyLock;

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{Cut, CutLosses, HostModel, Loss, PartlyCut};
use glib::subclass::Signal;
use gtk::glib;

use crate::ui::shared::text::show;

/// Shows what a property of the model's [`Cut`] says.
type Show = fn(&CutDialog, &Cut);

mod imp {
    use std::cell::{Cell, OnceCell};

    use adw::prelude::*;
    use adw::subclass::prelude::*;
    use dailies_linux_model::{Cut, HostModel};
    use gtk::glib;

    use super::{LazyLock, Signal};

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/cut/cut_dialog.ui")]
    pub struct CutDialog {
        #[template_child]
        pub(super) cancel_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) cut_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) skip_hooks_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) done_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) working: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) pages: TemplateChild<gtk::Stack>,
        #[template_child]
        pub(super) losses_problem: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub(super) intro: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) losses: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) nothing: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) kept_branch: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) footnote: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) hook_failure: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) hook_output: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) partly_removed: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) partly_left: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) partly_kept_branch: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) partly_note: TemplateChild<gtk::Label>,
        pub(super) model: OnceCell<HostModel>,
        pub(super) cut: OnceCell<Cut>,
        pub(super) is_closed: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CutDialog {
        const NAME: &'static str = "DailiesCutDialog";
        type Type = super::CutDialog;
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
    impl CutDialog {
        #[template_callback]
        fn cancel(&self) {
            self.obj().close();
        }

        #[template_callback]
        fn cut(&self) {
            self.obj().cut(false);
        }

        #[template_callback]
        fn cut_without_hooks(&self) {
            self.obj().cut(true);
        }
    }

    impl ObjectImpl for CutDialog {
        fn signals() -> &'static [Signal] {
            static SIGNALS: LazyLock<Vec<Signal>> = LazyLock::new(|| {
                // The core cut the session entirely: what to tell the user.
                vec![
                    Signal::builder("cut")
                        .param_types([String::static_type()])
                        .build(),
                ]
            });
            SIGNALS.as_ref()
        }
    }

    impl WidgetImpl for CutDialog {}

    impl AdwDialogImpl for CutDialog {
        /// Closed by Escape, Cancel or Done: the model closes Cut, which cuts nothing.
        fn closed(&self) {
            self.parent_closed();
            self.is_closed.set(true);
            let (Some(model), Some(cut)) = (self.model.get(), self.cut.get()) else {
                return;
            };
            if model.cut().as_ref() == Some(cut) {
                model.close_dialog();
            }
        }
    }
}

glib::wrapper! {
    pub struct CutDialog(ObjectSubclass<imp::CutDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl CutDialog {
    /// The dialog showing `cut`, which `model` keeps.
    pub fn new(model: &HostModel, cut: &Cut) -> Self {
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        imp.model.set(model.clone()).expect("set once");
        imp.cut.set(cut.clone()).expect("set once");
        dialog.bind(cut);
        dialog
    }

    /// Closes the dialog, as the model did, unless the user closed it already.
    pub fn dismiss(&self) {
        if !self.imp().is_closed.get() {
            self.force_close();
        }
    }

    /// Calls `handler` with what to tell the user once the core cut the session entirely.
    pub fn connect_cut<F: Fn(&Self, &str) + 'static>(&self, handler: F) -> glib::SignalHandlerId {
        self.connect_closure(
            "cut",
            false,
            glib::closure_local!(move |dialog: &Self, done: String| handler(dialog, &done)),
        )
    }

    /// Shows what `cut` says, as it changes. It lives as long as the dialog, so the bindings
    /// and handlers need no disconnecting.
    fn bind(&self, cut: &Cut) {
        let imp = self.imp();
        cut.bind_property("can-cut", &*imp.cut_button, "sensitive")
            .sync_create()
            .build();
        cut.bind_property("can-cut", &*imp.skip_hooks_button, "sensitive")
            .sync_create()
            .build();
        cut.bind_property("is-cutting", self, "can-close")
            .invert_boolean()
            .sync_create()
            .build();
        cut.bind_property("is-cutting", &*imp.cancel_button, "sensitive")
            .invert_boolean()
            .sync_create()
            .build();
        let shown: [(&str, Show); 6] = [
            ("losses", Self::show_losses),
            ("losses-problem", Self::show_losses_problem),
            ("partly-cut", Self::show_partly_cut),
            ("hook-failure", Self::show_hook_failure),
            ("problem", Self::show_problem),
            ("is-cutting", Self::show_working),
        ];
        for (property, show) in shown {
            cut.connect_notify_local(
                Some(property),
                glib::clone!(
                    #[weak(rename_to = dialog)]
                    self,
                    move |cut, _| show(&dialog, cut)
                ),
            );
        }
        for (_, show) in shown {
            show(self, cut);
        }
    }

    /// Shows the page for where Cut is: reading the losses, why it couldn't, the losses, or
    /// what a partly done cut did.
    fn show_page(&self, cut: &Cut) {
        let imp = self.imp();
        let page = if cut.partly_cut().is_some() {
            "partly-cut"
        } else if cut.losses().is_some() {
            "losses"
        } else if let Some(problem) = cut.losses_problem() {
            imp.losses_problem.set_description(Some(&problem));
            "losses-problem"
        } else {
            "reading"
        };
        imp.pages.set_visible_child_name(page);
        self.show_buttons(cut);
    }

    /// Says why the losses couldn't be read, and that nothing can be cut.
    fn show_losses_problem(&self, cut: &Cut) {
        self.show_page(cut);
        if let Some(problem) = cut.losses_problem() {
            self.announce(
                &format!("Dailies couldn't read what cutting loses: {problem}"),
                gtk::AccessibleAnnouncementPriority::High,
            );
        }
    }

    /// Shows the buttons for where Cut is: Cut once the losses are read, Cut without the
    /// hooks in its place after a hook failed, Close when the losses couldn't be read, and
    /// Done once a partly done cut shows what it did.
    fn show_buttons(&self, cut: &Cut) {
        let imp = self.imp();
        let is_partly_cut = cut.partly_cut().is_some();
        let has_losses = cut.losses().is_some() && !is_partly_cut;
        let has_hook_failed = cut.hook_failure().is_some();
        imp.cut_button.set_visible(has_losses && !has_hook_failed);
        imp.skip_hooks_button
            .set_visible(has_losses && has_hook_failed);
        imp.cancel_button.set_visible(!is_partly_cut);
        let cancel = if cut.losses().is_none() && cut.losses_problem().is_some() {
            "Close"
        } else {
            "Cancel"
        };
        imp.cancel_button.set_label(cancel);
        imp.done_button.set_visible(is_partly_cut);
    }

    /// Lists what cutting loses, and says so to a screen reader once it is read.
    fn show_losses(&self, cut: &Cut) {
        self.show_page(cut);
        let Some(losses) = cut.losses() else { return };
        let imp = self.imp();
        self.set_title(&losses.title);
        imp.intro.set_label(&losses.intro);
        imp.losses.remove_all();
        imp.losses.set_visible(!losses.losses.is_empty());
        for loss in &losses.losses {
            imp.losses.append(&loss_row(loss));
        }
        show(&imp.nothing, losses.nothing.as_deref());
        show(&imp.kept_branch, losses.kept_branch.as_deref());
        imp.footnote.set_label(&losses.footnote);
        self.announce(
            &spoken(&losses),
            gtk::AccessibleAnnouncementPriority::Medium,
        );
    }

    /// Shows a failing hook's output, and Cut without the hooks in place of Cut.
    fn show_hook_failure(&self, cut: &Cut) {
        let imp = self.imp();
        let failure = cut.hook_failure();
        imp.hook_failure.set_visible(failure.is_some());
        imp.hook_output
            .set_label(failure.as_deref().unwrap_or_default());
        self.show_buttons(cut);
        if failure.is_some() {
            self.announce(
                "Nothing was removed: a before_delete hook failed",
                gtk::AccessibleAnnouncementPriority::High,
            );
        }
    }

    fn show_problem(&self, cut: &Cut) {
        let problem = cut.problem();
        show(&self.imp().problem, problem.as_deref());
        // Nothing has the focus on it: a screen reader says it now.
        if let Some(problem) = problem {
            self.announce(&problem, gtk::AccessibleAnnouncementPriority::High);
        }
    }

    fn show_working(&self, cut: &Cut) {
        let imp = self.imp();
        let is_cutting = cut.is_cutting();
        imp.working.set_visible(is_cutting);
        imp.working.set_spinning(is_cutting);
    }

    /// Shows what a partly done cut did in place of the losses, and Done.
    fn show_partly_cut(&self, cut: &Cut) {
        self.show_page(cut);
        let Some(partly) = cut.partly_cut() else {
            return;
        };
        let imp = self.imp();
        self.set_title(&partly.title);
        self.set_default_widget(Some(&*imp.done_button));
        imp.done_button.grab_focus();
        self.show_summary(&partly);
    }

    fn show_summary(&self, partly: &PartlyCut) {
        let imp = self.imp();
        let removed = (!partly.removed.is_empty())
            .then(|| format!("Removed:\n{}", partly.removed.join("\n")));
        show(&imp.partly_removed, removed.as_deref());
        imp.partly_left
            .set_label(&format!("Left:\n{}", partly.left.join("\n")));
        show(&imp.partly_kept_branch, partly.kept_branch.as_deref());
        imp.partly_note.set_label(&partly.note);
        self.announce(
            &format!(
                "{}. Left: {}. {}",
                partly.title,
                partly.left.join("; "),
                partly.note
            ),
            gtk::AccessibleAnnouncementPriority::High,
        );
    }

    /// Gives the focus back after a cut that didn't go through: the button pressed went
    /// insensitive while it ran, and may be gone, as Cut is after a hook failed.
    fn refocus(&self) {
        let imp = self.imp();
        let button = [
            &imp.done_button,
            &imp.skip_hooks_button,
            &imp.cut_button,
            &imp.cancel_button,
        ]
        .into_iter()
        .find(|button| button.is_visible() && button.is_sensitive());
        if let Some(button) = button {
            button.grab_focus();
        }
    }

    /// Cuts the session, skipping the `before_delete` hooks when `skipping_hooks`.
    fn cut(&self, skipping_hooks: bool) {
        let Some(model) = self.imp().model.get().cloned() else {
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[strong(rename_to = dialog)]
            self,
            async move {
                match model.confirm_cut(skipping_hooks).await {
                    Some(done) => dialog.emit_by_name::<()>("cut", &[&done]),
                    None => dialog.refocus(),
                }
            }
        ));
    }
}

/// The row of `loss`: what it is, what happens to it, then what goes with it. The row takes
/// the focus, and a screen reader reads it whole: its kind and headline as its name, the rest
/// as its description.
fn loss_row(loss: &Loss) -> gtk::ListBoxRow {
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(14)
        .margin_end(14)
        .build();
    let kind = label(&loss.kind, &["caption-heading", "dim-label"]);
    content.append(&kind);
    content.append(&label(&loss.headline, &[]));
    if let Some(detail) = &loss.detail {
        let class = if detail.is_warning {
            "cut-warning-text"
        } else {
            "dim-label"
        };
        content.append(&label(&detail.text, &["caption", class]));
    }
    if !loss.items.is_empty() {
        let items = label(&loss.items.join("\n"), &["caption", "monospace"]);
        items.set_margin_start(12);
        items.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        items.set_wrap(false);
        content.append(&items);
    }
    if let Some(more) = &loss.more {
        let more_label = label(more, &["caption", "dim-label"]);
        more_label.set_margin_start(12);
        content.append(&more_label);
    }
    for stays in &loss.stays {
        content.append(&label(stays, &["caption", "dim-label"]));
    }
    let row = gtk::ListBoxRow::builder()
        .child(&content)
        .activatable(false)
        .build();
    row.update_property(&[gtk::accessible::Property::Label(&spoken_name(loss))]);
    if let Some(detail) = spoken_detail(loss) {
        row.update_property(&[gtk::accessible::Property::Description(&detail)]);
    }
    row
}

/// How a screen reader names `loss`: what it is, and what happens to it.
fn spoken_name(loss: &Loss) -> String {
    format!("{}: {}", loss.kind, loss.headline)
}

/// What a screen reader says of what goes with `loss`, the uncommitted files or lost
/// commits included; `None` when nothing does.
fn spoken_detail(loss: &Loss) -> Option<String> {
    let mut spoken: Vec<String> = loss
        .detail
        .iter()
        .map(|detail| detail.text.clone())
        .collect();
    if !loss.items.is_empty() {
        spoken.push(loss.items.join(", "));
    }
    spoken.extend(loss.more.clone());
    spoken.extend(loss.stays.iter().cloned());
    (!spoken.is_empty()).then(|| spoken.join(". "))
}

/// A label of `text` with `classes`, wrapping, aligned to the start.
fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let label = gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .build();
    for class in classes {
        label.add_css_class(class);
    }
    label
}

/// What a screen reader says once the losses are read: the question and every loss, with
/// what goes with it.
fn spoken(losses: &CutLosses) -> String {
    let mut spoken = vec![losses.title.clone()];
    for loss in &losses.losses {
        spoken.push(spoken_name(loss));
        spoken.extend(spoken_detail(loss));
    }
    spoken.extend(losses.nothing.clone());
    spoken.extend(losses.kept_branch.clone());
    spoken.join(". ")
}
