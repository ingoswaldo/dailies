//! Multi-step operations across feature modules (architecture §4.10). The only place that
//! combines git, procs, the proxy and the store.

pub(crate) mod add_project;
pub(crate) mod create_worktree;
pub(crate) mod cut;
mod database;
pub(crate) mod open_session;
pub(crate) mod restart;
pub(crate) mod show_config;
