//! The Linux app's state, without GTK (ADR-0017): the snapshot the core reported, the
//! selection, the sidebar's rows, Home, the open dialog (Add project, New session) and the quit confirmation, as
//! `GObject`s widgets bind to. It reaches the core only through [`CoreApi`], so its tests
//! use a fake core and no display.

mod add_project;
mod core;
mod home;
mod host_model;
mod new_session;
mod quit;
mod session;
mod sidebar;
mod state;

pub use crate::add_project::{
    AddProject, PreviewConfigFile, PreviewFinding, ProjectAdded, ProjectPreview,
};
pub use crate::core::{CoreApi, CoreCall, CoreError, HostStart, HostedCore, StartError};
pub use crate::home::{Home, HomeMainCheckout, HomeNotice, HomeProject, HomeSession};
pub use crate::host_model::{
    Dialog, HostModel, HostState, QuitOutcome, QuitState, QuitWhileStarting, Selection, Snapshot,
};
pub use crate::new_session::{
    AgentChoice, BaseBranch, BranchCheck, DatabaseChoice, NewSession, ProjectChoice,
    SessionCreated, SessionPreview,
};
pub use crate::quit::QuitConfirmation;
pub use crate::session::{OfferedOutcome, OutcomeConfirmation, SessionHeader, SessionOutcome};
pub use crate::sidebar::{SidebarItem, SidebarItemKind};
pub use crate::state::StateColour;
