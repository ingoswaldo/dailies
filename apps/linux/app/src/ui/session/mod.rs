//! A session's screen: its header, with its row state, its setup progress and the session
//! outcomes it offers, and its pull request bar with Create pull request, over its tabs: its
//! Agent tab, with the agent's terminal, the session shell and a worktree session's summary,
//! and a worktree session's Environment tab (`ui/environment`). Its Changes tab comes with
//! its issue.

mod agent_tab;
mod create_pull_request_dialog;
mod session_screen;
mod session_summary_card;

pub use self::agent_tab::AgentTab;
pub use self::create_pull_request_dialog::CreatePullRequestDialog;
pub use self::session_screen::{OUTCOME_ACTIONS, SessionScreen};
pub use self::session_summary_card::SessionSummaryCard;
