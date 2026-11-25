//! The Linux app's state, without GTK (ADR-0017): the snapshot the core reported, the
//! selection, the sidebar's rows, Home and the quit confirmation, as `GObject`s widgets bind to.
//! It reaches the core only through [`CoreApi`], so its tests use a fake core and no
//! display.

mod core;
mod home;
mod host_model;
mod quit;
mod sidebar;
mod state;

pub use crate::core::{CoreApi, CoreCall, CoreError, HostStart, HostedCore, StartError};
pub use crate::home::{Home, HomeMainCheckout, HomeNotice, HomeProject, HomeSession};
pub use crate::host_model::{
    HostModel, HostState, QuitOutcome, QuitState, QuitWhileStarting, Selection, Snapshot,
};
pub use crate::quit::QuitConfirmation;
pub use crate::sidebar::{SidebarItem, SidebarItemKind};
pub use crate::state::StateColour;
