//! [`HostModel`]: the host this app runs, and what the window shows of it. Widgets bind to
//! its properties; the core's events reach it on the main loop.

use std::future::Future;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use dailies_core::view_models::{
    EventView, LandingModeView, OverviewView, ProjectOverviewView, SessionModeView, SessionRowView,
    SessionStatus, SessionView,
};
use gio::prelude::*;
use glib::subclass::prelude::*;
use tracing::{debug, info, warn};

use crate::add_project::{AddProject, ProjectAdded};
use crate::agent_tab::{AgentAction, AgentTab, TabMemory};
use crate::changes_tab::{
    ChangedFile, ChangesKind, ChangesMemory, ChangesTab, DiscardConfirmation, FileAction, ReadDiff,
    ViewCounts, counted,
};
use crate::core::{CoreApi, CoreCall, CoreError, HostStart, StartError};
use crate::create_pull_request::CreatePullRequest;
use crate::cut::Cut;
use crate::environment_tab::{
    EnvironmentAction, EnvironmentMemory, EnvironmentTab, ProcessAction, changed_environment,
};
use crate::home::Home;
use crate::keep::Keep;
use crate::logs::{LogStream, LogsId};
use crate::new_session::{Creation, NewSession, SessionCreated};
use crate::preferences::{self, DiffLayout};
use crate::pull_request::{PullRequestBar, PullRequestMemory};
use crate::quit::QuitConfirmation;
use crate::remove_project::RemoveProjectAlert;
use crate::session::{HeaderState, OutcomeConfirmation, SessionHeader, SessionOutcome};
use crate::settings::Settings;
use crate::sidebar;
use crate::terminal::{TerminalId, TerminalKind, TerminalStream};

/// How long a refresh waits for more events, so a burst of them (a restore, a crash loop)
/// reads the core once.
const COALESCING: Duration = Duration::from_millis(150);

/// Where the host is.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, glib::Enum)]
#[enum_type(name = "DailiesHostState")]
pub enum HostState {
    /// Until the host has started and the core was read once.
    #[default]
    Starting,
    Running,
    /// Another host holds the host lock, such as `dailies serve`; the model's problem says
    /// so.
    AnotherHostRunning,
    /// The host couldn't start, or the core couldn't be read; the model's problem says why.
    Failed,
}

/// Where quitting is: closing the window asks first (ADR-0016), then stops the host.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, glib::Enum)]
#[enum_type(name = "DailiesQuitState")]
pub enum QuitState {
    #[default]
    NotAsked,
    /// The quit confirmation is up, so another quit doesn't ask a second time.
    Asking,
    /// The host is stopping its sessions' processes and agents.
    Stopping,
    /// The host has stopped: the app can quit.
    Stopped,
}

/// Which dialog covers the window.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, glib::Enum)]
#[enum_type(name = "DailiesDialog")]
pub enum Dialog {
    #[default]
    None,
    /// Add project, whose state is the model's `add-project`.
    AddProject,
    /// New session, whose state is the model's `new-session`.
    NewSession,
    /// Keep, whose state is the model's `keep`.
    Keep,
    /// Cut, whose state is the model's `cut`.
    Cut,
    /// Create pull request, whose state is the model's `create-pull-request`.
    CreatePullRequest,
    /// Settings, whose state is the model's `settings`.
    Settings,
}

/// What a quit did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitOutcome {
    /// The host stopped: the app can quit.
    Stopped,
    /// The user chose to keep Dailies running.
    Cancelled,
    /// Another quit is asking or stopping, or the host is still starting and the quit
    /// waits for it ([`HostModel::take_quit_while_starting`]).
    Pending,
}

/// A quit that came while the host was starting, to make once it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitWhileStarting {
    Ask,
    WithoutAsking,
}

/// What the window shows: the sidebar and Home from the overview, a session's screen from
/// its session.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesSnapshot", nullable)]
pub struct Snapshot {
    pub overview: OverviewView,
    pub sessions: Vec<SessionView>,
}

impl Snapshot {
    /// The session `reference` (`<project>/<slug>`) names, if it exists.
    pub fn session(&self, reference: &str) -> Option<&SessionView> {
        self.sessions
            .iter()
            .find(|session| session.reference() == reference)
    }

    /// The project `name`, if the overview lists it.
    pub fn project(&self, name: &str) -> Option<&ProjectOverviewView> {
        self.overview
            .projects
            .iter()
            .find(|project| project.name == name)
    }

    /// The overview's row of the session `reference` names: its name and row state, as the
    /// core words them.
    pub fn row(&self, reference: &str) -> Option<&SessionRowView> {
        self.overview
            .projects
            .iter()
            .flat_map(|project| &project.sessions)
            .find(|row| row.session == reference)
    }
}

/// What the model reads next of the selected session's changes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ChangesRead {
    #[default]
    Nothing,
    /// The selected file's diff.
    Diff,
    /// The view's files, then the selected file's diff.
    All,
}

/// What the commit bar sends to the core.
#[derive(Debug, Clone, Copy)]
enum Sending<'a> {
    /// A commit with its message.
    Commit(&'a str),
    /// A commit with its message, then a push.
    CommitAndPush(&'a str),
    /// A push of the branch.
    Push,
}

impl Sending<'_> {
    /// What it is, for the logs, which leave out the user's message.
    fn kind(self) -> &'static str {
        match self {
            Self::Commit(_) => "commit",
            Self::CommitAndPush(_) => "commit and push",
            Self::Push => "push",
        }
    }
}

/// What the window shows: Home, or one session's screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    Home,
    /// The session `<project>/<slug>` names.
    Session(String),
}

mod imp {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::Rc;

    use glib::prelude::*;
    use glib::subclass::prelude::*;

    use std::path::PathBuf;

    use super::{ChangesRead, Dialog, HostState, QuitState, QuitWhileStarting, Snapshot};
    use crate::add_project::AddProject;
    use crate::agent_tab::{AgentTab, TabMemory};
    use crate::changes_tab::{ChangesMemory, ChangesTab};
    use crate::core::CoreApi;
    use crate::create_pull_request::CreatePullRequest;
    use crate::cut::Cut;
    use crate::environment_tab::{EnvironmentMemory, EnvironmentTab};
    use crate::home::Home;
    use crate::keep::Keep;
    use crate::new_session::NewSession;
    use crate::preferences::DiffLayout;
    use crate::pull_request::{PullRequestBar, PullRequestMemory};
    use crate::session::{SessionHeader, SessionOutcome};
    use crate::settings::Settings;
    use crate::sidebar::{Row, SidebarItem};

    #[derive(glib::Properties)]
    #[properties(wrapper_type = super::HostModel)]
    pub struct HostModel {
        #[property(get, builder(HostState::default()))]
        pub(super) state: Cell<HostState>,
        /// Why the host isn't running, while its state is another host running or failed.
        #[property(get, nullable)]
        pub(super) problem: RefCell<Option<String>>,
        /// The session the window shows, as `<project>/<slug>`; `None` for Home. Stays on
        /// its session through refreshes, and goes back to Home once the session is gone.
        #[property(get, set, nullable)]
        pub(super) selected_session: RefCell<Option<String>>,
        /// The sidebar's rows, of [`SidebarItem`]s.
        #[property(get)]
        pub(super) sidebar: gio::ListStore,
        /// What the sidebar's rows show, so a refresh that changes nothing keeps them.
        pub(super) sidebar_rows: RefCell<Vec<Row>>,
        /// What the core said last; `None` until it was read.
        #[property(get, nullable)]
        pub(super) snapshot: RefCell<Option<Snapshot>>,
        /// What Home lists; `None` until the core was read. Notified only when it changes,
        /// so Home stays as it is while the core reports what it doesn't show.
        #[property(get, nullable)]
        pub(super) home: RefCell<Option<Home>>,
        /// The header of the selected session; `None` on Home. Notified only when it
        /// changes.
        #[property(get, nullable)]
        pub(super) session_header: RefCell<Option<SessionHeader>>,
        /// The selected worktree session's pull request, in a `pull-request` project; `None`
        /// on Home, in a merge project, and until it was read. Notified only when it
        /// changes.
        #[property(get, nullable)]
        pub(super) pull_request: RefCell<Option<PullRequestBar>>,
        /// What the model keeps of each worktree session's pull request, by
        /// `<project>/<slug>`.
        pub(super) pull_requests: RefCell<HashMap<String, PullRequestMemory>>,
        /// The selected session's Agent tab; `None` on Home. Notified only when it
        /// changes.
        #[property(get, nullable)]
        pub(super) agent_tab: RefCell<Option<AgentTab>>,
        /// The selected worktree session's Environment tab; `None` on Home, for a single
        /// session, and until the core was read. Notified only when it changes.
        #[property(get, nullable)]
        pub(super) environment_tab: RefCell<Option<EnvironmentTab>>,
        /// What the model keeps of each worktree session's Environment tab, by
        /// `<project>/<slug>`.
        pub(super) environments: RefCell<HashMap<String, EnvironmentMemory>>,
        /// The environment of the selected session is being read.
        pub(super) is_reading_environment: Cell<bool>,
        /// Asked to read it while it was: read it once more.
        pub(super) read_environment_again: Cell<bool>,
        /// An event changed the selected session's environment: the next refresh reads it.
        pub(super) environment_stale: Cell<bool>,
        /// The selected session's Changes tab; `None` on Home, and until the core was read.
        /// Notified only when it changes.
        #[property(get, nullable)]
        pub(super) changes_tab: RefCell<Option<ChangesTab>>,
        /// What the model keeps of each session's Changes tab, by `<project>/<slug>`.
        pub(super) changes: RefCell<HashMap<String, ChangesMemory>>,
        /// How the Changes tab lays out diffs, for every session.
        #[property(get, builder(DiffLayout::default()))]
        pub(super) diff_layout: Cell<DiffLayout>,
        /// Where the app's preferences are kept; `None` keeps them only while it runs.
        pub(super) preferences: RefCell<Option<PathBuf>>,
        /// The diff layout still to save, once the save under way is done.
        pub(super) unsaved_layout: Cell<Option<DiffLayout>>,
        /// A save of the preferences is under way, off the main thread.
        pub(super) is_saving_preferences: Cell<bool>,
        /// The changes of the selected session are being read.
        pub(super) is_reading_changes: Cell<bool>,
        /// What to read of them next: asked while they were being read, it is read once
        /// they are.
        pub(super) changes_to_read: Cell<ChangesRead>,
        /// A read of them is waiting out the coalescing time.
        pub(super) changes_read_scheduled: Cell<bool>,
        /// The setup step each session being set up is on, by `<project>/<slug>`, as the
        /// core's events report them.
        pub(super) setup_steps: RefCell<HashMap<String, String>>,
        /// The outcome running for each session, by `<project>/<slug>`, so none of its
        /// outcomes can be chosen meanwhile.
        pub(super) running_outcomes: RefCell<HashMap<String, SessionOutcome>>,
        /// Why the core refused the outcome last chosen for each session.
        pub(super) outcome_problems: RefCell<HashMap<String, String>>,
        /// Why the core refused to open each session in the browser or the editor last.
        pub(super) open_problems: RefCell<HashMap<String, String>>,
        /// What the model keeps of each session's Agent tab, by `<project>/<slug>`.
        pub(super) tabs: RefCell<HashMap<String, TabMemory>>,
        /// The dialog that covers the window.
        #[property(get, builder(Dialog::default()))]
        pub(super) dialog: Cell<Dialog>,
        /// Add project, while it is open.
        #[property(get, nullable)]
        pub(super) add_project: RefCell<Option<AddProject>>,
        /// New session, while it is open.
        #[property(get, nullable)]
        pub(super) new_session: RefCell<Option<NewSession>>,
        /// Keep, while it is open.
        #[property(get, nullable)]
        pub(super) keep: RefCell<Option<Keep>>,
        /// Cut, while it is open.
        #[property(get, nullable)]
        pub(super) cut: RefCell<Option<Cut>>,
        /// Create pull request, while it is open.
        #[property(get, nullable)]
        pub(super) create_pull_request: RefCell<Option<CreatePullRequest>>,
        /// Settings, while it is open.
        #[property(get, nullable)]
        pub(super) settings: RefCell<Option<Settings>>,
        #[property(get, builder(QuitState::default()))]
        pub(super) quit_state: Cell<QuitState>,
        pub(super) quit_while_starting: Cell<Option<QuitWhileStarting>>,
        pub(super) core: RefCell<Option<Rc<dyn CoreApi>>>,
        /// The loop reading the core's events.
        pub(super) events: RefCell<Option<glib::JoinHandle<()>>>,
        pub(super) is_refreshing: Cell<bool>,
        /// Asked to refresh while it was: read the core once more.
        pub(super) refresh_again: Cell<bool>,
        /// A refresh is waiting out the coalescing time.
        pub(super) refresh_scheduled: Cell<bool>,
    }

    impl std::fmt::Debug for HostModel {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("HostModel")
                .field("state", &self.state.get())
                .field("problem", &self.problem.borrow())
                .field("selected_session", &self.selected_session.borrow())
                .field("snapshot", &self.snapshot.borrow())
                .field("session_header", &self.session_header.borrow())
                .field("dialog", &self.dialog.get())
                .field("quit_state", &self.quit_state.get())
                .field("has_core", &self.core.borrow().is_some())
                .finish_non_exhaustive()
        }
    }

    impl Default for HostModel {
        fn default() -> Self {
            Self {
                state: Cell::default(),
                problem: RefCell::default(),
                selected_session: RefCell::default(),
                sidebar: gio::ListStore::new::<SidebarItem>(),
                sidebar_rows: RefCell::default(),
                snapshot: RefCell::default(),
                home: RefCell::default(),
                session_header: RefCell::default(),
                pull_request: RefCell::default(),
                pull_requests: RefCell::default(),
                agent_tab: RefCell::default(),
                environment_tab: RefCell::default(),
                environments: RefCell::default(),
                is_reading_environment: Cell::default(),
                read_environment_again: Cell::default(),
                environment_stale: Cell::default(),
                changes_tab: RefCell::default(),
                changes: RefCell::default(),
                diff_layout: Cell::default(),
                preferences: RefCell::default(),
                unsaved_layout: Cell::default(),
                is_saving_preferences: Cell::default(),
                is_reading_changes: Cell::default(),
                changes_to_read: Cell::default(),
                changes_read_scheduled: Cell::default(),
                setup_steps: RefCell::default(),
                running_outcomes: RefCell::default(),
                outcome_problems: RefCell::default(),
                open_problems: RefCell::default(),
                tabs: RefCell::default(),
                dialog: Cell::default(),
                add_project: RefCell::default(),
                new_session: RefCell::default(),
                keep: RefCell::default(),
                cut: RefCell::default(),
                create_pull_request: RefCell::default(),
                settings: RefCell::default(),
                quit_state: Cell::default(),
                quit_while_starting: Cell::default(),
                core: RefCell::default(),
                events: RefCell::default(),
                is_refreshing: Cell::default(),
                refresh_again: Cell::default(),
                refresh_scheduled: Cell::default(),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for HostModel {
        const NAME: &'static str = "DailiesHostModel";
        type Type = super::HostModel;
    }

    #[glib::derived_properties]
    impl ObjectImpl for HostModel {
        fn constructed(&self) {
            self.parent_constructed();
            // However it is selected, the header and the tabs follow.
            self.obj().connect_selected_session_notify(|model| {
                model.update_header();
                model.update_pull_request();
                model.update_agent_tab();
                model.update_environment_tab();
                model.update_changes_tab();
                let reading = model.clone();
                glib::spawn_future_local(async move { reading.read_environment().await });
                let reading = model.clone();
                glib::spawn_future_local(async move { reading.read_pull_request().await });
                let reading = model.clone();
                glib::spawn_future_local(async move { reading.read_changes().await });
            });
        }

        fn dispose(&self) {
            if let Some(events) = self.events.take() {
                events.abort();
            }
        }
    }
}

glib::wrapper! {
    /// The host this app runs, and the projects and sessions it reports.
    pub struct HostModel(ObjectSubclass<imp::HostModel>);
}

impl Default for HostModel {
    fn default() -> Self {
        Self::new()
    }
}

impl HostModel {
    pub fn new() -> Self {
        glib::Object::new()
    }

    /// Becomes the host. The core restores the sessions that were running in the
    /// background; their statuses change as it does, and as the host's events come in.
    pub async fn start(&self, start: HostStart) {
        match start.run().await {
            Ok(core) => {
                if let Err(error) = self.run(Rc::new(core)).await {
                    self.stop_with(HostState::Failed, error.to_string());
                }
            }
            Err(StartError::AnotherHostRunning(problem)) => {
                self.stop_with(HostState::AnotherHostRunning, problem);
            }
            Err(StartError::Failed(problem)) => self.stop_with(HostState::Failed, problem),
        }
    }

    /// Listens to `core`'s events, reads it and shows what it has. Tests call it with a
    /// fake core, as [`start`](Self::start) does with the host's.
    pub async fn run(&self, core: Rc<dyn CoreApi>) -> Result<(), CoreError> {
        let events = core.subscribe();
        self.imp().core.replace(Some(Rc::clone(&core)));
        self.listen(events);
        let snapshot = read(core.as_ref()).await?;
        info!(
            sessions = snapshot.sessions.len(),
            "the host lists its sessions"
        );
        self.show(snapshot);
        self.set_state(HostState::Running);
        Ok(())
    }

    /// Keeps the app's preferences in `file` from now on, and reads them from it, off the
    /// main thread: how the Changes tab lays out diffs.
    pub async fn remember_preferences_in(&self, file: &Path) {
        let read = file.to_owned();
        let layout = gio::spawn_blocking(move || preferences::read_diff_layout(&read))
            .await
            .unwrap_or_default();
        self.imp().preferences.replace(Some(file.to_owned()));
        if self.imp().diff_layout.replace(layout) != layout {
            self.notify_diff_layout();
        }
    }

    /// Lays out every session's diffs as `layout`, as the Changes tab's switch does, and
    /// remembers it for the next launch. The file is written off the main thread, one save
    /// at a time, so the last layout chosen is the one saved.
    pub async fn set_diff_layout(&self, layout: DiffLayout) {
        let imp = self.imp();
        if imp.diff_layout.replace(layout) == layout {
            return;
        }
        self.notify_diff_layout();
        let Some(file) = imp.preferences.borrow().clone() else {
            return;
        };
        imp.unsaved_layout.set(Some(layout));
        // The save under way saves this one after its own.
        if imp.is_saving_preferences.replace(true) {
            return;
        }
        while let Some(layout) = imp.unsaved_layout.take() {
            let file = file.clone();
            let saved =
                gio::spawn_blocking(move || preferences::write_diff_layout(&file, layout)).await;
            if saved.is_err() {
                warn!("saving the preferences panicked");
            }
        }
        imp.is_saving_preferences.set(false);
    }

    /// Until [`start`](Self::start) has started the host or failed to.
    pub fn is_starting(&self) -> bool {
        self.state() == HostState::Starting
    }

    /// What the window shows.
    pub fn selection(&self) -> Selection {
        self.selected_session()
            .map_or(Selection::Home, Selection::Session)
    }

    /// Shows `selection`, as selecting a sidebar row does.
    pub fn select(&self, selection: &Selection) {
        let session = match selection {
            Selection::Home => None,
            Selection::Session(reference) => Some(reference.as_str()),
        };
        if self.selected_session().as_deref() != session {
            self.set_selected_session(session);
        }
    }

    /// Reads the core again after an event, once a burst of them is over. A changes event
    /// changes only a session's Changes tab, not what the sidebar shows: its counts at
    /// once, and the selected session's files and diff once a burst of them is over. A
    /// setup step's event shows on its session's header at once. An event that changed the
    /// selected session's environment has the refresh read it too, and its status, which
    /// may have made its checkout, its changes.
    pub fn handle(&self, event: &EventView) {
        debug!(?event, "a host event");
        if let Some(session) = changed_environment(event)
            && self.selected_session().as_deref() == Some(session)
        {
            self.imp().environment_stale.set(true);
            if matches!(event, EventView::SessionStatusChanged { .. }) {
                self.schedule_changes_read();
            }
        }
        match event {
            EventView::ChangesUpdated {
                session,
                uncommitted,
                branch,
            } => {
                self.remember_changes(session, |memory| {
                    memory.counts = Some(ViewCounts {
                        uncommitted: *uncommitted,
                        branch: *branch,
                    });
                });
                if self.selected_session().as_deref() == Some(session) {
                    self.update_changes_tab();
                    self.schedule_changes_read();
                }
                return;
            }
            EventView::SetupStepStarted { session, label, .. } => {
                self.imp()
                    .setup_steps
                    .borrow_mut()
                    .insert(session.clone(), label.clone());
                self.update_header();
            }
            EventView::AgentStarted { session, .. } => {
                self.launched(session, TerminalKind::Agent);
            }
            EventView::ShellStarted { session, .. } => {
                self.launched(session, TerminalKind::Shell);
            }
            EventView::SetupStepFailed { session, .. } => {
                self.imp().setup_steps.borrow_mut().remove(session);
            }
            EventView::SessionCut { session }
            | EventView::SessionKept { session }
            | EventView::SessionEnded { session } => {
                self.imp().setup_steps.borrow_mut().remove(session);
                self.imp().changes.borrow_mut().remove(session);
                self.imp().pull_requests.borrow_mut().remove(session);
                self.imp().open_problems.borrow_mut().remove(session);
            }
            EventView::SessionStatusChanged { session, status }
                if *status != SessionStatus::Creating =>
            {
                self.imp().setup_steps.borrow_mut().remove(session);
                // Its logs ended: once it runs again, the tab follows new ones.
                if *status == SessionStatus::Stopped {
                    self.remember_environment(session, |memory| memory.stops += 1);
                }
            }
            _ => {}
        }
        self.schedule_refresh();
    }

    /// Refreshes once the coalescing time has passed without another call starting one.
    pub fn schedule_refresh(&self) {
        if self.imp().refresh_scheduled.replace(true) {
            return;
        }
        let model = self.downgrade();
        glib::spawn_future_local(async move {
            glib::timeout_future(COALESCING).await;
            let Some(model) = model.upgrade() else { return };
            model.imp().refresh_scheduled.set(false);
            model.refresh().await;
        });
    }

    /// Reads the core and shows what it has, while the host runs. Asked again while it
    /// reads, it reads once more when done.
    pub async fn refresh(&self) {
        let imp = self.imp();
        let core = imp.core.borrow().clone();
        let Some(core) = core else { return };
        if self.state() != HostState::Running {
            return;
        }
        if imp.is_refreshing.replace(true) {
            imp.refresh_again.set(true);
            return;
        }
        loop {
            imp.refresh_again.set(false);
            match read(core.as_ref()).await {
                Ok(snapshot) if self.state() == HostState::Running => self.show(snapshot),
                Ok(_) => break,
                Err(error) => warn!(%error, "could not read the overview"),
            }
            if imp.environment_stale.take() {
                self.read_environment().await;
            }
            if !imp.refresh_again.get() {
                break;
            }
        }
        imp.is_refreshing.set(false);
    }

    /// Opens Add project on the git repository at `folder`, as the user chose it, and
    /// previews it through the core. Nothing is stored or written until the user adds it.
    /// Only while the host runs and no other dialog is open.
    pub async fn open_add_project(&self, folder: &Path) {
        let core = self.imp().core.borrow().clone();
        let Some(core) = core else { return };
        if self.state() != HostState::Running || self.dialog() != Dialog::None {
            return;
        }
        let dialog = AddProject::new(core, folder);
        self.imp().add_project.replace(Some(dialog.clone()));
        self.notify_add_project();
        self.set_dialog(Dialog::AddProject);
        dialog.refresh_preview().await;
    }

    /// Adds the project Add project shows, once its preview is of what it shows and the
    /// core refuses none of it. Added, the dialog closes and the sidebar and Home list the
    /// project; refused, the dialog stays open with the core's refusal.
    pub async fn confirm_add_project(&self) -> Option<ProjectAdded> {
        let dialog = self.add_project()?;
        let core = self.imp().core.borrow().clone()?;
        if !dialog.can_add() {
            return None;
        }
        let (path, choices) = dialog.start_adding();
        match core.add_project(&path, choices).await {
            Ok(added) => {
                info!(project = %added.project.name, "added a project");
                dialog.finish_adding(None);
                if self.add_project().as_ref() == Some(&dialog) {
                    self.close_dialog();
                }
                self.refresh().await;
                Some(ProjectAdded::of(&added))
            }
            Err(error) => {
                info!(%error, "the core refused to add the project");
                dialog.finish_adding(Some(error.to_string()));
                None
            }
        }
    }

    /// Removes `project` from Dailies, as Remove project… does: asks with `ask` first, then
    /// has the core forget it; its main checkout stays on disk as it is. While it has
    /// sessions, `ask` names them instead, and nothing is removed; refused by the core,
    /// `ask` says why. Removed, a selection in it goes back to Home. Whether it was removed.
    pub async fn remove_project<F, Answer>(&self, project: &str, ask: F) -> bool
    where
        F: Fn(RemoveProjectAlert) -> Answer,
        Answer: Future<Output = bool>,
    {
        if self.state() != HostState::Running {
            return false;
        }
        let Some(snapshot) = self.snapshot() else {
            return false;
        };
        let Some(found) = snapshot.project(project) else {
            return false;
        };
        let alert = RemoveProjectAlert::of(found);
        let can_remove = alert.confirm.is_some();
        if !ask(alert).await || !can_remove {
            return false;
        }
        let core = self.imp().core.borrow().clone();
        let Some(core) = core else { return false };
        info!(project, "removing a project");
        if let Err(error) = core.remove_project(project).await {
            info!(%error, project, "the core refused to remove the project");
            ask(RemoveProjectAlert::refused(&error)).await;
            return false;
        }
        self.refresh().await;
        // The refresh keeps a session newer than its read; none of this project is left.
        let is_selection_removed = self.selected_session().is_some_and(|reference| {
            reference
                .split_once('/')
                .is_some_and(|(owner, _)| owner == project)
        });
        if is_selection_removed {
            self.select(&Selection::Home);
        }
        true
    }

    /// Whether the host runs and has a project, so a session can be created.
    pub fn has_projects(&self) -> bool {
        self.state() == HostState::Running
            && self
                .imp()
                .snapshot
                .borrow()
                .as_ref()
                .is_some_and(|snapshot| !snapshot.overview.projects.is_empty())
    }

    /// Opens New session on `project`, or on the first project, and previews a session of
    /// it through the core. Nothing is created until the user creates it. Only while the
    /// host runs, it has a project, and no other dialog is open.
    pub async fn open_new_session(&self, project: Option<&str>) {
        let core = self.imp().core.borrow().clone();
        let Some(core) = core else { return };
        if self.state() != HostState::Running || self.dialog() != Dialog::None {
            return;
        }
        let Some(snapshot) = self.snapshot() else {
            return;
        };
        let projects = &snapshot.overview.projects;
        let chosen = project
            .and_then(|name| projects.iter().find(|known| known.name == name))
            .or_else(|| projects.first());
        let Some(chosen) = chosen else { return };
        let dialog = NewSession::new(core, projects, &chosen.name);
        self.imp().new_session.replace(Some(dialog.clone()));
        self.notify_new_session();
        self.set_dialog(Dialog::NewSession);
        dialog.refresh_preview().await;
    }

    /// Creates the session New session shows, once its preview is of what it shows and
    /// the core refuses none of it. Created, the dialog closes, and the window shows the
    /// session, a worktree session while its setup goes on in the core; refused, the dialog
    /// stays open with the core's refusal.
    pub async fn confirm_new_session(&self) -> Option<SessionCreated> {
        let dialog = self.new_session()?;
        let core = self.imp().core.borrow().clone()?;
        let creation = dialog.start_creating()?;
        let created = match creation {
            Creation::Worktree {
                project,
                branch,
                choices,
            } => core.create_session(&project, &branch, choices).await,
            Creation::Single {
                project,
                agent,
                first_prompt,
                acknowledge_active,
            } => {
                core.create_single_session(
                    &project,
                    &agent,
                    first_prompt.as_deref(),
                    acknowledge_active,
                )
                .await
            }
        };
        match created {
            Ok(session) => {
                info!(session = %session.reference(), "created a session");
                dialog.finish_creating(None);
                if self.new_session().as_ref() == Some(&dialog) {
                    self.close_dialog();
                }
                self.refresh().await;
                let created = SessionCreated::of(&session);
                self.select(&Selection::Session(created.session.clone()));
                Some(created)
            }
            Err(error) => {
                info!(%error, "the core refused to create the session");
                dialog.finish_creating(Some(error.to_string()));
                None
            }
        }
    }

    /// Opens Keep on the selected session, as its header's Keep… does, and reads its Keep
    /// check through the core. Nothing changes until the user keeps it. Only while the
    /// header offers Keep now and no other dialog is open.
    pub async fn open_keep(&self) {
        let core = self.imp().core.borrow().clone();
        let Some(core) = core else { return };
        let Some(header) = self.session_header() else {
            return;
        };
        if !header.can_choose(SessionOutcome::Keep) || self.dialog() != Dialog::None {
            return;
        }
        let dialog = Keep::new(core, &header.session);
        self.imp().keep.replace(Some(dialog.clone()));
        self.notify_keep();
        self.set_dialog(Dialog::Keep);
        dialog.read_check().await;
    }

    /// Keeps the session Keep is open on with what the user picked, skipping the
    /// `before_delete` hooks when `skipping_hooks`, as its Keep, Clean up and Clean up
    /// without the hooks do; then reads the core again. Kept, the dialog shows what keeping
    /// did, the session leaves the sidebar, and the selection moves to Home; otherwise the
    /// dialog shows why. What to tell the user once it is kept.
    pub async fn confirm_keep(&self, skipping_hooks: bool) -> Option<String> {
        let dialog = self.keep()?;
        let is_kept = dialog.keep(skipping_hooks).await;
        self.refresh().await;
        is_kept
            .then(|| dialog.kept().map(|kept| kept.title))
            .flatten()
    }

    /// Ends the active single session `reference` names from Keep, as the precondition
    /// it fails offers, then reads the core again.
    pub async fn end_for_keep(&self, reference: &str) {
        let Some(dialog) = self.keep() else { return };
        dialog.end_single_session(reference).await;
        self.refresh().await;
    }

    /// Opens Cut on the selected session, as its header's Cut… does, and reads what cutting
    /// it loses through the core. Nothing changes until the user cuts it. Only while the
    /// header offers Cut now and no other dialog is open.
    pub async fn open_cut(&self) {
        let core = self.imp().core.borrow().clone();
        let Some(core) = core else { return };
        let Some(header) = self.session_header() else {
            return;
        };
        if !header.can_choose(SessionOutcome::Cut) || self.dialog() != Dialog::None {
            return;
        }
        let dialog = Cut::new(core, &header.session, &header.name);
        self.imp().cut.replace(Some(dialog.clone()));
        self.notify_cut();
        self.set_dialog(Dialog::Cut);
        dialog.read_losses().await;
    }

    /// Opens Settings and reads the settings, the known apps and the agent definitions
    /// through the core, which detects them again. Only while the host runs and no other
    /// dialog is open.
    pub async fn open_settings(&self) {
        let core = self.imp().core.borrow().clone();
        let Some(core) = core else { return };
        if self.state() != HostState::Running || self.dialog() != Dialog::None {
            return;
        }
        let dialog = Settings::new(core);
        self.imp().settings.replace(Some(dialog.clone()));
        self.notify_settings();
        self.set_dialog(Dialog::Settings);
        // The agents are listed while the settings are read, and both answer before this
        // returns.
        let agents = dialog.agents();
        let listing = glib::spawn_future_local(async move { agents.load().await });
        dialog.load().await;
        let _ = listing.await;
    }

    /// Cuts the session Cut is open on, skipping the `before_delete` hooks when
    /// `skipping_hooks`, as its Cut and Cut without the hooks do; its outcomes can't be
    /// chosen meanwhile. Then reads the core again. Cut entirely, the session leaves the
    /// sidebar, the selection moves to Home and the dialog closes; otherwise the dialog
    /// shows why. What to tell the user once it is cut.
    pub async fn confirm_cut(&self, skipping_hooks: bool) -> Option<String> {
        let imp = self.imp();
        let dialog = self.cut()?;
        let reference = dialog.session();
        if imp.running_outcomes.borrow().contains_key(&reference) {
            return None;
        }
        imp.running_outcomes
            .borrow_mut()
            .insert(reference.clone(), SessionOutcome::Cut);
        self.update_header();
        let is_cut = dialog.cut(skipping_hooks).await;
        imp.running_outcomes.borrow_mut().remove(&reference);
        self.refresh().await;
        self.update_header();
        if !is_cut {
            return None;
        }
        if self.cut().as_ref() == Some(&dialog) {
            self.close_dialog();
        }
        Some(format!("Cut {}", dialog.name()))
    }

    /// Chooses `outcome` for the selected session, as its header's button does: asks with
    /// `ask` first when the outcome asks (Stop, End), then has the core do it and reads the
    /// core again. What to tell the user once it is done; `None` when the session doesn't
    /// offer it now, the user cancelled, or the core refused it, whose refusal the header
    /// then shows.
    pub async fn choose<F, Answer>(&self, outcome: SessionOutcome, ask: F) -> Option<String>
    where
        F: FnOnce(OutcomeConfirmation) -> Answer,
        Answer: Future<Output = bool>,
    {
        let imp = self.imp();
        let header = self.session_header()?;
        if !header.can_choose(outcome) {
            return None;
        }
        let reference = header.session.clone();
        let session = self.snapshot()?.session(&reference)?.clone();
        if let Some(confirmation) = OutcomeConfirmation::of(outcome, &session)
            && !ask(confirmation).await
        {
            return None;
        }
        let core = imp.core.borrow().clone()?;
        // Another outcome may have started while the user was asked.
        if imp.running_outcomes.borrow().contains_key(&reference) {
            return None;
        }
        imp.running_outcomes
            .borrow_mut()
            .insert(reference.clone(), outcome);
        imp.outcome_problems.borrow_mut().remove(&reference);
        self.update_header();
        info!(session = %reference, ?outcome, "choosing a session outcome");
        let result = match outcome {
            SessionOutcome::Stop => core.stop_session(&reference).await.map(drop),
            SessionOutcome::Start => core.start_session(&reference).await.map(drop),
            SessionOutcome::End => core.end_session(&reference).await.map(drop),
            // Not offered: they come with their dialogs.
            SessionOutcome::Keep | SessionOutcome::Cut => Ok(()),
        };
        imp.running_outcomes.borrow_mut().remove(&reference);
        if let Err(error) = &result {
            info!(%error, session = %reference, "the core refused the session outcome");
            imp.outcome_problems
                .borrow_mut()
                .insert(reference.clone(), error.to_string());
        }
        self.refresh().await;
        self.update_header();
        result.ok().map(|()| header.done(outcome))
    }

    /// Opens the selected session's URL in the browser setting's browser, as its header's
    /// URL does: a worktree session's session URL, a single session's project's main
    /// checkout URL. Does nothing when it has none; a refusal shows on the header until an
    /// open goes through.
    pub async fn open_in_browser(&self) {
        let Some(header) = self.session_header() else {
            return;
        };
        if header.url.is_none() {
            return;
        }
        self.open_session_in_browser(&header.session).await;
    }

    /// Opens the session `reference` names in the browser setting's browser, as its row's
    /// Open in browser does, without selecting it. Why the core refused, which its header
    /// shows too until an open goes through.
    pub async fn open_session_in_browser(&self, reference: &str) -> Option<String> {
        self.open_outside(reference, |core, reference| {
            Box::pin(async move { core.open_session(&reference).await.map(drop) })
        })
        .await
    }

    /// Opens the main checkout URL of `project` in the browser setting's browser, as its
    /// main checkout's rows do. Why the core refused, as no session's header shows it.
    pub async fn open_main_checkout(&self, project: &str) -> Option<String> {
        let core = self.imp().core.borrow().clone()?;
        info!(project, "opening a main checkout URL");
        let opened = core.open_main_checkout(project).await;
        opened.err().map(|error| {
            info!(%error, project, "the core refused to open the main checkout URL");
            error.to_string()
        })
    }

    /// Opens the selected session's checkout in the editor setting's editor, as its
    /// header's Open in editor does: a worktree session's worktree, a single session's main
    /// checkout. A refusal shows on the header until an open goes through.
    pub async fn open_checkout_in_editor(&self) {
        let Some(header) = self.session_header() else {
            return;
        };
        self.open_outside(&header.session, |core, reference| {
            Box::pin(async move { core.open_in_editor(&reference, None).await.map(drop) })
        })
        .await;
    }

    /// Has the core open the session `reference` names outside Dailies with `call`, and
    /// keeps why it refused for the session's header. Why it refused.
    async fn open_outside(
        &self,
        reference: &str,
        call: impl FnOnce(Rc<dyn CoreApi>, String) -> CoreCall<()>,
    ) -> Option<String> {
        let core = self.imp().core.borrow().clone()?;
        info!(session = %reference, "opening a session outside Dailies");
        let opened = call(core, reference.to_owned()).await;
        let refusal = opened.err().map(|error| {
            info!(%error, session = %reference, "the core refused to open the session");
            error.to_string()
        });
        {
            let mut problems = self.imp().open_problems.borrow_mut();
            match &refusal {
                None => problems.remove(reference),
                Some(problem) => problems.insert(reference.to_owned(), problem.clone()),
            };
        }
        self.update_header();
        refusal
    }

    /// Shows the selected session's header as the snapshot, its setup and its outcomes now
    /// say; notifies only when it changed.
    fn update_header(&self) {
        let imp = self.imp();
        let header = self.selected_session().and_then(|reference| {
            let snapshot = imp.snapshot.borrow();
            let setup_steps = imp.setup_steps.borrow();
            let outcome_problems = imp.outcome_problems.borrow();
            let open_problems = imp.open_problems.borrow();
            let state = HeaderState {
                setup_step: setup_steps.get(&reference).map(String::as_str),
                running: imp.running_outcomes.borrow().get(&reference).copied(),
                outcome_problem: outcome_problems.get(&reference).map(String::as_str),
                open_problem: open_problems.get(&reference).map(String::as_str),
            };
            SessionHeader::of(snapshot.as_ref()?, &reference, state)
        });
        if *imp.session_header.borrow() != header {
            imp.session_header.replace(header);
            self.notify_session_header();
        }
    }

    /// Reads the pull request of the selected worktree session from its code host, through
    /// the core, as selecting it and Refresh do; then the sessions again, as the core
    /// records it on the session. Does nothing while it is being read; a failed read shows
    /// why until the next one goes through.
    pub async fn read_pull_request(&self) {
        let core = self.imp().core.borrow().clone();
        let Some(core) = core else { return };
        let Some(reference) = self.selected_worktree_session() else {
            return;
        };
        if self.remember_pull_request(&reference, |memory| {
            std::mem::replace(&mut memory.is_reading, true)
        }) {
            return;
        }
        self.update_pull_request();
        let read = core.pull_request(&reference).await;
        if let Err(error) = &read {
            info!(%error, session = %reference, "could not read the pull request");
        }
        // Only a pull-request project's read records the pull request on the session.
        let is_landing = read
            .as_ref()
            .is_ok_and(|status| status.landing == LandingModeView::PullRequest);
        // The session may have left Dailies meanwhile: nothing to remember of it then.
        if let Some(memory) = self.imp().pull_requests.borrow_mut().get_mut(&reference) {
            memory.is_reading = false;
            match read {
                Ok(status) => {
                    memory.status = Some(status);
                    memory.problem = None;
                }
                Err(error) => memory.problem = Some(error.to_string()),
            }
        }
        self.update_pull_request();
        if is_landing {
            self.refresh().await;
        }
    }

    /// Changes what the model keeps of the pull request of the session `reference` names.
    fn remember_pull_request<T>(
        &self,
        reference: &str,
        change: impl FnOnce(&mut PullRequestMemory) -> T,
    ) -> T {
        change(
            self.imp()
                .pull_requests
                .borrow_mut()
                .entry(reference.to_owned())
                .or_default(),
        )
    }

    /// Shows the selected session's pull request as the model last read it; notifies only
    /// when it changed.
    fn update_pull_request(&self) {
        let imp = self.imp();
        let bar = self.selected_session().and_then(|reference| {
            let snapshot = imp.snapshot.borrow();
            let session = snapshot.as_ref()?.session(&reference)?;
            PullRequestBar::of(session, imp.pull_requests.borrow().get(&reference)?)
        });
        if *imp.pull_request.borrow() != bar {
            imp.pull_request.replace(bar);
            self.notify_pull_request();
        }
    }

    /// Opens Create pull request on the selected session, as its pull request bar's Create
    /// pull request… does, starting from what the core proposed when it last read the pull
    /// request. Only while the bar offers it, the core refuses none of it, and no other
    /// dialog is open.
    pub fn open_create_pull_request(&self) {
        let imp = self.imp();
        if self.state() != HostState::Running || self.dialog() != Dialog::None {
            return;
        }
        let Some(bar) = self.pull_request() else {
            return;
        };
        if !bar.create_offer.is_some_and(|offer| offer.can_create) {
            return;
        }
        let Some(core) = imp.core.borrow().clone() else {
            return;
        };
        let dialog = imp
            .pull_requests
            .borrow()
            .get(&bar.session)
            .and_then(|memory| memory.status.as_ref())
            .and_then(|status| CreatePullRequest::new(core, status));
        let Some(dialog) = dialog else {
            return;
        };
        imp.create_pull_request.replace(Some(dialog));
        self.notify_create_pull_request();
        self.set_dialog(Dialog::CreatePullRequest);
    }

    /// Creates the pull request Create pull request describes, as its Create pull request
    /// does: the core pushes the branch first when it needs to. Created, the dialog closes,
    /// the bar shows the pull request as the core read it then, and the model reads the
    /// session's changes and the core again. Refused, the dialog stays open with why and
    /// what was typed. What to tell the user once it is created.
    pub async fn confirm_create_pull_request(&self) -> Option<String> {
        let dialog = self.create_pull_request()?;
        let reference = dialog.session();
        let status = dialog.create().await?;
        let done = status.pull_request.as_ref().map_or_else(
            || "Created the pull request".to_owned(),
            |pull_request| format!("Created pull request #{}", pull_request.number),
        );
        // The session may have left Dailies meanwhile: nothing to remember of it then.
        if let Some(memory) = self.imp().pull_requests.borrow_mut().get_mut(&reference) {
            memory.status = Some(status);
            memory.problem = None;
        }
        self.update_pull_request();
        if self.create_pull_request().as_ref() == Some(&dialog) {
            self.close_dialog();
        }
        // The branch may have been pushed, and the core recorded the pull request on the
        // session.
        self.read_changes().await;
        self.refresh().await;
        Some(done)
    }

    /// Changes what the model keeps of the Agent tab of the session `reference` names.
    fn remember<T>(&self, reference: &str, change: impl FnOnce(&mut TabMemory) -> T) -> T {
        change(
            self.imp()
                .tabs
                .borrow_mut()
                .entry(reference.to_owned())
                .or_default(),
        )
    }

    /// The core started the agent or the shell of `session` again: a widget showing its
    /// terminal attaches to the new one.
    fn launched(&self, session: &str, kind: TerminalKind) {
        self.remember(session, |tab| tab.launched(kind));
        self.update_agent_tab();
    }

    /// A new viewer of `terminal`, which a terminal widget reads and types into. Refused
    /// when its program hasn't started in this host run, or the host has stopped.
    pub async fn attach_terminal(
        &self,
        terminal: &TerminalId,
    ) -> Result<TerminalStream, CoreError> {
        let core = self.imp().core.borrow().clone().ok_or(CoreError::Stopped)?;
        core.attach_terminal(&terminal.session, terminal.kind).await
    }

    /// Chooses `action` for the selected session's agent, as its Agent tab's button does,
    /// then reads the core again. Does nothing when the tab doesn't offer it now; a refusal
    /// shows on the tab until the next action.
    pub async fn act_on_agent(&self, action: AgentAction) {
        let imp = self.imp();
        let Some(tab) = self.agent_tab() else { return };
        let Some(card) = &tab.agent else { return };
        // Start agent anyway, from the Setup failed box, is Start agent.
        let offers_start_anyway = tab
            .setup_failure
            .as_ref()
            .is_some_and(|failure| failure.offers_start);
        let is_offered =
            card.actions.contains(&action) || (offers_start_anyway && action == AgentAction::Start);
        if card.is_busy || !is_offered {
            return;
        }
        let Some(core) = imp.core.borrow().clone() else {
            return;
        };
        let reference = tab.session;
        self.remember(&reference, |tab| {
            tab.agent_problem = None;
            tab.is_agent_busy = true;
        });
        self.update_agent_tab();
        info!(session = %reference, ?action, "choosing an agent action");
        let result = match action {
            AgentAction::Stop => core.stop_agent(&reference).await,
            AgentAction::Start | AgentAction::Resume => core.start_agent(&reference).await,
            AgentAction::StartNewConversation => core.start_new_conversation(&reference).await,
        };
        if let Err(error) = &result {
            info!(%error, session = %reference, "the core refused the agent action");
        }
        self.remember(&reference, |tab| {
            tab.is_agent_busy = false;
            tab.agent_problem = result.err().map(|error| error.to_string());
        });
        self.refresh().await;
        self.update_agent_tab();
    }

    /// Starts the selected session's shell, as opening its panel does: the first time in
    /// this host run, so a shell that exited stays exited until New shell. A refusal shows
    /// on the tab; opening the panel again tries again.
    pub async fn open_shell(&self) {
        self.open_shell_unless(false).await;
    }

    /// Tries again to start the selected session's shell the core refused, once the
    /// session's status changed, as when it is set up: what the open panel does each time
    /// the core reports a change.
    pub async fn retry_shell(&self) {
        self.open_shell_unless(true).await;
    }

    /// Starts the selected session's shell unless it started in this host run, is
    /// starting, or, when `is_retry`, was refused in the session's status now.
    async fn open_shell_unless(&self, is_retry: bool) {
        let Some(tab) = self.agent_tab() else { return };
        let reference = tab.session;
        let status = self.status_of(&reference);
        if self.remember(&reference, |tab| tab.should_start_shell(status, is_retry)) {
            self.start_shell(reference, status, false).await;
        }
    }

    /// Ends the selected session's shell, if it runs, and starts a fresh one.
    pub async fn new_shell(&self) {
        let Some(tab) = self.agent_tab() else { return };
        if self.remember(&tab.session, |tab| tab.is_shell_starting) {
            return;
        }
        let status = self.status_of(&tab.session);
        self.start_shell(tab.session, status, true).await;
    }

    /// Starts the shell of the session `reference` names, in `status`: a fresh one when
    /// `is_new`.
    async fn start_shell(&self, reference: String, status: Option<SessionStatus>, is_new: bool) {
        let Some(core) = self.imp().core.borrow().clone() else {
            return;
        };
        self.remember(&reference, |tab| tab.is_shell_starting = true);
        info!(session = %reference, is_new, "starting a session shell");
        let started = if is_new {
            core.new_shell(&reference).await
        } else {
            core.start_shell(&reference).await
        };
        if let Err(error) = &started {
            info!(%error, session = %reference, "the core refused to start the shell");
        }
        self.remember(&reference, |tab| {
            tab.is_shell_starting = false;
            match started {
                Ok(_) => {
                    tab.shell_refusal = None;
                    tab.is_shell_started = true;
                }
                Err(error) => tab.shell_refusal = Some((status, error.to_string())),
            }
        });
        self.refresh().await;
        self.update_agent_tab();
    }

    /// The session status of the session `reference` names, as the core said last.
    fn status_of(&self, reference: &str) -> Option<SessionStatus> {
        self.imp()
            .snapshot
            .borrow()
            .as_ref()
            .and_then(|snapshot| snapshot.session(reference))
            .and_then(|session| session.status)
    }

    /// Shows the selected session's Agent tab as the snapshot now says; notifies only when
    /// it changed.
    fn update_agent_tab(&self) {
        let imp = self.imp();
        let tab = self.selected_session().and_then(|reference| {
            let snapshot = imp.snapshot.borrow();
            let session = snapshot.as_ref()?.session(&reference)?;
            let tabs = imp.tabs.borrow();
            let memory = tabs.get(&reference).cloned().unwrap_or_default();
            Some(AgentTab::of(session, &memory))
        });
        if *imp.agent_tab.borrow() != tab {
            imp.agent_tab.replace(tab);
            self.notify_agent_tab();
        }
    }

    /// Reads the environment of the selected worktree session, then shows its Environment
    /// tab. Asked again while it reads, it reads once more when done.
    pub async fn read_environment(&self) {
        let imp = self.imp();
        if imp.is_reading_environment.replace(true) {
            imp.read_environment_again.set(true);
            return;
        }
        loop {
            imp.read_environment_again.set(false);
            let core = imp.core.borrow().clone();
            let Some(core) = core else { break };
            let Some(reference) = self.selected_worktree_session() else {
                break;
            };
            match core.environment(&reference).await {
                Ok(view) => self.remember_environment(&reference, |memory| {
                    memory.view = Some(view);
                }),
                Err(error) => {
                    warn!(%error, session = %reference, "could not read the environment");
                }
            }
            self.update_environment_tab();
            if !imp.read_environment_again.get() {
                break;
            }
        }
        imp.is_reading_environment.set(false);
    }

    /// Changes what the model keeps of the Environment tab of the session `reference`
    /// names.
    fn remember_environment<T>(
        &self,
        reference: &str,
        change: impl FnOnce(&mut EnvironmentMemory) -> T,
    ) -> T {
        change(
            self.imp()
                .environments
                .borrow_mut()
                .entry(reference.to_owned())
                .or_default(),
        )
    }

    /// Shows the logs of `process` of the selected worktree session, as choosing its row
    /// does, from now on while the app runs.
    pub fn show_logs_of(&self, process: &str) {
        let Some(tab) = self.environment_tab() else {
            return;
        };
        if tab.process(process).is_none() {
            return;
        }
        self.remember_environment(&tab.session, |memory| {
            memory.chosen_process = Some(process.to_owned());
        });
        self.update_environment_tab();
    }

    /// A new viewer of `logs`, which the Environment tab's log console reads. Refused while
    /// its environment isn't running, or once the host has stopped.
    pub async fn attach_logs(&self, logs: &LogsId) -> Result<LogStream, CoreError> {
        let core = self.imp().core.borrow().clone().ok_or(CoreError::Stopped)?;
        core.attach_logs(&logs.session, &logs.process).await
    }

    /// Chooses `action` for `process` of the selected worktree session, as its row's
    /// button does: its row shows where it is going until the core has done it, then the
    /// model reads the core again. Does nothing when the row doesn't offer it now; a
    /// refusal shows on the tab until the next action.
    pub async fn act_on_process(&self, process: &str, action: ProcessAction) {
        let Some(tab) = self.environment_tab() else {
            return;
        };
        let Some(row) = tab.process(process) else {
            return;
        };
        if !row.can_act || !row.actions.contains(&action) {
            return;
        }
        let Some(core) = self.imp().core.borrow().clone() else {
            return;
        };
        let reference = tab.session;
        self.remember_environment(&reference, |memory| {
            memory.problem = None;
            memory.pending.insert(process.to_owned(), action);
        });
        self.update_environment_tab();
        info!(session = %reference, process, ?action, "choosing a process action");
        let result = match action {
            ProcessAction::Restart => core.restart_process(&reference, process).await,
            ProcessAction::Stop => core.stop_process(&reference, process).await,
            ProcessAction::Start => core.start_process(&reference, process).await,
        };
        if let Err(error) = &result {
            info!(%error, session = %reference, process, "the core refused the process action");
        }
        // Read here, not by a refresh, which may be reading already and have what the
        // core said midway, such as stopped during a restart: the row goes from where it
        // was going to where the core says it is now.
        let read = core.environment(&reference).await;
        if let Err(error) = &read {
            warn!(%error, session = %reference, "could not read the environment");
        }
        self.remember_environment(&reference, |memory| {
            memory.pending.remove(process);
            memory.problem = result.err().map(|error| error.to_string());
            if let Ok(view) = read {
                memory.view = Some(view);
            }
        });
        self.update_environment_tab();
        // The session's status may have changed too, as from crashing to running.
        self.refresh().await;
    }

    /// Chooses `action` for the whole environment of the selected worktree session, as
    /// the status bar's button does: every process row shows where it is going until the
    /// core has done it, then the model reads the core again. Does nothing when the status
    /// bar doesn't offer it now; a refusal shows on the tab until the next action.
    pub async fn act_on_environment(&self, action: EnvironmentAction) {
        let Some(tab) = self.environment_tab() else {
            return;
        };
        if !tab.status.can_act || !tab.status.actions.contains(&action) {
            return;
        }
        let Some(core) = self.imp().core.borrow().clone() else {
            return;
        };
        let reference = tab.session;
        self.remember_environment(&reference, |memory| {
            memory.problem = None;
            memory.pending_environment = Some(action);
        });
        self.update_environment_tab();
        info!(session = %reference, ?action, "choosing an environment action");
        let result = match action {
            EnvironmentAction::RestartAll => core.restart_environment(&reference).await,
            EnvironmentAction::Stop => core.stop_environment(&reference).await,
            EnvironmentAction::Start => core.start_environment(&reference).await,
        };
        if let Err(error) = &result {
            info!(%error, session = %reference, "the core refused the environment action");
        }
        // Read here, as after a process action: the rows go from where they were going to
        // where the core says they are now.
        let read = core.environment(&reference).await;
        if let Err(error) = &read {
            warn!(%error, session = %reference, "could not read the environment");
        }
        self.remember_environment(&reference, |memory| {
            memory.pending_environment = None;
            memory.problem = result.err().map(|error| error.to_string());
            if let Ok(view) = read {
                memory.view = Some(view);
            }
        });
        self.update_environment_tab();
        // The session's status changed too, and with it what its header offers.
        self.refresh().await;
    }

    /// The connection URL of the selected worktree session's own database, for Copy
    /// connection URL to copy. `None` when its Database card doesn't offer it, or when the
    /// core gives none: why then shows on the card until it is asked for again. It holds a
    /// password: never log it.
    pub async fn database_url(&self) -> Option<String> {
        let tab = self.environment_tab()?;
        if !tab.database.can_copy_url() {
            return None;
        }
        let core = self.imp().core.borrow().clone()?;
        let reference = tab.session;
        let result = core.database_url(&reference).await;
        if let Err(error) = &result {
            info!(%error, session = %reference, "the core gave no connection URL");
        }
        let problem = result.as_ref().err().map(ToString::to_string);
        self.remember_environment(&reference, |memory| memory.database_problem = problem);
        self.update_environment_tab();
        result.ok()
    }

    /// The selected session, when it is a worktree session the core has.
    fn selected_worktree_session(&self) -> Option<String> {
        let reference = self.selected_session()?;
        let snapshot = self.imp().snapshot.borrow();
        let session = snapshot.as_ref()?.session(&reference)?;
        (session.mode == SessionModeView::Worktree).then_some(reference)
    }

    /// Shows the selected worktree session's Environment tab as the model last read it;
    /// notifies only when it changed.
    fn update_environment_tab(&self) {
        let imp = self.imp();
        let tab = self.selected_worktree_session().and_then(|reference| {
            let environments = imp.environments.borrow();
            EnvironmentTab::of(&reference, environments.get(&reference)?)
        });
        if *imp.environment_tab.borrow() != tab {
            imp.environment_tab.replace(tab);
            self.notify_environment_tab();
        }
    }

    /// Reads the changes of the selected session, then its selected file's diff, then
    /// shows its Changes tab.
    pub async fn read_changes(&self) {
        self.read_changes_now(ChangesRead::All).await;
    }

    /// Reads `what` of the selected session's changes. Asked again while it reads, it reads
    /// what it was asked once more when done.
    async fn read_changes_now(&self, what: ChangesRead) {
        let imp = self.imp();
        imp.changes_to_read.set(imp.changes_to_read.get().max(what));
        if imp.is_reading_changes.replace(true) {
            return;
        }
        loop {
            let what = imp.changes_to_read.take();
            if what == ChangesRead::Nothing {
                break;
            }
            let core = imp.core.borrow().clone();
            let Some(core) = core else { break };
            let Some((reference, mode)) = self.selected_session_mode() else {
                break;
            };
            let view = self.remember_changes(&reference, |memory| memory.view(mode));
            if what == ChangesRead::All {
                let read = core.changes(&reference, view.into()).await;
                if let Err(error) = &read {
                    warn!(%error, session = %reference, "could not read the changes");
                }
                self.remember_changes(&reference, |memory| {
                    // A view chosen meanwhile is read next.
                    if memory.view(mode) == view {
                        memory.remember(read);
                    }
                });
                self.update_changes_tab();
            }
            let selected = self.remember_changes(&reference, |memory| memory.selected.clone());
            if let Some(path) = selected {
                let diff = core.file_diff(&reference, view.into(), &path).await;
                if let Err(error) = &diff {
                    warn!(%error, session = %reference, path, "could not read a file's diff");
                }
                self.remember_changes(&reference, |memory| {
                    memory.diff = Some(ReadDiff {
                        view,
                        path,
                        diff: diff.map_err(|error| error.to_string()),
                    });
                });
                self.update_changes_tab();
            }
        }
        imp.is_reading_changes.set(false);
    }

    /// Reads the selected session's changes once the coalescing time has passed since the
    /// first call; the calls meanwhile join that read, so a burst of the agent's edits reads
    /// them once.
    fn schedule_changes_read(&self) {
        if self.imp().changes_read_scheduled.replace(true) {
            return;
        }
        let model = self.downgrade();
        glib::spawn_future_local(async move {
            glib::timeout_future(COALESCING).await;
            let Some(model) = model.upgrade() else { return };
            model.imp().changes_read_scheduled.set(false);
            model.read_changes().await;
        });
    }

    /// Shows the `view` of the selected session's changes, as its switcher does, from now on
    /// while the app runs. A single session has only its uncommitted changes.
    pub async fn show_changes(&self, view: ChangesKind) {
        let Some((reference, mode)) = self.selected_session_mode() else {
            return;
        };
        if mode == SessionModeView::Single && view == ChangesKind::Branch {
            return;
        }
        let is_shown = self.remember_changes(&reference, |memory| {
            let is_shown = memory.view(mode) == view;
            memory.chosen = Some(view);
            is_shown
        });
        if is_shown {
            return;
        }
        self.update_changes_tab();
        self.read_changes().await;
    }

    /// Shows the diff of the file at `path`, as choosing its row does, while the selected
    /// session's Changes tab lists it.
    pub async fn select_changed_file(&self, path: &str) {
        let Some((session, _)) = self.listed_file(path) else {
            return;
        };
        let is_selected = self
            .imp()
            .changes_tab
            .borrow()
            .as_ref()
            .is_some_and(|tab| tab.selected.as_deref() == Some(path));
        if is_selected {
            return;
        }
        self.remember_changes(&session, |memory| {
            memory.selected = Some(path.to_owned());
        });
        self.update_changes_tab();
        self.read_changes_now(ChangesRead::Diff).await;
    }

    /// Opens the file at `path` of the selected session's Changes tab in the editor the
    /// settings name; a refusal shows on the tab until the next file is opened.
    pub async fn open_in_editor(&self, path: &str) {
        let Some((session, file)) = self.listed_file(path) else {
            return;
        };
        if !file.can_open() {
            return;
        }
        let core = self.imp().core.borrow().clone();
        let Some(core) = core else { return };
        info!(session, path, "opening a changed file in the editor");
        let opened = core.open_in_editor(&session, Some(path)).await;
        if let Err(error) = &opened {
            info!(%error, session, path, "the core refused to open the file");
        }
        self.remember_changes(&session, |memory| {
            memory.open_problem = opened.err().map(|error| error.to_string());
        });
        self.update_changes_tab();
    }

    /// Does `action` to the file at `path` of the selected session's Changes tab, as its
    /// row's check box or Discard file does, asking with `ask` first to discard it; then
    /// reads the changes again, so its row shows where it is now. Does nothing when the
    /// file doesn't offer it now; a refusal shows on the tab until the next one goes
    /// through.
    pub async fn act_on_file<F, Answer>(&self, path: &str, action: FileAction, ask: F)
    where
        F: FnOnce(DiscardConfirmation) -> Answer,
        Answer: Future<Output = bool>,
    {
        let Some((reference, file)) = self.listed_file(path) else {
            return;
        };
        if !file.actions().contains(&action) {
            return;
        }
        if action == FileAction::Discard {
            let confirmation = self
                .snapshot()
                .and_then(|snapshot| DiscardConfirmation::of(&file, snapshot.session(&reference)?));
            let Some(confirmation) = confirmation else {
                return;
            };
            if !ask(confirmation).await {
                return;
            }
        }
        self.review(&reference, action, Some(&[path.to_owned()]))
            .await;
    }

    /// Stages or unstages every file of the selected session's uncommitted changes, as
    /// Stage all and Unstage all do, when the tab offers it now. Discarding them all isn't
    /// offered.
    pub async fn act_on_all(&self, action: FileAction) {
        let Some(tab) = self.changes_tab() else {
            return;
        };
        let is_offered = match action {
            FileAction::Stage => tab.can_stage_all(),
            FileAction::Unstage => tab.can_unstage_all(),
            FileAction::Discard => false,
        };
        if is_offered {
            self.review(&tab.session, action, None).await;
        }
    }

    /// Has the core do `action` to `paths` of the uncommitted changes of the session
    /// `reference` names, or to every file, then reads them again.
    async fn review(&self, reference: &str, action: FileAction, paths: Option<&[String]>) {
        let core = self.imp().core.borrow().clone();
        let Some(core) = core else { return };
        info!(
            session = reference,
            ?action,
            ?paths,
            "changing the uncommitted changes"
        );
        let result = match action {
            FileAction::Stage => core.stage(reference, paths).await,
            FileAction::Unstage => core.unstage(reference, paths).await,
            FileAction::Discard => core.discard(reference, paths.unwrap_or_default()).await,
        };
        if let Err(error) = &result {
            info!(%error, session = reference, ?action, "the core refused to change the changes");
        }
        self.remember_changes(reference, |memory| {
            memory.action_problem = result.err().map(|error| error.to_string());
        });
        self.update_changes_tab();
        self.read_changes().await;
    }

    /// Commits what is staged in the selected session's checkout with `message`, as the
    /// commit bar's Commit does, when it can. What to tell the user once the commit went
    /// in, `Committed c0ffee1`; `None` when it can't commit now or the core refused, whose
    /// refusal, a failing hook's output included, the bar then shows.
    pub async fn commit(&self, message: &str) -> Option<String> {
        self.send(Sending::Commit(message)).await
    }

    /// Commits as [`commit`](Self::commit) does, then pushes the session's branch, as
    /// Commit & push does. Once the commit went in it says so, with whether the push did
    /// too; a push that failed shows on the bar.
    pub async fn commit_and_push(&self, message: &str) -> Option<String> {
        self.send(Sending::CommitAndPush(message)).await
    }

    /// Pushes the selected session's branch, as Push does, when it has something Dailies
    /// would push. What to tell the user once it is pushed; `None` when it can't push now
    /// or the push failed, which the bar then shows in git's own words.
    pub async fn push(&self) -> Option<String> {
        self.send(Sending::Push).await
    }

    /// Has the core do `sending` for the selected session while the commit bar offers it,
    /// its buttons waiting meanwhile, then reads the changes again.
    async fn send(&self, sending: Sending<'_>) -> Option<String> {
        let tab = self.changes_tab()?;
        let bar = tab.commit_bar.as_ref()?;
        let is_offered = match sending {
            Sending::Commit(message) => bar.can_commit(message),
            Sending::CommitAndPush(message) => bar.can_commit_and_push(message),
            Sending::Push => bar.can_push(),
        };
        if !is_offered {
            return None;
        }
        let core = self.imp().core.borrow().clone()?;
        let reference = tab.session;
        self.remember_changes(&reference, |memory| memory.is_sending = true);
        self.update_changes_tab();
        info!(session = %reference, sending = sending.kind(), "sending the session's changes");
        let sent = match sending {
            Sending::Commit(message) => core
                .commit(&reference, message)
                .await
                .map(|committed| (format!("Committed {}", committed.commit), None)),
            Sending::CommitAndPush(message) => {
                core.commit_and_push(&reference, message)
                    .await
                    .map(
                        |committed| match (committed.push_failure, committed.pushed) {
                            (Some(failure), _) => (
                                format!("Committed {}, but the push failed", committed.commit),
                                Some(failure),
                            ),
                            (None, Some(pushed)) => (
                                format!(
                                    "Committed {} and pushed it to {}/{}",
                                    committed.commit, pushed.remote, pushed.remote_branch
                                ),
                                None,
                            ),
                            (None, None) => (format!("Committed {}", committed.commit), None),
                        },
                    )
            }
            Sending::Push => core.push(&reference).await.map(|pushed| {
                let what = match pushed.commits {
                    0 => pushed.branch.clone(),
                    commits => counted(commits, "commit"),
                };
                (
                    format!(
                        "Pushed {what} to {}/{}",
                        pushed.remote, pushed.remote_branch
                    ),
                    None,
                )
            }),
        };
        let (done, failure) = match sent {
            Ok((done, failure)) => (Some(done), failure),
            Err(error) => {
                info!(
                    %error,
                    session = %reference,
                    sending = sending.kind(),
                    "the core refused to send the changes"
                );
                (None, Some(error.to_string()))
            }
        };
        let is_pushed = match sending {
            Sending::Commit(_) => false,
            Sending::CommitAndPush(_) => done.is_some() && failure.is_none(),
            Sending::Push => done.is_some(),
        };
        self.remember_changes(&reference, |memory| {
            memory.is_sending = false;
            memory.send_failure = failure;
        });
        self.update_changes_tab();
        self.read_changes().await;
        if is_pushed {
            self.read_pull_request_after_push(&reference).await;
        }
        done
    }

    /// Reads the pull request of the session `reference` names again after Dailies pushed
    /// its branch (RV-5), in a `pull-request` project, as its last read said.
    async fn read_pull_request_after_push(&self, reference: &str) {
        let is_landing = self
            .imp()
            .pull_requests
            .borrow()
            .get(reference)
            .and_then(|memory| memory.status.as_ref())
            .is_some_and(|status| status.landing == LandingModeView::PullRequest);
        if is_landing && self.selected_session().as_deref() == Some(reference) {
            self.read_pull_request().await;
        }
    }

    /// The selected session's Changes tab's row of the file at `path`, and the session,
    /// while it lists it.
    fn listed_file(&self, path: &str) -> Option<(String, ChangedFile)> {
        let tab = self.imp().changes_tab.borrow();
        let tab = tab.as_ref()?;
        Some((tab.session.clone(), tab.file(path)?.clone()))
    }

    /// Changes what the model keeps of the Changes tab of the session `reference` names.
    fn remember_changes<T>(
        &self,
        reference: &str,
        change: impl FnOnce(&mut ChangesMemory) -> T,
    ) -> T {
        change(
            self.imp()
                .changes
                .borrow_mut()
                .entry(reference.to_owned())
                .or_default(),
        )
    }

    /// The selected session, when the core has it, and its mode.
    fn selected_session_mode(&self) -> Option<(String, SessionModeView)> {
        let reference = self.selected_session()?;
        let snapshot = self.imp().snapshot.borrow();
        let mode = snapshot.as_ref()?.session(&reference)?.mode;
        Some((reference, mode))
    }

    /// Shows the selected session's Changes tab as the model last read it; notifies only
    /// when it changed.
    fn update_changes_tab(&self) {
        let imp = self.imp();
        let tab = self.selected_session().and_then(|reference| {
            let snapshot = imp.snapshot.borrow();
            let session = snapshot.as_ref()?.session(&reference)?;
            let changes = imp.changes.borrow();
            ChangesTab::of(session, changes.get(&reference)?)
        });
        if *imp.changes_tab.borrow() != tab {
            imp.changes_tab.replace(tab);
            self.notify_changes_tab();
        }
    }

    /// Closes the open dialog without doing what it asks.
    pub fn close_dialog(&self) {
        if self.imp().add_project.take().is_some() {
            self.notify_add_project();
        }
        if self.imp().new_session.take().is_some() {
            self.notify_new_session();
        }
        if self.imp().keep.take().is_some() {
            self.notify_keep();
        }
        if self.imp().cut.take().is_some() {
            self.notify_cut();
        }
        if self.imp().create_pull_request.take().is_some() {
            self.notify_create_pull_request();
        }
        if self.imp().settings.take().is_some() {
            self.notify_settings();
        }
        self.set_dialog(Dialog::None);
    }

    fn set_dialog(&self, dialog: Dialog) {
        if self.imp().dialog.replace(dialog) != dialog {
            self.notify_dialog();
        }
    }

    /// What closing the window asks before it stops the host; `None` when nothing runs,
    /// or there is no host to stop, so it needn't ask.
    pub async fn quit_confirmation(&self) -> Option<QuitConfirmation> {
        let core = self.imp().core.borrow().clone()?;
        match core.quit_stops().await {
            Ok(stops) => QuitConfirmation::of(&stops),
            Err(error) => {
                warn!(%error, "could not read what quitting stops");
                Some(QuitConfirmation::unknown(&error))
            }
        }
    }

    /// Quits as closing the window does: asks with `ask` whether to stop what the core says
    /// quitting stops, then stops the host. Doesn't ask when nothing runs, nor a second
    /// time while the confirmation is up; while the host starts, the quit waits for it.
    pub async fn quit<F, Answer>(&self, ask: F) -> QuitOutcome
    where
        F: FnOnce(QuitConfirmation) -> Answer,
        Answer: Future<Output = bool>,
    {
        match self.quit_state() {
            QuitState::NotAsked => {}
            QuitState::Asking | QuitState::Stopping => return QuitOutcome::Pending,
            QuitState::Stopped => return QuitOutcome::Stopped,
        }
        let imp = self.imp();
        if self.is_starting() {
            if imp.quit_while_starting.get().is_none() {
                imp.quit_while_starting.set(Some(QuitWhileStarting::Ask));
            }
            return QuitOutcome::Pending;
        }
        self.set_quit_state(QuitState::Asking);
        if let Some(confirmation) = self.quit_confirmation().await {
            let is_confirmed = ask(confirmation).await;
            // A quit without asking may have started meanwhile.
            if self.quit_state() != QuitState::Asking {
                return QuitOutcome::Pending;
            }
            if !is_confirmed {
                self.set_quit_state(QuitState::NotAsked);
                return QuitOutcome::Cancelled;
            }
        }
        self.stop().await
    }

    /// Stops the host without asking, as a signal does, even while the confirmation is up;
    /// while the host starts, the quit waits for it.
    pub async fn quit_without_asking(&self) -> QuitOutcome {
        if self.is_starting() {
            self.imp()
                .quit_while_starting
                .set(Some(QuitWhileStarting::WithoutAsking));
            return QuitOutcome::Pending;
        }
        match self.quit_state() {
            QuitState::NotAsked | QuitState::Asking => self.stop().await,
            QuitState::Stopping => QuitOutcome::Pending,
            QuitState::Stopped => QuitOutcome::Stopped,
        }
    }

    /// The quit that came while the host was starting, once: for the app to make now.
    pub fn take_quit_while_starting(&self) -> Option<QuitWhileStarting> {
        self.imp().quit_while_starting.take()
    }

    async fn stop(&self) -> QuitOutcome {
        self.set_quit_state(QuitState::Stopping);
        self.shutdown().await;
        self.set_quit_state(QuitState::Stopped);
        QuitOutcome::Stopped
    }

    fn set_quit_state(&self, state: QuitState) {
        if self.imp().quit_state.replace(state) != state {
            self.notify_quit_state();
        }
    }

    /// Stops listening, then stops every session's processes and agents and the host,
    /// which releases the host lock. Calling it again does nothing.
    pub async fn shutdown(&self) {
        let imp = self.imp();
        if let Some(events) = imp.events.take() {
            events.abort();
        }
        let core = imp.core.take();
        if let Some(core) = core {
            core.shutdown().await;
        }
    }

    /// Reads `events` on the main loop for as long as the host sends them.
    fn listen(&self, events: async_channel::Receiver<EventView>) {
        let model = self.downgrade();
        let task = glib::spawn_future_local(async move {
            while let Ok(event) = events.recv().await {
                let Some(model) = model.upgrade() else { break };
                model.handle(&event);
            }
        });
        if let Some(previous) = self.imp().events.replace(Some(task)) {
            previous.abort();
        }
    }

    /// Shows `snapshot`: the sidebar and Home list it, a selected session it no longer has
    /// goes back to Home, and Cut on a session it no longer has closes. The sidebar's rows
    /// and Home stay when they show the same, so the row under the pointer or with the focus
    /// stays too.
    fn show(&self, snapshot: Snapshot) {
        let imp = self.imp();
        let rows = sidebar::rows(&snapshot.overview);
        let home = Home::of(&snapshot.overview);
        // Only a session that is gone: one just created may be newer than this read.
        let is_gone = |reference: &str, previous: Option<&Snapshot>| {
            snapshot.session(reference).is_none()
                && previous.is_some_and(|previous| previous.session(reference).is_some())
        };
        let selection_is_gone = match self.selection() {
            Selection::Home => false,
            Selection::Session(reference) => is_gone(&reference, imp.snapshot.borrow().as_ref()),
        };
        // Cut from elsewhere, as from the CLI: there is nothing left to cut.
        let cut_is_gone = imp
            .cut
            .borrow()
            .as_ref()
            .is_some_and(|cut| snapshot.session(&cut.session()).is_none());
        imp.snapshot.replace(Some(snapshot));
        if selection_is_gone {
            self.select(&Selection::Home);
        }
        if cut_is_gone {
            self.close_dialog();
        }
        if *imp.sidebar_rows.borrow() != rows {
            let items: Vec<_> = rows.iter().map(sidebar::Row::item).collect();
            imp.sidebar_rows.replace(rows);
            imp.sidebar.splice(0, imp.sidebar.n_items(), &items);
        }
        self.notify_snapshot();
        self.update_header();
        self.update_pull_request();
        self.update_agent_tab();
        self.update_changes_tab();
        if imp.home.borrow().as_ref() != Some(&home) {
            imp.home.replace(Some(home));
            self.notify_home();
        }
    }

    fn set_state(&self, state: HostState) {
        if self.imp().state.replace(state) != state {
            self.notify_state();
        }
    }

    fn stop_with(&self, state: HostState, problem: String) {
        warn!(%problem, "the Dailies host isn't running");
        self.imp().problem.replace(Some(problem));
        self.notify_problem();
        self.set_state(state);
    }
}

/// Reads what the window shows from `core`, both calls at once.
async fn read(core: &dyn CoreApi) -> Result<Snapshot, CoreError> {
    let overview = core.overview();
    let sessions = core.sessions();
    Ok(Snapshot {
        overview: overview.await?,
        sessions: sessions.await?,
    })
}
