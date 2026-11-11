//! The per-repository config (PR-2, PR-5, requirements §9): `.dailies.toml`, committed to
//! the repository, and `.dailies.local.toml`, personal and gitignored, merged over the
//! project's stack preset.

pub mod draft;
pub mod merge;
pub mod placeholders;
pub mod presets;
pub mod schema;
mod show;

/// The per-repository config file, committed to the repository.
pub const FILE: &str = ".dailies.toml";

/// The personal config file, gitignored, in the main checkout.
pub const LOCAL_FILE: &str = ".dailies.local.toml";
