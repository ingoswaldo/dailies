//! A session's screen: its header, with its row state, its setup progress and the session
//! outcomes it offers, over its tabs: its Agent tab, with the agent's terminal and the
//! session shell, and a worktree session's Environment tab (`ui/environment`). Its Changes
//! tab comes with its issue.

mod agent_tab;
mod session_screen;

pub use self::agent_tab::AgentTab;
pub use self::session_screen::{OUTCOME_SHORTCUTS, SessionScreen, TAB_SHORTCUTS};
