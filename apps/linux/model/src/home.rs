//! [`Home`]: what Home lists, as the macOS Home does: the sessions whose agent needs input,
//! then each project with what Dailies knows of it, its main checkout and its sessions.

use std::path::Path;

use dailies_core::view_models::{
    MainCheckoutView, NeedsInputView, OverviewView, ProjectOverviewView, SessionRowView,
};

use crate::state::{
    StateColour, main_checkout_open_label, session_label, session_open_label, without_scheme,
};

/// What Home shows.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesHomeContents", nullable)]
pub struct Home {
    /// The sessions whose agent waits for the user, oldest first.
    pub notices: Vec<HomeNotice>,
    /// In the order they were added.
    pub projects: Vec<HomeProject>,
}

impl Home {
    /// Home for `overview`.
    pub fn of(overview: &OverviewView) -> Self {
        Self {
            notices: overview.needing_input.iter().map(HomeNotice::of).collect(),
            projects: overview.projects.iter().map(HomeProject::of).collect(),
        }
    }

    /// Without projects, Home says how to add one.
    pub fn has_no_projects(&self) -> bool {
        self.projects.is_empty()
    }
}

/// A session whose agent waits for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeNotice {
    /// `<project>/<slug>`.
    pub session: String,
    /// Such as `shop / checkout — Claude Code needs your input`.
    pub message: String,
}

impl HomeNotice {
    fn of(entry: &NeedsInputView) -> Self {
        Self {
            session: entry.session.clone(),
            message: entry.message.clone(),
        }
    }
}

/// A project's card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeProject {
    pub name: String,
    /// Where its main checkout is, `~` for the home folder.
    pub path: String,
    /// What Dailies knows of it: its preset, its database and where its processes come
    /// from.
    pub chips: Vec<String>,
    pub main_checkout: HomeMainCheckout,
    /// Oldest first.
    pub sessions: Vec<HomeSession>,
}

impl HomeProject {
    fn of(project: &ProjectOverviewView) -> Self {
        let chips = [
            project
                .preset
                .as_ref()
                .map(|preset| format!("{preset} preset")),
            project.database.clone(),
            project.process_source.clone(),
        ];
        Self {
            name: project.name.clone(),
            path: tilde(&project.main_checkout.path, &glib::home_dir()),
            chips: chips.into_iter().flatten().collect(),
            main_checkout: HomeMainCheckout::of(&project.main_checkout),
            sessions: project.sessions.iter().map(HomeSession::of).collect(),
        }
    }
}

/// A project's main checkout, which the user runs (ADR-0004).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeMainCheckout {
    /// Its current branch; `None` when git can't say, and `problem` says why.
    pub branch: Option<String>,
    pub problem: Option<String>,
    /// Its main checkout URL, if the user set one.
    pub url: Option<String>,
}

impl HomeMainCheckout {
    /// What a screen reader reads for its Open in browser, while it has a URL to open.
    pub fn open_label(&self) -> Option<String> {
        self.url.as_deref().map(main_checkout_open_label)
    }

    fn of(main_checkout: &MainCheckoutView) -> Self {
        Self {
            branch: main_checkout.branch.clone(),
            problem: main_checkout.problem.clone(),
            url: main_checkout.url.clone(),
        }
    }
}

/// A session's row on its project's card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeSession {
    /// `<project>/<slug>`: selecting the row shows it.
    pub session: String,
    pub name: String,
    /// `worktree` or `single`.
    pub mode: String,
    /// Its agent, and its session URL without the scheme once it has one.
    pub detail: String,
    /// Its row state, as the core words its session status and its agent state.
    pub state: String,
    pub colour: StateColour,
    /// Its pull request is merged: it is ready to Keep.
    pub is_pull_request_merged: bool,
    /// Its session URL without the scheme, which its Open in browser opens; `None` until
    /// it has one.
    pub url: Option<String>,
}

impl HomeSession {
    /// What a screen reader reads for the row: its name, its row state (which the row
    /// shows by colour too), its agent and session URL, its mode and whether it is ready to
    /// Keep.
    pub fn accessible_label(&self) -> String {
        session_label(
            &self.name,
            &self.state,
            &self.detail,
            &self.mode,
            self.is_pull_request_merged,
        )
    }

    /// What a screen reader reads for its Open in browser, while it has a URL to open.
    pub fn open_label(&self) -> Option<String> {
        self.url.as_deref().map(session_open_label)
    }

    fn of(row: &SessionRowView) -> Self {
        let url = row.url.as_deref().map(without_scheme);
        Self {
            session: row.session.clone(),
            name: row.name.clone(),
            mode: row.mode.clone(),
            detail: [Some(row.detail.as_str()), url]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" \u{b7} "),
            state: row.state.label.clone(),
            colour: row.state.colour.into(),
            is_pull_request_merged: row.is_pull_request_merged,
            url: url.map(str::to_owned),
        }
    }
}

/// Its first letter capitalised: `laravel` → `Laravel`, `still being set up` → `Still
/// being set up`.
pub(crate) fn capitalised(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

/// `path`, with `~` for `home` when it is in it.
pub(crate) fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if !home.as_os_str().is_empty() && home != Path::new("/") => {
            if rest.as_os_str().is_empty() {
                "~".to_owned()
            } else {
                Path::new("~").join(rest).display().to_string()
            }
        }
        _ => path.display().to_string(),
    }
}
