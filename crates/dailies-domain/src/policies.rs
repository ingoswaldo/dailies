//! Rules that decide whether an action may go ahead (architecture §4.1).

pub mod conflict;
pub mod destructive;
pub mod keep;
pub mod outcomes;
pub mod push;
