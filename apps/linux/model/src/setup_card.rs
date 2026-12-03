//! The Environment tab's Setup card, as the macOS app's: each step of the session's setup,
//! done, running or failed with its error, with what it did and how long it took, then how
//! long setup took in all.

use dailies_core::view_models::{SetupStepOutcome, SetupStepView};

/// What the Setup card shows.
#[derive(Clone, PartialEq, Eq)]
pub struct SetupCard {
    /// In the order they ran.
    pub steps: Vec<SetupStepRow>,
    /// `Ready in 21 s`, once every step is done.
    pub ready_in: Option<String>,
    /// Instead of steps: that the session was set up before Dailies recorded them.
    pub notice: Option<String>,
}

/// One setup step, as the card words it.
#[derive(Clone, PartialEq, Eq)]
pub struct SetupStepRow {
    pub label: String,
    /// What it did; `None` when the core gives nothing.
    pub detail: Option<String>,
    /// How long it took, as [`duration`] words it, once it ended.
    pub duration: Option<String>,
    pub state: SetupStepState,
    /// Why it failed.
    pub error: Option<String>,
}

/// Where a setup step is, which its row marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupStepState {
    Done,
    Running,
    Failed,
}

impl SetupCard {
    /// The card of `steps`, which took `ready_in_ms` in all once done.
    pub(crate) fn of(steps: &[SetupStepView], ready_in_ms: Option<u64>) -> Self {
        Self {
            steps: steps.iter().map(SetupStepRow::of).collect(),
            ready_in: ready_in_ms.map(|took| format!("Ready in {}", duration(took))),
            notice: steps.is_empty().then(|| {
                "No recorded steps: this session was set up before Dailies recorded them."
                    .to_owned()
            }),
        }
    }
}

impl SetupStepRow {
    fn of(step: &SetupStepView) -> Self {
        let (state, error) = match &step.outcome {
            SetupStepOutcome::Done => (SetupStepState::Done, None),
            SetupStepOutcome::Running => (SetupStepState::Running, None),
            SetupStepOutcome::Failed { error } => (SetupStepState::Failed, Some(error.clone())),
        };
        Self {
            label: step.label.clone(),
            detail: (!step.detail.is_empty()).then(|| step.detail.clone()),
            duration: step.duration_ms.map(duration),
            state,
            error,
        }
    }
}

/// `120 ms`, `2.4 s`, `21 s`, `3 min 5 s`: tenths of a second only under ten seconds.
fn duration(milliseconds: u64) -> String {
    match milliseconds {
        0..1_000 => format!("{milliseconds} ms"),
        1_000..10_000 => format!("{}.{} s", milliseconds / 1_000, milliseconds % 1_000 / 100),
        10_000..60_000 => format!("{} s", milliseconds / 1_000),
        _ => format!(
            "{} min {} s",
            milliseconds / 60_000,
            milliseconds % 60_000 / 1_000
        ),
    }
}

impl std::fmt::Debug for SetupCard {
    /// Leaves out the steps' details and errors, which can hold credentials.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetupCard")
            .field("steps", &self.steps)
            .field("ready_in", &self.ready_in)
            .field("notice", &self.notice)
            .finish()
    }
}

impl std::fmt::Debug for SetupStepRow {
    /// Leaves out its detail and error, which can hold credentials.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetupStepRow")
            .field("label", &self.label)
            .field("duration", &self.duration)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}
