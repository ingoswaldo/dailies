//! The sidebar (architecture §4.13), as on macOS: the brand row, which shows Home, then
//! each project with its main checkout and its sessions, then Add project and Settings.

mod logo_mark;
#[expect(
    clippy::module_inception,
    reason = "each widget's file is named after it (.ai/rules/linux-structure.md)"
)]
mod sidebar;
mod sidebar_row;

pub use self::logo_mark::LogoMark;
pub use self::sidebar::Sidebar;
pub use self::sidebar_row::SidebarRow;
