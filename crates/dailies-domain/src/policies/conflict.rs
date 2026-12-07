//! Sessions that share the main checkout (SE-5). A single session is active from the
//! moment it is created until it is ended, whether its agent runs or not. Worktree
//! sessions never work in the main checkout, so they never count.

use crate::naming::ProjectName;
use crate::session::SessionMode;

/// What the conflict rules need to know about a session.
pub trait SessionPlace {
    /// The project the session belongs to.
    fn project(&self) -> &ProjectName;
    fn mode(&self) -> SessionMode;
}

/// The active single sessions of `project` among `sessions`, in their order. An ended
/// session has left Dailies, so every single session of the project that is still there
/// is active.
pub fn active_single_sessions<'a, S: SessionPlace>(
    project: &ProjectName,
    sessions: &'a [S],
) -> Vec<&'a S> {
    sessions
        .iter()
        .filter(|session| session.project() == project && session.mode() == SessionMode::Single)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Session {
        name: &'static str,
        project: ProjectName,
        mode: SessionMode,
        is_agent_running: bool,
    }

    impl SessionPlace for Session {
        fn project(&self) -> &ProjectName {
            &self.project
        }

        fn mode(&self) -> SessionMode {
            self.mode
        }
    }

    fn session(
        name: &'static str,
        project: &str,
        mode: SessionMode,
        is_agent_running: bool,
    ) -> Session {
        Session {
            name,
            project: project.parse().unwrap(),
            mode,
            is_agent_running,
        }
    }

    #[test]
    fn only_single_sessions_of_the_project_are_active_whether_or_not_their_agent_runs() {
        let sessions = [
            session("Claude Code on main", "shop", SessionMode::Single, true),
            session("feat-x", "shop", SessionMode::Worktree, true),
            session("Codex on main", "shop", SessionMode::Single, false),
            session("Claude Code on main", "blog", SessionMode::Single, true),
        ];

        let active = active_single_sessions(&"shop".parse().unwrap(), &sessions);

        let names: Vec<_> = active.iter().map(|session| session.name).collect();
        assert_eq!(names, ["Claude Code on main", "Codex on main"]);
        assert!(!active[1].is_agent_running);
    }

    #[test]
    fn a_project_with_only_worktree_sessions_has_no_active_single_session() {
        let sessions = [session("feat-x", "shop", SessionMode::Worktree, true)];

        assert!(active_single_sessions(&"shop".parse().unwrap(), &sessions).is_empty());
    }
}
