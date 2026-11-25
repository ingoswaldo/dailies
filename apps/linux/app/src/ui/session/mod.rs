//! A session's screen: its header, with its row state, its setup progress and the session
//! outcomes it offers. Its Agent, Changes and Environment tabs come with their issues.

mod session_screen;

pub use self::session_screen::{OUTCOME_SHORTCUTS, SessionScreen};
