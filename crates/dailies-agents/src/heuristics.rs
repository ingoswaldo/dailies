//! The agent state guessed from an agent terminal (AG-5), for every agent without hooks: a
//! state machine over what the runner sees, each with the time it happened. It never reads
//! a clock, so tests drive it with made-up times.
//!
//! Output means the agent is working. Once it has been quiet for a while it needs input:
//! output alone can't tell "done" from "waiting", and either way the user has to act.
//! Output just after the user typed or resized the terminal is the echo or a redraw, not
//! the agent at work.

use std::time::{Duration, Instant};

use dailies_domain::agent::AgentState;
use dailies_domain::terminal::TerminalExit;

/// How long without output before a working agent is guessed to need input.
pub const QUIET: Duration = Duration::from_secs(5);

/// How long after input or a resize output is taken as its echo or a redraw.
pub const ECHO_WINDOW: Duration = Duration::from_millis(300);

/// The times the guesses turn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thresholds {
    /// See [`QUIET`].
    pub quiet: Duration,
    /// See [`ECHO_WINDOW`].
    pub echo_window: Duration,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            quiet: QUIET,
            echo_window: ECHO_WINDOW,
        }
    }
}

/// The guessed state of one launch of an agent.
#[derive(Debug, Clone)]
pub struct Heuristics {
    thresholds: Thresholds,
    state: AgentState,
    /// When the agent last showed activity: its launch, or output that wasn't an echo.
    active_at: Instant,
    /// When the user last typed or resized the terminal.
    nudged_at: Option<Instant>,
    exited: bool,
}

impl Heuristics {
    /// An agent launched at `at` in the `launch` state.
    pub fn new(launch: AgentState, at: Instant, thresholds: Thresholds) -> Self {
        Self {
            thresholds,
            state: launch,
            active_at: at,
            nudged_at: None,
            exited: false,
        }
    }

    pub fn state(&self) -> AgentState {
        self.state
    }

    /// The agent wrote output at `at`. Returns the new state, if it changed.
    pub fn output(&mut self, at: Instant) -> Option<AgentState> {
        if self.exited || self.is_echo(at) {
            return None;
        }
        self.active_at = self.active_at.max(at);
        self.change_to(AgentState::Working)
    }

    /// The user typed into the terminal at `at`.
    pub fn input(&mut self, at: Instant) {
        self.nudge(at);
    }

    /// The terminal was resized at `at`.
    pub fn resize(&mut self, at: Instant) {
        self.nudge(at);
    }

    /// The time is `now`. Returns the new state, if it changed.
    pub fn tick(&mut self, now: Instant) -> Option<AgentState> {
        match self.deadline() {
            Some(deadline) if now >= deadline => self.change_to(AgentState::NeedsInput),
            _ => None,
        }
    }

    /// When [`tick`](Self::tick) may next change the state, if it can.
    pub fn deadline(&self) -> Option<Instant> {
        (!self.exited && self.state == AgentState::Working)
            .then(|| self.active_at + self.thresholds.quiet)
    }

    /// The agent exited on its own. Returns the new state, if it changed.
    pub fn exit(&mut self, exit: &TerminalExit) -> Option<AgentState> {
        if self.exited {
            return None;
        }
        self.exited = true;
        self.change_to(AgentState::after_exit(exit))
    }

    fn nudge(&mut self, at: Instant) {
        self.nudged_at = Some(self.nudged_at.map_or(at, |nudged| nudged.max(at)));
    }

    /// Whether output at `at` comes too soon after the last input or resize to be anything
    /// but its echo or a redraw.
    fn is_echo(&self, at: Instant) -> bool {
        self.nudged_at.is_some_and(|nudged| {
            at.checked_duration_since(nudged)
                .is_some_and(|after| after < self.thresholds.echo_window)
        })
    }

    fn change_to(&mut self, state: AgentState) -> Option<AgentState> {
        (self.state != state).then(|| {
            self.state = state;
            state
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake clock: `ms` milliseconds after a fixed start.
    struct Clock(Instant);

    impl Clock {
        fn new() -> Self {
            Self(Instant::now())
        }

        fn at(&self, ms: u64) -> Instant {
            self.0 + Duration::from_millis(ms)
        }
    }

    fn thresholds() -> Thresholds {
        Thresholds {
            quiet: Duration::from_millis(1000),
            echo_window: Duration::from_millis(100),
        }
    }

    fn exit(code: Option<i32>, signal: Option<&str>) -> TerminalExit {
        TerminalExit {
            code,
            signal: signal.map(str::to_owned),
        }
    }

    #[test]
    fn output_means_working() {
        let clock = Clock::new();
        let mut agent = Heuristics::new(AgentState::NeedsInput, clock.at(0), thresholds());

        assert_eq!(agent.output(clock.at(10)), Some(AgentState::Working));
        assert_eq!(agent.state(), AgentState::Working);
    }

    #[test]
    fn quiet_past_the_threshold_means_needs_input() {
        let clock = Clock::new();
        let mut agent = Heuristics::new(AgentState::NeedsInput, clock.at(0), thresholds());
        agent.output(clock.at(10));

        assert_eq!(agent.deadline(), Some(clock.at(1010)));
        assert_eq!(agent.tick(clock.at(1009)), None);
        assert_eq!(agent.tick(clock.at(1010)), Some(AgentState::NeedsInput));
        assert_eq!(agent.deadline(), None);
    }

    #[test]
    fn an_agent_launched_working_needs_input_once_it_stays_quiet() {
        let clock = Clock::new();
        let mut agent = Heuristics::new(AgentState::Working, clock.at(0), thresholds());

        assert_eq!(agent.tick(clock.at(999)), None);
        assert_eq!(agent.tick(clock.at(1000)), Some(AgentState::NeedsInput));
    }

    #[test]
    fn more_output_keeps_it_working() {
        let clock = Clock::new();
        let mut agent = Heuristics::new(AgentState::NeedsInput, clock.at(0), thresholds());
        agent.output(clock.at(0));

        assert_eq!(agent.output(clock.at(900)), None);
        assert_eq!(agent.tick(clock.at(1500)), None);
        assert_eq!(agent.tick(clock.at(1900)), Some(AgentState::NeedsInput));
    }

    #[test]
    fn the_echo_of_input_doesnt_count_as_activity() {
        let clock = Clock::new();
        let mut agent = Heuristics::new(AgentState::NeedsInput, clock.at(0), thresholds());

        agent.input(clock.at(5000));
        assert_eq!(agent.output(clock.at(5050)), None);
        assert_eq!(agent.state(), AgentState::NeedsInput);
        assert_eq!(agent.output(clock.at(5100)), Some(AgentState::Working));
    }

    #[test]
    fn the_redraw_after_a_resize_doesnt_count_as_activity() {
        let clock = Clock::new();
        let mut agent = Heuristics::new(AgentState::NeedsInput, clock.at(0), thresholds());
        agent.output(clock.at(0));
        agent.tick(clock.at(1000));

        agent.resize(clock.at(2000));
        assert_eq!(agent.output(clock.at(2099)), None);
        assert_eq!(agent.state(), AgentState::NeedsInput);
    }

    #[test]
    fn an_echo_doesnt_keep_a_working_agent_from_going_quiet() {
        let clock = Clock::new();
        let mut agent = Heuristics::new(AgentState::NeedsInput, clock.at(0), thresholds());
        agent.output(clock.at(0));

        agent.input(clock.at(900));
        agent.output(clock.at(950));
        assert_eq!(agent.tick(clock.at(1000)), Some(AgentState::NeedsInput));
    }

    #[test]
    fn an_exit_with_code_zero_is_done_and_any_other_is_an_error() {
        let clock = Clock::new();
        let cases = [
            (exit(Some(0), None), AgentState::Done),
            (exit(Some(2), None), AgentState::Error),
            (exit(None, Some("SIGKILL")), AgentState::Error),
        ];
        for (exit, expected) in cases {
            let mut agent = Heuristics::new(AgentState::Working, clock.at(0), thresholds());
            assert_eq!(agent.exit(&exit), Some(expected), "{exit}");
        }
    }

    #[test]
    fn nothing_changes_the_state_after_the_exit() {
        let clock = Clock::new();
        let mut agent = Heuristics::new(AgentState::Working, clock.at(0), thresholds());
        agent.exit(&exit(Some(0), None));

        assert_eq!(agent.output(clock.at(10)), None);
        assert_eq!(agent.tick(clock.at(5000)), None);
        assert_eq!(agent.deadline(), None);
        assert_eq!(agent.exit(&exit(Some(1), None)), None);
        assert_eq!(agent.state(), AgentState::Done);
    }

    #[test]
    fn no_transition_is_reported_twice() {
        let clock = Clock::new();
        let mut agent = Heuristics::new(AgentState::NeedsInput, clock.at(0), thresholds());

        let mut changes = Vec::new();
        for ms in [0, 10, 20, 30] {
            changes.extend(agent.output(clock.at(ms)));
        }
        for ms in [1030, 1040, 3000] {
            changes.extend(agent.tick(clock.at(ms)));
        }
        changes.extend(agent.output(clock.at(3010)));
        changes.extend(agent.exit(&exit(Some(0), None)));

        assert_eq!(
            changes,
            [
                AgentState::Working,
                AgentState::NeedsInput,
                AgentState::Working,
                AgentState::Done,
            ]
        );
    }
}
