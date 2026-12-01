//! Settings › Agents: the model's [`Agents`], listing every agent definition the core
//! returns, or why it couldn't. Rescan lists them again through the model; Add custom agent
//! and a custom agent's row open the model's agent form, which this group presents as an
//! [`AgentFormDialog`] while the model has it open.

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{AgentList, Agents};
use gtk::glib;

use super::{AgentDefinitionRow, AgentFormDialog};

mod imp {
    use std::cell::{OnceCell, RefCell};

    use adw::prelude::*;
    use adw::subclass::prelude::*;
    use dailies_linux_model::Agents;
    use gtk::glib;

    use crate::ui::settings::AgentFormDialog;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/settings/agents_group.ui")]
    pub struct AgentsGroup {
        #[template_child]
        pub(super) loading: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) rescan_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub(super) problem_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub(super) list: TemplateChild<gtk::ListBox>,
        pub(super) agents: OnceCell<Agents>,
        /// The agent form, while the model has it open.
        pub(super) form: RefCell<Option<AgentFormDialog>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AgentsGroup {
        const NAME: &'static str = "DailiesAgentsGroup";
        type Type = super::AgentsGroup;
        type ParentType = adw::PreferencesGroup;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[gtk::template_callbacks]
    impl AgentsGroup {
        #[template_callback]
        fn rescan(&self) {
            self.obj().rescan();
        }

        #[template_callback]
        fn add(&self) {
            if let Some(agents) = self.agents.get() {
                agents.add();
            }
        }

        #[template_callback]
        fn edit(&self, row: &gtk::ListBoxRow) {
            let (Some(agents), Some(row)) = (
                self.agents.get(),
                row.downcast_ref::<super::AgentDefinitionRow>(),
            ) else {
                return;
            };
            agents.edit(&row.key());
        }
    }

    impl ObjectImpl for AgentsGroup {}
    impl WidgetImpl for AgentsGroup {}
    impl PreferencesGroupImpl for AgentsGroup {}
}

glib::wrapper! {
    pub struct AgentsGroup(ObjectSubclass<imp::AgentsGroup>)
        @extends adw::PreferencesGroup, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl AgentsGroup {
    /// Shows `agents` as it changes. It lives as long as the Settings dialog, as does
    /// `agents`, so the handlers need no disconnecting.
    pub fn bind(&self, agents: &Agents) {
        let imp = self.imp();
        imp.agents.set(agents.clone()).expect("bound once");
        for property in ["visible", "spinning"] {
            agents
                .bind_property("is-loading", &*imp.loading, property)
                .sync_create()
                .build();
        }
        agents
            .bind_property("is-loading", &*imp.rescan_button, "sensitive")
            .invert_boolean()
            .sync_create()
            .build();
        agents.connect_list_notify(glib::clone!(
            #[weak(rename_to = group)]
            self,
            move |agents| group.show_list(agents)
        ));
        agents.connect_form_notify(glib::clone!(
            #[weak(rename_to = group)]
            self,
            move |agents| group.show_form(agents)
        ));
        self.show_list(agents);
        self.show_form(agents);
    }

    /// Shows the agents, or why the core couldn't list them; nothing until it answered.
    fn show_list(&self, agents: &Agents) {
        let imp = self.imp();
        imp.list.remove_all();
        let list = agents.list();
        let problem = match &list {
            AgentList::Failed(problem) => Some(problem.as_str()),
            AgentList::Loading | AgentList::Loaded(_) => None,
        };
        imp.problem_row.set_visible(problem.is_some());
        imp.problem_row.set_subtitle(problem.unwrap_or_default());
        if let Some(problem) = problem {
            self.announce(
                &format!("Dailies couldn't list the agents: {problem}"),
                gtk::AccessibleAnnouncementPriority::High,
            );
        }
        let AgentList::Loaded(rows) = list else {
            imp.list.set_visible(false);
            return;
        };
        for row in &rows {
            imp.list.append(&AgentDefinitionRow::new(row));
        }
        imp.list.set_visible(!rows.is_empty());
    }

    /// Presents the agent form while the model has it open, and closes it once the model
    /// closed it.
    fn show_form(&self, agents: &Agents) {
        let imp = self.imp();
        let Some(form) = agents.form() else {
            // Taken first: closing it tells the model, which has closed it already.
            let shown = imp.form.take();
            if let Some(shown) = shown {
                shown.dismiss();
                if let Some(key) = shown.form().key() {
                    self.focus_row(key);
                }
            }
            return;
        };
        if imp
            .form
            .borrow()
            .as_ref()
            .is_some_and(|shown| shown.form() == form)
        {
            return;
        }
        let dialog = AgentFormDialog::new(agents, &form);
        imp.form.replace(Some(dialog.clone()));
        dialog.present(Some(self));
    }

    /// Puts the focus back on the row of the agent `key` names, once its edit form has
    /// closed: listing the agents again replaced the row it was on. The first row when the
    /// agent was removed.
    fn focus_row(&self, key: String) {
        glib::idle_add_local_once(glib::clone!(
            #[weak(rename_to = group)]
            self,
            move || {
                let list = &group.imp().list;
                let mut rows = std::iter::successors(list.first_child(), WidgetExt::next_sibling);
                let first = list.first_child();
                let row = rows
                    .find(|row| {
                        row.downcast_ref::<AgentDefinitionRow>()
                            .is_some_and(|row| row.key() == key)
                    })
                    .or(first);
                if let Some(row) = row {
                    row.grab_focus();
                }
            }
        ));
    }

    /// Lists the agents again, which reruns detection.
    fn rescan(&self) {
        let Some(agents) = self.imp().agents.get().cloned() else {
            return;
        };
        glib::spawn_future_local(async move { agents.load().await });
    }
}
