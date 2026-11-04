//! A worktree's files (architecture §4.4): copying and linking the gitignored files it
//! needs from the main checkout.

mod copy;

pub(crate) use copy::{CopyError, CopyList, SkipReason, Skipped, bring_in};
