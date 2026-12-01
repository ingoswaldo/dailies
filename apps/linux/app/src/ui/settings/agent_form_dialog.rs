//! The agent form: the model's [`AgentForm`], its fields bound both ways, Save and Remove
//! through the model, and why the core refused shown at the top. Closing it closes the
//! model's form; it can't be closed while it saves. Remove asks first.

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{AgentForm, Agents, ArgumentList, PromptChoice, ResumeChoice};
use gtk::{gio, glib};

use super::ArgumentRow;
use crate::ui::shared::text::show;

/// The prompt choices, in the order the prompt row lists them.
const PROMPTS: [PromptChoice; 3] = [
    PromptChoice::None,
    PromptChoice::Positional,
    PromptChoice::Flag,
];

/// The resume choices, in the order the resume row lists them.
const RESUMES: [ResumeChoice; 3] = [
    ResumeChoice::None,
    ResumeChoice::Latest,
    ResumeChoice::Exact,
];

mod imp {
    use std::cell::{Cell, OnceCell};

    use adw::prelude::*;
    use adw::subclass::prelude::*;
    use dailies_linux_model::{AgentForm, Agents, ArgumentList};
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/settings/agent_form_dialog.ui")]
    pub struct AgentFormDialog {
        #[template_child]
        pub(super) cancel_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) save_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) saving: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) fields: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) key_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) name_row: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub(super) command_row: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub(super) arguments: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) prompt_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub(super) flag_row: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub(super) resume_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub(super) latest_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) resume_arguments: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) exact_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) start_flag_row: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub(super) resume_flag_row: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub(super) remove_button: TemplateChild<gtk::Button>,
        pub(super) agents: OnceCell<Agents>,
        pub(super) form: OnceCell<AgentForm>,
        pub(super) is_closed: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AgentFormDialog {
        const NAME: &'static str = "DailiesAgentFormDialog";
        type Type = super::AgentFormDialog;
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
    impl AgentFormDialog {
        #[template_callback]
        fn cancel(&self) {
            self.obj().close();
        }

        #[template_callback]
        fn save(&self) {
            self.obj().save();
        }

        #[template_callback]
        fn remove(&self) {
            self.obj().remove();
        }

        #[template_callback]
        fn add_argument(&self) {
            self.obj().add_argument(ArgumentList::Command);
        }

        #[template_callback]
        fn add_resume_argument(&self) {
            self.obj().add_argument(ArgumentList::Resume);
        }
    }

    impl ObjectImpl for AgentFormDialog {}
    impl WidgetImpl for AgentFormDialog {}

    impl AdwDialogImpl for AgentFormDialog {
        /// Closed by Escape or Cancel: the model closes the form, which saves nothing.
        fn closed(&self) {
            self.parent_closed();
            self.is_closed.set(true);
            let (Some(agents), Some(form)) = (self.agents.get(), self.form.get()) else {
                return;
            };
            if agents.form().as_ref() == Some(form) {
                agents.close_form();
            }
        }
    }
}

glib::wrapper! {
    pub struct AgentFormDialog(ObjectSubclass<imp::AgentFormDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl AgentFormDialog {
    /// The dialog showing `form`, which `agents` has open.
    pub fn new(agents: &Agents, form: &AgentForm) -> Self {
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        imp.agents.set(agents.clone()).expect("set once");
        imp.form.set(form.clone()).expect("set once");
        dialog.bind(form);
        dialog
    }

    /// The form it shows.
    pub fn form(&self) -> AgentForm {
        self.imp().form.get().cloned().expect("set at construction")
    }

    /// Closes the dialog, as the model did, unless the user closed it already.
    pub fn dismiss(&self) {
        if !self.imp().is_closed.get() {
            self.force_close();
        }
    }

    /// Binds the fields to `form` both ways, and the rest to what it shows. Both live as
    /// long as the dialog, so the bindings need no unbinding.
    fn bind(&self, form: &AgentForm) {
        let imp = self.imp();
        let key = form.key();
        let (title, save) = match &key {
            Some(_) => (format!("Edit {}", form.name()), "Save"),
            None => ("Add custom agent".to_owned(), "Add agent"),
        };
        self.set_title(&title);
        imp.save_button.set_label(save);
        imp.key_row.set_visible(key.is_some());
        imp.key_row.set_subtitle(key.as_deref().unwrap_or_default());
        imp.remove_button.set_visible(key.is_some());
        for (property, row) in [
            ("name", &*imp.name_row),
            ("command", &*imp.command_row),
            ("flag", &*imp.flag_row),
            ("start-flag", &*imp.start_flag_row),
            ("resume-flag", &*imp.resume_flag_row),
        ] {
            form.bind_property(property, row, "text")
                .bidirectional()
                .sync_create()
                .build();
        }
        form.bind_property("prompt", &*imp.prompt_row, "selected")
            .transform_to(|_, prompt: PromptChoice| index_of(&PROMPTS, prompt))
            .transform_from(|_, selected: u32| choice_at(&PROMPTS, selected))
            .bidirectional()
            .sync_create()
            .build();
        form.bind_property("prompt", &*imp.flag_row, "visible")
            .transform_to(|_, prompt: PromptChoice| Some(prompt == PromptChoice::Flag))
            .sync_create()
            .build();
        form.bind_property("resume", &*imp.resume_row, "selected")
            .transform_to(|_, resume: ResumeChoice| index_of(&RESUMES, resume))
            .transform_from(|_, selected: u32| choice_at(&RESUMES, selected))
            .bidirectional()
            .sync_create()
            .build();
        for (choice, shown) in [
            (ResumeChoice::Latest, &*imp.latest_box),
            (ResumeChoice::Exact, &*imp.exact_box),
        ] {
            form.bind_property("resume", shown, "visible")
                .transform_to(move |_, resume: ResumeChoice| Some(resume == choice))
                .sync_create()
                .build();
        }
        for widget in [
            imp.fields.upcast_ref::<gtk::Widget>(),
            imp.cancel_button.upcast_ref(),
        ] {
            form.bind_property("is-saving", widget, "sensitive")
                .invert_boolean()
                .sync_create()
                .build();
        }
        form.bind_property("is-saving", self, "can-close")
            .invert_boolean()
            .sync_create()
            .build();
        for property in ["visible", "spinning"] {
            form.bind_property("is-saving", &*imp.saving, property)
                .sync_create()
                .build();
        }
        for property in ["can-save", "is-saving"] {
            form.connect_notify_local(
                Some(property),
                glib::clone!(
                    #[weak(rename_to = dialog)]
                    self,
                    move |form, _| dialog.show_save(form)
                ),
            );
        }
        form.connect_problem_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |form| {
                let problem = form.problem();
                show(&dialog.imp().problem, problem.as_deref());
                // Nothing has the focus on it: a screen reader says it now.
                if let Some(problem) = problem {
                    dialog.announce(&problem, gtk::AccessibleAnnouncementPriority::High);
                }
            }
        ));
        bind_arguments(&imp.arguments, form, &form.arguments());
        bind_arguments(&imp.resume_arguments, form, &form.resume_arguments());
        show(&imp.problem, form.problem().as_deref());
        self.show_save(form);
    }

    /// Save waits for a name and a command, and while it saves.
    fn show_save(&self, form: &AgentForm) {
        self.imp()
            .save_button
            .set_sensitive(form.can_save() && !form.is_saving());
    }

    /// Saves the form through the model, which closes it once the core saved it. The
    /// fields wait meanwhile, so the focus leaves them first, and comes back to where it
    /// was when the core refused.
    fn save(&self) {
        let Some(form) = self.imp().form.get().cloned() else {
            return;
        };
        if !form.can_save() || form.is_saving() {
            return;
        }
        let focused = self.focus();
        self.set_focus(None::<&gtk::Widget>);
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            async move {
                form.save().await;
                if dialog.imp().is_closed.get() {
                    return;
                }
                // A field gets the focus back without selecting what was typed in it.
                let Some(focused) = focused else { return };
                match focused.downcast::<gtk::Text>() {
                    Ok(text) => {
                        text.grab_focus_without_selecting();
                    }
                    Err(focused) => {
                        focused.grab_focus();
                    }
                }
            }
        ));
    }

    /// Adds an empty argument to `list`, and puts the focus in it.
    fn add_argument(&self, list: ArgumentList) {
        let imp = self.imp();
        let Some(form) = imp.form.get() else { return };
        form.add_argument(list);
        let shown = match list {
            ArgumentList::Command => &imp.arguments,
            ArgumentList::Resume => &imp.resume_arguments,
        };
        let added = shown
            .observe_children()
            .n_items()
            .checked_sub(1)
            .and_then(|index| i32::try_from(index).ok())
            .and_then(|index| shown.row_at_index(index));
        if let Some(added) = added {
            added.grab_focus();
        }
    }

    /// Asks whether to remove the agent, then removes it through the model, which closes
    /// the form once the core did.
    fn remove(&self) {
        let Some(form) = self.imp().form.get().cloned() else {
            return;
        };
        let name = form.name();
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            async move {
                let alert = adw::AlertDialog::new(
                    Some(&format!("Remove {name}?")),
                    Some("New sessions can no longer use it. Agents already running keep running."),
                );
                alert.add_responses(&[("cancel", "Cancel"), ("remove", "Remove")]);
                alert.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
                alert.set_default_response(Some("cancel"));
                alert.set_close_response("cancel");
                if alert.choose_future(Some(&dialog)).await == "remove" {
                    form.remove().await;
                }
            }
        ));
    }
}

/// Shows the arguments `list` holds in `shown`, one [`ArgumentRow`] each, which only the
/// first can't move up and only the last can't move down.
fn bind_arguments(shown: &gtk::ListBox, form: &AgentForm, list: &gio::ListStore) {
    let form = form.clone();
    shown.bind_model(Some(list), move |item| {
        let argument = item
            .downcast_ref::<dailies_linux_model::AgentArgument>()
            .expect("the list holds arguments");
        ArgumentRow::new(&form, argument).upcast()
    });
    let place = glib::clone!(
        #[weak]
        shown,
        move |list: &gio::ListStore| {
            let count = list.n_items();
            shown.set_visible(count > 0);
            for index in 0..count {
                let row = i32::try_from(index)
                    .ok()
                    .and_then(|index| shown.row_at_index(index))
                    .and_downcast::<ArgumentRow>();
                if let Some(row) = row {
                    row.set_place(index == 0, index + 1 == count);
                }
            }
        }
    );
    place(list);
    list.connect_items_changed(move |list, _, _, _| place(list));
}

/// Where `choice` is in `choices`, as a combo row's selection.
fn index_of<T: Copy + PartialEq>(choices: &[T], choice: T) -> Option<u32> {
    let index = choices.iter().position(|known| *known == choice)?;
    u32::try_from(index).ok()
}

/// The choice a combo row's `selected` index picks.
fn choice_at<T: Copy>(choices: &[T], selected: u32) -> Option<T> {
    choices.get(usize::try_from(selected).ok()?).copied()
}
