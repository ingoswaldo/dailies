//! Dailies' core: the host, the public API, wiring, supervision and the multi-step workflows
//! (architecture §4.10).
//!
//! In M0 the features (git, procs, proxy, store) start as modules of this crate and move to
//! their own crates once they settle (architecture §8). [`api`] is the only way shells and
//! the CLI reach the core; the CLI does so through the host's control endpoint.

mod agent_states;
pub mod api;
mod app;
mod apps;
mod browser;
pub mod clean_urls;
pub mod client;
mod code_host;
mod config;
mod db;
mod env;
mod events;
mod git;
mod home;
pub mod host;
mod procs;
mod proxy;
pub mod relay;
mod session_events;
mod store;
pub mod view_models;
mod watch;
mod workflows;

pub use home::{DailiesHome, HomeError};
