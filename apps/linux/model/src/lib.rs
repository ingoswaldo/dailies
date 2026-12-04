//! The Linux app's state, without GTK (ADR-0017): the snapshot the core reported, the
//! selection, the sidebar's rows, Home, the selected session's header, pull request, Agent
//! tab, Changes tab and Environment tab with its Database, Env values and Setup cards, the
//! open dialog (Add project, New session, Keep, Cut, Create pull request, Settings with its
//! agents), the quit confirmation and Remove project's alerts, as `GObject`s widgets bind
//! to. It reaches the core only through [`CoreApi`], so its tests use a fake core and no
//! display.

mod add_project;
mod agent_form;
mod agent_tab;
mod agents;
mod changes_tab;
mod core;
mod create_pull_request;
mod cut;
mod database_card;
mod env_values_card;
mod environment_tab;
mod home;
mod host_model;
mod keep;
mod logs;
mod new_session;
mod preferences;
mod pull_request;
mod quit;
mod remove_project;
mod session;
mod settings;
mod setup_card;
mod sidebar;
mod state;
mod terminal;

pub use crate::add_project::{
    AddProject, PreviewConfigFile, PreviewFinding, ProjectAdded, ProjectPreview,
};
pub use crate::agent_form::{AgentArgument, AgentForm, ArgumentList, PromptChoice, ResumeChoice};
pub use crate::agent_tab::{
    AgentAction, AgentCard, AgentTab, SessionSummary, SetupFailure, ShellCard, SummaryDatabase,
    SummaryProcess,
};
pub use crate::agents::{AgentList, AgentRow, Agents};
pub use crate::changes_tab::{
    BranchCommit, ChangedFile, ChangesKind, ChangesTab, CommitBar, DiffHunk, DiffLine,
    DiffLineKind, DiffPane, DiscardConfirmation, FileAction, FileDiff, FileKind, LineCount,
    PushButton, SplitRow, Staging, Totals, ViewChoice,
};
pub use crate::core::{CoreApi, CoreCall, CoreError, HostStart, HostedCore, StartError};
pub use crate::create_pull_request::CreatePullRequest;
pub use crate::cut::{Cut, CutLosses, Loss, LossDetail, PartlyCut};
pub use crate::database_card::{DatabaseCard, DatabaseDetails, MainCheckoutDatabase};
pub use crate::env_values_card::{EnvValueRow, EnvValuesCard};
pub use crate::environment_tab::{
    EnvironmentAction, EnvironmentStatus, EnvironmentTab, ProcessAction, ProcessRow,
};
pub use crate::home::{Home, HomeMainCheckout, HomeNotice, HomeProject, HomeSession};
pub use crate::host_model::{
    Dialog, HostModel, HostState, QuitOutcome, QuitState, QuitWhileStarting, Selection, Snapshot,
};
pub use crate::keep::{
    Cleanup, CleanupRow, EndableSession, Keep, KeepBody, KeepCheck, KeepConflict, KeepRefusal,
    KeepStrategy, KeptSummary, Landed, MergePlace, Merging, Precondition, ReminderCommand,
};
pub use crate::logs::{LogLine, LogStream, LogsId};
pub use crate::new_session::{
    AgentChoice, BaseBranch, BranchCheck, DatabaseChoice, NewSession, ProjectChoice,
    SessionCreated, SessionPreview,
};
pub use crate::preferences::{DiffLayout, preferences_file};
pub use crate::pull_request::{CreateOffer, PullRequestBar, PullRequestChip};
pub use crate::quit::QuitConfirmation;
pub use crate::remove_project::RemoveProjectAlert;
pub use crate::session::{OfferedOutcome, OutcomeConfirmation, SessionHeader, SessionOutcome};
pub use crate::settings::{
    Domains, KnownAppOption, KnownAppPicker, KnownApps, Setting, Settings, Trusted,
};
pub use crate::setup_card::{SetupCard, SetupStepRow, SetupStepState};
pub use crate::sidebar::{SidebarItem, SidebarItemKind};
pub use crate::state::StateColour;
pub use crate::terminal::{TerminalId, TerminalInput, TerminalKind, TerminalStream};
