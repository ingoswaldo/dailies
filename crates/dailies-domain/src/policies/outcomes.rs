//! Which session outcomes a session offers right now (SE-8), in the order its screen shows
//! them, so every shell offers the same ones.

use crate::session::SessionStatus;

/// What the user can choose for a session: a session outcome, or Start, which brings a
/// stopped worktree session's environment back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionOutcome {
    Keep,
    Stop,
    Start,
    Cut,
    End,
}

/// A session outcome a session offers, and whether it can be chosen now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfferedOutcome {
    pub outcome: SessionOutcome,
    /// Why it is offered but can't be chosen yet; `None` when it can.
    pub disabled: Option<&'static str>,
}

/// A session, as far as the outcomes it offers go: a worktree session in its session
/// status, and whether Keep merged it but couldn't finish its clean-up; or a single
/// session, which has no session status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    Worktree {
        status: SessionStatus,
        is_merged: bool,
    },
    Single,
}

/// Why a worktree session still being set up can't be kept or cut yet.
const STILL_SETTING_UP: &str = "still being set up";

/// The outcomes `session` offers now, in the order its screen shows them: a worktree
/// session's Keep, then Stop while its environment is up or Start while it is stopped, then
/// Cut; a single session's End. A worktree session still being set up shows Keep and Cut,
/// disabled until its setup ends. One whose setup failed, or that is broken because its
/// worktree is gone or a cut is half done, can only be cut; but one Keep merged and
/// couldn't finish cleaning up can also be kept again, which only retries the clean-up.
pub fn offered(session: Session) -> Vec<OfferedOutcome> {
    use SessionOutcome::{Cut, End, Keep, Start, Stop};
    let Session::Worktree { status, is_merged } = session else {
        return vec![enabled(End)];
    };
    match status {
        SessionStatus::Creating => vec![
            disabled(Keep, STILL_SETTING_UP),
            disabled(Cut, STILL_SETTING_UP),
        ],
        SessionStatus::Running | SessionStatus::Crashing | SessionStatus::NoProcesses => {
            vec![enabled(Keep), enabled(Stop), enabled(Cut)]
        }
        SessionStatus::Stopped => vec![enabled(Keep), enabled(Start), enabled(Cut)],
        SessionStatus::Broken if is_merged => vec![enabled(Keep), enabled(Cut)],
        SessionStatus::Failed | SessionStatus::Broken => vec![enabled(Cut)],
    }
}

fn enabled(outcome: SessionOutcome) -> OfferedOutcome {
    OfferedOutcome {
        outcome,
        disabled: None,
    }
}

fn disabled(outcome: SessionOutcome, reason: &'static str) -> OfferedOutcome {
    OfferedOutcome {
        outcome,
        disabled: Some(reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A worktree session in `status` that Keep hasn't merged.
    fn worktree(status: SessionStatus) -> Session {
        Session::Worktree {
            status,
            is_merged: false,
        }
    }

    #[test]
    fn a_running_worktree_session_can_be_kept_stopped_or_cut() {
        assert_eq!(
            offered(worktree(SessionStatus::Running)),
            [
                enabled(SessionOutcome::Keep),
                enabled(SessionOutcome::Stop),
                enabled(SessionOutcome::Cut),
            ]
        );
    }

    #[test]
    fn a_stopped_worktree_session_offers_start_where_a_running_one_offers_stop() {
        assert_eq!(
            offered(worktree(SessionStatus::Stopped)),
            [
                enabled(SessionOutcome::Keep),
                enabled(SessionOutcome::Start),
                enabled(SessionOutcome::Cut),
            ]
        );
    }

    #[test]
    fn a_crashing_worktree_session_or_one_without_processes_can_be_stopped_like_a_running_one() {
        for status in [SessionStatus::Crashing, SessionStatus::NoProcesses] {
            assert_eq!(
                offered(worktree(status)),
                [
                    enabled(SessionOutcome::Keep),
                    enabled(SessionOutcome::Stop),
                    enabled(SessionOutcome::Cut),
                ],
                "{status:?}"
            );
        }
    }

    #[test]
    fn a_worktree_session_whose_setup_failed_or_that_is_broken_can_only_be_cut() {
        for status in [SessionStatus::Failed, SessionStatus::Broken] {
            assert_eq!(
                offered(worktree(status)),
                [enabled(SessionOutcome::Cut)],
                "{status:?}"
            );
        }
    }

    #[test]
    fn a_broken_worktree_session_keep_merged_can_be_kept_again_to_finish_its_clean_up() {
        let merged = Session::Worktree {
            status: SessionStatus::Broken,
            is_merged: true,
        };

        assert_eq!(
            offered(merged),
            [enabled(SessionOutcome::Keep), enabled(SessionOutcome::Cut)]
        );
    }

    #[test]
    fn a_worktree_session_still_being_set_up_shows_keep_and_cut_disabled_saying_why() {
        let disabled = |outcome| OfferedOutcome {
            outcome,
            disabled: Some("still being set up"),
        };

        assert_eq!(
            offered(worktree(SessionStatus::Creating)),
            [
                disabled(SessionOutcome::Keep),
                disabled(SessionOutcome::Cut)
            ]
        );
    }

    #[test]
    fn a_single_session_can_only_be_ended() {
        assert_eq!(offered(Session::Single), [enabled(SessionOutcome::End)]);
    }
}
