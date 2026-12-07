//! Settings: the model's [`Settings`], showing the browser and editor settings with the
//! apps the core detected, session URLs and their port, why clean URLs aren't available,
//! Trust, and the agent definitions in an [`AgentsGroup`](super::AgentsGroup).
//! Choosing an app saves it through the model at once, and the port on Enter; a picker the
//! core refused goes back to the setting, with why as its subtitle, and the port's refusal
//! shows under it. Closing it closes the model's Settings.

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{HostModel, KnownAppPicker, Setting, Settings};
use gtk::{accessible, glib};

/// Shows what a property of the model's [`Settings`] says.
type Show = fn(&SettingsDialog, &Settings);

mod imp {
    use std::cell::{Cell, OnceCell};

    use adw::prelude::*;
    use adw::subclass::prelude::*;
    use dailies_linux_model::{HostModel, Settings};
    use gtk::glib;

    use crate::ui::settings::AgentsGroup;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/settings/settings_dialog.ui")]
    pub struct SettingsDialog {
        #[template_child]
        pub(super) problem_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub(super) problem_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) reading: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) browser_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub(super) editor_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub(super) domains_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub(super) session_urls_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) port_row: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub(super) port_problem_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) clean_urls_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) clean_urls_state: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) trusting: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) trust_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) trusted_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) system_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) trust_problem_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) agents_group: TemplateChild<AgentsGroup>,
        pub(super) model: OnceCell<HostModel>,
        pub(super) settings: OnceCell<Settings>,
        /// The pickers are being set to what the model says, not chosen by the user.
        pub(super) is_showing: Cell<bool>,
        pub(super) is_closed: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SettingsDialog {
        const NAME: &'static str = "DailiesSettingsDialog";
        type Type = super::SettingsDialog;
        type ParentType = adw::PreferencesDialog;

        fn class_init(klass: &mut Self::Class) {
            AgentsGroup::ensure_type();
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[gtk::template_callbacks]
    impl SettingsDialog {
        #[template_callback]
        fn trust(&self) {
            self.obj().trust();
        }

        #[template_callback]
        fn copy_command(&self) {
            self.obj().copy_command();
        }
    }

    impl ObjectImpl for SettingsDialog {}
    impl WidgetImpl for SettingsDialog {}

    impl AdwDialogImpl for SettingsDialog {
        /// Closed by Escape or its close button: the model closes Settings.
        fn closed(&self) {
            self.parent_closed();
            self.is_closed.set(true);
            let (Some(model), Some(settings)) = (self.model.get(), self.settings.get()) else {
                return;
            };
            if model.settings().as_ref() == Some(settings) {
                model.close_dialog();
            }
        }
    }

    impl PreferencesDialogImpl for SettingsDialog {}
}

glib::wrapper! {
    pub struct SettingsDialog(ObjectSubclass<imp::SettingsDialog>)
        @extends adw::PreferencesDialog, adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl SettingsDialog {
    /// The dialog showing `settings`, which `model` keeps.
    pub fn new(model: &HostModel, settings: &Settings) -> Self {
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        imp.model.set(model.clone()).expect("set once");
        imp.settings.set(settings.clone()).expect("set once");
        dialog.bind(settings);
        dialog
    }

    /// Closes the dialog, as the model did, unless the user closed it already.
    pub fn dismiss(&self) {
        if !self.imp().is_closed.get() {
            self.force_close();
        }
    }

    /// Shows what `settings` says, as it changes, and saves what the user picks. It lives
    /// as long as the dialog, so the handlers need no disconnecting.
    fn bind(&self, settings: &Settings) {
        let imp = self.imp();
        for (row, setting) in [
            (&*imp.browser_row, Setting::Browser),
            (&*imp.editor_row, Setting::Editor),
        ] {
            row.connect_selected_notify(glib::clone!(
                #[weak(rename_to = dialog)]
                self,
                move |row| dialog.choose(setting, row.selected())
            ));
        }
        imp.port_row.connect_apply(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |row| dialog.set_port(&row.text())
        ));
        settings
            .bind_property("is-saving", &*imp.port_row, "sensitive")
            .invert_boolean()
            .sync_create()
            .build();
        settings
            .bind_property("is-trusting", &*imp.trust_button, "sensitive")
            .invert_boolean()
            .sync_create()
            .build();
        let shown: [(&str, Show); 5] = [
            ("known-apps", Self::show_known_apps),
            ("problem", Self::show_problem),
            ("domains", Self::show_domains),
            ("is-trusting", Self::show_trusting),
            ("trusted", Self::show_trusted),
        ];
        for (property, show) in shown {
            settings.connect_notify_local(
                Some(property),
                glib::clone!(
                    #[weak(rename_to = dialog)]
                    self,
                    move |settings, _| show(&dialog, settings)
                ),
            );
        }
        settings.connect_port_problem_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |settings| dialog.show_port_problem(settings)
        ));
        settings.connect_trust_problem_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |settings| dialog.show_trust_problem(settings)
        ));
        settings.connect_is_saving_notify(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |settings| dialog.show_known_apps(settings)
        ));
        for (_, show) in shown {
            show(self, settings);
        }
        self.show_trust_problem(settings);
        self.show_port_problem(settings);
        imp.agents_group.bind(&settings.agents());
    }

    /// Shows the browser and editor pickers once the settings were read; they wait while a
    /// choice is saved.
    fn show_known_apps(&self, settings: &Settings) {
        let imp = self.imp();
        let apps = settings.known_apps();
        let is_reading = apps.is_none() && settings.problem().is_none();
        imp.reading.set_visible(is_reading);
        imp.reading.set_spinning(is_reading);
        let Some(apps) = apps else { return };
        let is_saving = settings.is_saving();
        imp.is_showing.set(true);
        show_picker(&imp.browser_row, &apps.browser, !is_saving);
        show_picker(&imp.editor_row, &apps.editor, !is_saving);
        imp.is_showing.set(false);
    }

    /// Says why the settings couldn't be read.
    fn show_problem(&self, settings: &Settings) {
        let imp = self.imp();
        let problem = settings.problem();
        imp.problem_group.set_visible(problem.is_some());
        imp.problem_row
            .set_subtitle(problem.as_deref().unwrap_or_default());
        if let Some(problem) = problem {
            self.announce(
                &format!("Dailies couldn't read the settings: {problem}"),
                gtk::AccessibleAnnouncementPriority::High,
            );
        }
        self.show_known_apps(settings);
    }

    /// Shows the session URLs and their port, and why clean URLs aren't available.
    fn show_domains(&self, settings: &Settings) {
        let imp = self.imp();
        let Some(domains) = settings.domains() else {
            return;
        };
        imp.domains_group.set_visible(true);
        let mut session_urls = domains.session_urls;
        if let Some(note) = &domains.session_urls_note {
            session_urls.push('\n');
            session_urls.push_str(note);
        }
        imp.session_urls_row.set_subtitle(&session_urls);
        imp.port_row.set_text(&domains.session_url_port.to_string());
        imp.clean_urls_row.set_subtitle(&domains.clean_urls_reason);
        imp.clean_urls_state.set_label(&domains.clean_urls);
    }

    fn show_trusting(&self, settings: &Settings) {
        let imp = self.imp();
        let is_trusting = settings.is_trusting();
        imp.trusting.set_visible(is_trusting);
        imp.trusting.set_spinning(is_trusting);
    }

    /// Shows what trusting did, and the command that trusts it system-wide.
    fn show_trusted(&self, settings: &Settings) {
        let imp = self.imp();
        let trusted = settings.trusted();
        imp.trusted_row.set_visible(trusted.is_some());
        let command = trusted
            .as_ref()
            .and_then(|trusted| trusted.system_command.clone());
        imp.system_row.set_visible(command.is_some());
        imp.system_row
            .set_subtitle(command.as_deref().unwrap_or_default());
        let Some(trusted) = trusted else { return };
        imp.trusted_row.set_title(&trusted.message);
        let mut detail = format!("Certificate: {}", trusted.certificate);
        if !trusted.databases.is_empty() {
            detail.push_str("\nTrusted in:");
            for database in &trusted.databases {
                detail.push_str("\n  ");
                detail.push_str(database);
            }
        }
        imp.trusted_row.set_subtitle(&detail);
        // The button keeps the focus: a screen reader says what it did now.
        self.announce(
            &trusted.message,
            gtk::AccessibleAnnouncementPriority::Medium,
        );
    }

    /// Saves the session URL port `typed`, as the port row's Enter and apply button do.
    fn set_port(&self, typed: &str) {
        let Some(settings) = self.imp().settings.get().cloned() else {
            return;
        };
        let typed = typed.to_owned();
        glib::spawn_future_local(async move { settings.set_session_url_port(&typed).await });
    }

    /// Says why the port typed last wasn't saved, under its row.
    fn show_port_problem(&self, settings: &Settings) {
        let imp = self.imp();
        let problem = settings.port_problem();
        imp.port_problem_row.set_visible(problem.is_some());
        imp.port_problem_row
            .set_subtitle(problem.as_deref().unwrap_or_default());
        if problem.is_some() {
            imp.port_row.add_css_class("error");
        } else {
            imp.port_row.remove_css_class("error");
        }
        if let Some(problem) = problem {
            self.announce(
                &format!("Dailies couldn't change the port: {problem}"),
                gtk::AccessibleAnnouncementPriority::High,
            );
        }
    }

    /// Says why trusting failed, until it goes through.
    fn show_trust_problem(&self, settings: &Settings) {
        let imp = self.imp();
        let problem = settings.trust_problem();
        imp.trust_problem_row.set_visible(problem.is_some());
        imp.trust_problem_row
            .set_subtitle(problem.as_deref().unwrap_or_default());
        if let Some(problem) = problem {
            self.announce(
                &format!("Dailies couldn't trust the certificate authority: {problem}"),
                gtk::AccessibleAnnouncementPriority::High,
            );
        }
    }

    /// Saves the option at `index` of the picker of `setting`, unless the picker is only
    /// being shown.
    fn choose(&self, setting: Setting, index: u32) {
        let imp = self.imp();
        if imp.is_showing.get() {
            return;
        }
        let (Some(settings), Ok(index)) = (imp.settings.get().cloned(), usize::try_from(index))
        else {
            return;
        };
        glib::spawn_future_local(async move { settings.choose(setting, index).await });
    }

    /// Trusts the certificate authority, as Trust does.
    fn trust(&self) {
        let Some(settings) = self.imp().settings.get().cloned() else {
            return;
        };
        glib::spawn_future_local(async move { settings.trust_certificate_authority().await });
    }

    /// Copies the command that trusts it system-wide.
    fn copy_command(&self) {
        let command = self
            .imp()
            .settings
            .get()
            .and_then(Settings::trusted)
            .and_then(|trusted| trusted.system_command);
        let Some(command) = command else { return };
        self.clipboard().set_text(&command);
        self.add_toast(adw::Toast::new("Copied the command"));
    }
}

/// Shows `picker` in `row`: its options, the one the setting names, and why the core
/// refused the choice last made as its subtitle and description.
fn show_picker(row: &adw::ComboRow, picker: &KnownAppPicker, is_sensitive: bool) {
    let titles: Vec<&str> = picker
        .options
        .iter()
        .map(|option| option.title.as_str())
        .collect();
    let shown: Vec<String> = row
        .model()
        .and_downcast::<gtk::StringList>()
        .map(|list| {
            (0..list.n_items())
                .filter_map(|index| list.string(index))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    if shown != titles {
        row.set_model(Some(&gtk::StringList::new(&titles)));
    }
    if let Ok(selected) = u32::try_from(picker.selected) {
        row.set_selected(selected);
    }
    row.set_sensitive(is_sensitive);
    let problem = picker.problem.as_deref();
    let was = row.subtitle();
    row.set_subtitle(problem.unwrap_or_default());
    if let Some(problem) = problem {
        row.add_css_class("error");
        row.update_property(&[accessible::Property::Description(problem)]);
        if was.as_deref() != Some(problem) {
            row.announce(
                &format!("{}: {problem}", picker.label),
                gtk::AccessibleAnnouncementPriority::High,
            );
        }
    } else {
        row.remove_css_class("error");
        row.reset_property(gtk::AccessibleProperty::Description);
    }
}
