//! Dailies' types and rules: naming, config schema, stack presets, placeholders, policies,
//! events and errors (architecture §4.1).
//!
//! This crate is pure. It does no I/O and runs no async code, and it depends on no other
//! Dailies crate, so every rule here can be tested without a file system, a network or a
//! runtime.
