//! One row of Settings › Agents: an agent definition as the model's [`AgentRow`] says, with
//! whether it is built in or custom and whether its command was detected.

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::AgentRow;
use gtk::glib;

mod imp {
    use std::cell::OnceCell;

    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/settings/agent_definition_row.ui")]
    pub struct AgentDefinitionRow {
        #[template_child]
        pub(super) state: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) found: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) origin: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) chevron: TemplateChild<gtk::Image>,
        /// The key of the agent it shows.
        pub(super) key: OnceCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AgentDefinitionRow {
        const NAME: &'static str = "DailiesAgentDefinitionRow";
        type Type = super::AgentDefinitionRow;
        type ParentType = adw::ActionRow;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for AgentDefinitionRow {}
    impl WidgetImpl for AgentDefinitionRow {}
    impl ListBoxRowImpl for AgentDefinitionRow {}
    impl PreferencesRowImpl for AgentDefinitionRow {}
    impl ActionRowImpl for AgentDefinitionRow {}
}

glib::wrapper! {
    pub struct AgentDefinitionRow(ObjectSubclass<imp::AgentDefinitionRow>)
        @extends adw::ActionRow, adw::PreferencesRow, gtk::ListBoxRow, gtk::Widget,
        @implements gtk::Accessible, gtk::Actionable, gtk::Buildable, gtk::ConstraintTarget;
}

impl AgentDefinitionRow {
    /// The row of `agent`: activatable only when it is custom, as only those can be edited.
    pub fn new(agent: &AgentRow) -> Self {
        let row: Self = glib::Object::new();
        let imp = row.imp();
        imp.key.set(agent.key.clone()).expect("set once");
        row.set_title(&agent.name);
        row.set_subtitle(&agent.command_line);
        imp.origin.set_label(if agent.is_built_in {
            "Built-in"
        } else {
            "Custom"
        });
        let found = agent.found.as_deref();
        imp.state.set_label(if found.is_some() {
            "Detected"
        } else {
            "Not found"
        });
        if found.is_some() {
            imp.state.add_css_class("success");
        } else {
            imp.state.add_css_class("dim-label");
        }
        imp.found.set_label(found.unwrap_or_default());
        imp.found.set_tooltip_text(found);
        imp.found.set_visible(found.is_some());
        row.set_activatable(!agent.is_built_in);
        imp.chevron.set_visible(!agent.is_built_in);
        if !agent.is_built_in {
            row.set_tooltip_text(Some("Edit this custom agent"));
        }
        row
    }

    /// The key of the agent it shows.
    pub fn key(&self) -> String {
        self.imp().key.get().cloned().unwrap_or_default()
    }
}
