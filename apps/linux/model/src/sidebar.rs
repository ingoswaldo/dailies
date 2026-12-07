//! The sidebar's rows, as the model lists them from the overview: Home, then each project
//! with its main checkout and its sessions. Add project and Settings are the window's own.

use dailies_core::view_models::{OverviewView, ProjectOverviewView, SessionRowView};

use crate::host_model::Selection;
use crate::state::{
    StateColour, main_checkout_open_label, session_label, session_open_label, without_scheme,
};

/// What a sidebar row stands for.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, glib::Enum)]
#[enum_type(name = "DailiesSidebarItemKind")]
pub enum SidebarItemKind {
    /// Selecting it shows Home.
    #[default]
    Home,
    /// A project's header. It can't be selected.
    Project,
    /// A project's main checkout, which the user runs (ADR-0004). It can't be selected.
    MainCheckout,
    /// A session. Selecting it shows its screen.
    Session,
}

mod imp {
    use std::cell::{Cell, RefCell};

    use glib::prelude::*;
    use glib::subclass::prelude::*;

    use super::SidebarItemKind;
    use crate::state::StateColour;

    #[derive(Debug, Default, glib::Properties)]
    #[properties(wrapper_type = super::SidebarItem)]
    pub struct SidebarItem {
        #[property(get, construct_only, builder(SidebarItemKind::default()))]
        kind: Cell<SidebarItemKind>,
        /// The project's name, the main checkout's label, or the session's name; empty for
        /// Home.
        #[property(get, construct_only)]
        title: RefCell<String>,
        /// The project's stack preset, or what a session's row says under its name.
        #[property(get, construct_only, nullable)]
        subtitle: RefCell<Option<String>>,
        /// `<project>/<slug>` for a session's row.
        #[property(get, construct_only, nullable)]
        session: RefCell<Option<String>>,
        /// A session's row state, as the core words its session status and its agent
        /// state: such as `Running`, `Needs input` or `Setting up`.
        #[property(get, construct_only, nullable)]
        state: RefCell<Option<String>>,
        /// The colour a session's row state shows in.
        #[property(get, construct_only, builder(StateColour::default()))]
        state_colour: Cell<StateColour>,
        /// A session's mode: `worktree` or `single`.
        #[property(get, construct_only, nullable)]
        mode: RefCell<Option<String>>,
        /// A session's pull request is merged: it is ready to Keep.
        #[property(get, construct_only)]
        is_pull_request_merged: Cell<bool>,
        /// The project of a main checkout's or a session's row.
        #[property(get, construct_only, nullable)]
        project: RefCell<Option<String>>,
        /// What the row's Open in browser opens: a session's session URL, without its
        /// scheme, or the project's main checkout URL; `None` when it has none.
        #[property(get, construct_only, nullable)]
        url: RefCell<Option<String>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SidebarItem {
        const NAME: &'static str = "DailiesSidebarItem";
        type Type = super::SidebarItem;
    }

    #[glib::derived_properties]
    impl ObjectImpl for SidebarItem {}
}

glib::wrapper! {
    /// One row of the sidebar.
    pub struct SidebarItem(ObjectSubclass<imp::SidebarItem>);
}

impl SidebarItem {
    /// What selecting it shows: Home for Home's row, a session for a session's row; `None`
    /// for the rows that can't be selected.
    pub fn selection(&self) -> Option<Selection> {
        match self.kind() {
            SidebarItemKind::Home => Some(Selection::Home),
            SidebarItemKind::Session => self.session().map(Selection::Session),
            SidebarItemKind::Project | SidebarItemKind::MainCheckout => None,
        }
    }

    /// Whether selecting it shows a screen: Home's row and sessions' rows.
    pub fn is_selectable(&self) -> bool {
        self.selection().is_some()
    }

    /// What a screen reader reads for the row's Open in browser, while it has a URL to
    /// open.
    pub fn open_label(&self) -> Option<String> {
        let url = self.url()?;
        Some(match self.kind() {
            SidebarItemKind::MainCheckout => main_checkout_open_label(&url),
            _ => session_open_label(&url),
        })
    }

    /// What a screen reader reads for the row: what it is, then, for a session, its row
    /// state (which the row shows by colour too), its agent, its mode and whether it is
    /// ready to Keep.
    pub fn accessible_label(&self) -> String {
        let title = self.title();
        match self.kind() {
            SidebarItemKind::Home => "Dailies, Home".to_owned(),
            SidebarItemKind::MainCheckout => format!("Main checkout {title}"),
            SidebarItemKind::Project => match self.subtitle() {
                Some(preset) => format!("Project {title}, {preset}"),
                None => format!("Project {title}"),
            },
            SidebarItemKind::Session => session_label(
                &title,
                &self.state().unwrap_or_default(),
                &self.subtitle().unwrap_or_default(),
                &self.mode().unwrap_or_default(),
                self.is_pull_request_merged(),
            ),
        }
    }
}

/// What one sidebar row shows, so a refresh that changes nothing keeps the rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    kind: SidebarItemKind,
    title: String,
    subtitle: Option<String>,
    session: Option<String>,
    state: Option<String>,
    state_colour: StateColour,
    mode: Option<String>,
    is_pull_request_merged: bool,
    project: Option<String>,
    url: Option<String>,
}

impl Row {
    fn new(kind: SidebarItemKind, title: &str, subtitle: Option<&str>) -> Self {
        Self {
            kind,
            title: title.to_owned(),
            subtitle: subtitle.map(str::to_owned),
            session: None,
            state: None,
            state_colour: StateColour::default(),
            mode: None,
            is_pull_request_merged: false,
            project: None,
            url: None,
        }
    }

    fn main_checkout(project: &ProjectOverviewView) -> Self {
        Self {
            project: Some(project.name.clone()),
            url: project.main_checkout.url.clone(),
            ..Self::new(
                SidebarItemKind::MainCheckout,
                &project.main_checkout.label,
                None,
            )
        }
    }

    fn session(project: &str, row: &SessionRowView) -> Self {
        Self {
            project: Some(project.to_owned()),
            url: row.url.as_deref().map(without_scheme).map(str::to_owned),
            session: Some(row.session.clone()),
            state: Some(row.state.label.clone()),
            state_colour: row.state.colour.into(),
            mode: Some(row.mode.clone()),
            is_pull_request_merged: row.is_pull_request_merged,
            ..Self::new(SidebarItemKind::Session, &row.name, Some(&row.detail))
        }
    }

    /// The item widgets bind to.
    pub(crate) fn item(&self) -> SidebarItem {
        glib::Object::builder()
            .property("kind", self.kind)
            .property("title", &self.title)
            .property("subtitle", &self.subtitle)
            .property("session", &self.session)
            .property("state", &self.state)
            .property("state-colour", self.state_colour)
            .property("mode", &self.mode)
            .property("is-pull-request-merged", self.is_pull_request_merged)
            .property("project", &self.project)
            .property("url", &self.url)
            .build()
    }
}

/// The rows the sidebar lists for `overview`, in order.
pub(crate) fn rows(overview: &OverviewView) -> Vec<Row> {
    let mut rows = vec![Row::new(SidebarItemKind::Home, "", None)];
    for project in &overview.projects {
        rows.push(Row::new(
            SidebarItemKind::Project,
            &project.name,
            project.preset.as_deref(),
        ));
        rows.push(Row::main_checkout(project));
        rows.extend(
            project
                .sessions
                .iter()
                .map(|row| Row::session(&project.name, row)),
        );
    }
    rows
}
