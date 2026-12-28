//! Multi-step operations across feature modules (architecture §4.10). The only place that
//! combines git, procs, the proxy and the store.

pub(crate) mod add_project;
pub(crate) mod agent;
mod branch_config;
pub(crate) mod changes;
pub(crate) mod create_single;
pub(crate) mod create_worktree;
pub(crate) mod cut;
mod database;
pub(crate) mod end;
pub(crate) mod environment;
pub(crate) mod findings;
mod hooks;
pub(crate) mod keep;
pub(crate) mod open_in_browser;
pub(crate) mod open_in_editor;
pub(crate) mod preview_project;
pub(crate) mod preview_session;
pub(crate) mod process_control;
pub(crate) mod pull_request;
pub(crate) mod push;
mod removal;
pub(crate) mod restore;
pub(crate) mod session_branch;
mod setup_steps;
pub(crate) mod shell;
pub(crate) mod show_config;
pub(crate) mod stop_start;
mod values;

/// Output lines shown when a command or process fails during a workflow.
const OUTPUT_SHOWN: usize = 10;
