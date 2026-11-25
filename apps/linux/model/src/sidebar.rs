//! The sidebar's rows, as the model lists them from the overview: Home, then each project
//! with its main checkout and its sessions. Add project and Settings are the window's own.

use dailies_core::view_models::OverviewView;

use crate::host_model::Selection;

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
    fn new(
        kind: SidebarItemKind,
        title: &str,
        subtitle: Option<&str>,
        session: Option<&str>,
    ) -> Self {
        glib::Object::builder()
            .property("kind", kind)
            .property("title", title)
            .property("subtitle", subtitle)
            .property("session", session)
            .build()
    }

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
}

/// The rows the sidebar lists for `overview`, in order.
pub(crate) fn items(overview: &OverviewView) -> Vec<SidebarItem> {
    let mut items = vec![SidebarItem::new(SidebarItemKind::Home, "", None, None)];
    for project in &overview.projects {
        items.push(SidebarItem::new(
            SidebarItemKind::Project,
            &project.name,
            project.preset.as_deref(),
            None,
        ));
        items.push(SidebarItem::new(
            SidebarItemKind::MainCheckout,
            &project.main_checkout.label,
            None,
            None,
        ));
        for session in &project.sessions {
            items.push(SidebarItem::new(
                SidebarItemKind::Session,
                &session.name,
                Some(&session.detail),
                Some(&session.session),
            ));
        }
    }
    items
}
