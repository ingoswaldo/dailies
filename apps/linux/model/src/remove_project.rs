//! Remove project… (PR-6): what it asks before Dailies forgets a project, whose main
//! checkout stays on disk as it is, or the sessions to keep, cut or end first, worded as
//! the macOS app's alert. Then why the core refused, if it did.

use dailies_core::view_models::ProjectOverviewView;

use crate::core::CoreError;

/// What Remove project… asks, or says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveProjectAlert {
    pub heading: String,
    pub body: String,
    /// The destructive button that removes the project; `None` when the alert only says
    /// something, with OK.
    pub confirm: Option<String>,
}

impl RemoveProjectAlert {
    /// What removing `project` asks first; while it has sessions, which ones to keep, cut
    /// or end before it can be removed.
    pub(crate) fn of(project: &ProjectOverviewView) -> Self {
        if !project.sessions.is_empty() {
            let sessions: Vec<&str> = project
                .sessions
                .iter()
                .map(|row| row.name.as_str())
                .collect();
            let them = if sessions.len() == 1 { "it" } else { "them" };
            return Self {
                heading: format!("\u{201c}{}\u{201d} still has sessions", project.name),
                body: format!(
                    "Keep, cut or end {them} before removing the project: {}.",
                    listed(&sessions)
                ),
                confirm: None,
            };
        }
        Self {
            heading: format!("Remove \u{201c}{}\u{201d} from Dailies?", project.name),
            body: format!(
                "Dailies forgets the project. Its folder stays on disk as it is:\n{}",
                project.main_checkout.path.display()
            ),
            confirm: Some("Remove".to_owned()),
        }
    }

    /// Why the core refused to remove the project: `error`.
    pub(crate) fn refused(error: &CoreError) -> Self {
        Self {
            heading: "Couldn't remove the project".to_owned(),
            body: error.to_string(),
            confirm: None,
        }
    }
}

/// `a`, `a and b`, `a, b, and c`, as the macOS app lists them.
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}
