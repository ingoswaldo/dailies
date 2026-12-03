//! The widgets, one folder per feature, as in the macOS app (ADR-0017). Only this crate
//! imports GTK; the model it renders doesn't.

pub mod add_project;
pub mod changes;
pub mod cut;
pub mod environment;
pub mod home;
pub mod keep;
pub mod new_session;
pub mod session;
pub mod settings;
pub mod shared;
pub mod shortcuts;
pub mod sidebar;
pub mod terminal;
pub mod window;
