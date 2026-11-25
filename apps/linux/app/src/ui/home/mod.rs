//! Home, as on macOS: the sessions whose agent needs input, then every project with its main
//! checkout and its sessions, in libadwaita's controls and Dailies' colours.

#[expect(
    clippy::module_inception,
    reason = "each widget's file is named after it (.ai/rules/linux-structure.md)"
)]
mod home;
mod home_session_row;
mod needs_input_notice;
mod project_card;

pub use self::home::Home;
pub use self::home_session_row::HomeSessionRow;
pub use self::needs_input_notice::NeedsInputNotice;
pub use self::project_card::ProjectCard;
