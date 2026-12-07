//! Settings: the browser and editor settings, session URLs and clean URLs, trusting the
//! certificate authority, and the agent definitions with the form that adds, edits and
//! removes a custom agent.

mod agent_definition_row;
mod agent_form_dialog;
mod agents_group;
mod argument_row;
mod settings_dialog;

use agent_definition_row::AgentDefinitionRow;
use agent_form_dialog::AgentFormDialog;
use agents_group::AgentsGroup;
use argument_row::ArgumentRow;
pub use settings_dialog::SettingsDialog;
