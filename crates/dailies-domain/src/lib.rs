//! Dailies' types and rules: naming, config schema, stack presets, placeholders, policies,
//! events and errors (architecture §4.1).
//!
//! This crate is pure. It does no I/O and runs no async code, and it depends on no other
//! Dailies crate, so every rule here can be tested without a file system, a network or a
//! runtime.

pub mod agent;
pub mod changes;
pub mod checkout_path;
pub mod config;
pub mod database;
pub mod env_file;
pub mod environment;
pub mod events;
mod hash;
pub mod naming;
pub mod policies;
pub mod project;
pub mod pull_request;
pub mod session;
pub mod session_url;
pub mod settings;
pub mod shell;
pub mod terminal;
