//! A session's terminals as the Agent tab attaches to them: its agent terminal and its
//! session shell (AG-2, TN-1). The model says which terminal a widget shows
//! ([`TerminalId`]); the widget attaches through the model and gets a [`TerminalStream`].

use dailies_core::api;

/// One of a session's terminals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TerminalKind {
    /// The agent terminal, where its agent runs.
    Agent,
    /// The session shell.
    Shell,
}

impl From<TerminalKind> for api::TerminalKind {
    fn from(kind: TerminalKind) -> Self {
        match kind {
            TerminalKind::Agent => Self::Agent,
            TerminalKind::Shell => Self::Shell,
        }
    }
}

/// What a terminal widget attaches to: the terminal `kind` of `session`, as its program's
/// `launch`th start in this host run left it. Each start has a new terminal in the core, so
/// a widget showing an earlier launch attaches again.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TerminalId {
    /// `<project>/<slug>`.
    pub session: String,
    pub kind: TerminalKind,
    /// How many starts of its program the core reported since the app read it first.
    pub launch: u32,
}

/// What a terminal widget sends its terminal, in the order it happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalInput {
    /// What the user typed or pasted, for the terminal's program.
    Typed(Vec<u8>),
    /// The widget's grid is `cols` × `rows` cells now. The last resize wins.
    Resize { cols: u16, rows: u16 },
}

/// One viewer of a session's terminal: its output so far, then its live output, until its
/// program exits and the output closes; and what types into it and resizes it. Dropping
/// it detaches.
pub struct TerminalStream {
    output: async_channel::Receiver<Vec<u8>>,
    input: async_channel::Sender<TerminalInput>,
    detach: Option<Box<dyn FnOnce()>>,
}

impl TerminalStream {
    /// A viewer reading `output` and writing to `input`, which calls `detach` once
    /// dropped. Fakes of [`CoreApi`](crate::CoreApi) make one too.
    pub fn new(
        output: async_channel::Receiver<Vec<u8>>,
        input: async_channel::Sender<TerminalInput>,
        detach: impl FnOnce() + 'static,
    ) -> Self {
        Self {
            output,
            input,
            detach: Some(Box::new(detach)),
        }
    }

    /// The terminal's output, as its program wrote it; it closes once the program has
    /// exited or the viewer detached.
    pub fn output(&self) -> async_channel::Receiver<Vec<u8>> {
        self.output.clone()
    }

    /// Where the widget sends what is typed and its new sizes.
    pub fn input(&self) -> async_channel::Sender<TerminalInput> {
        self.input.clone()
    }

    /// Sends `input` without waiting; whether the terminal took it. It doesn't once its
    /// program stopped reading and the input waiting for it is full.
    pub fn send(&self, input: TerminalInput) -> bool {
        self.input.try_send(input).is_ok()
    }
}

impl std::fmt::Debug for TerminalStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalStream").finish_non_exhaustive()
    }
}

impl Drop for TerminalStream {
    fn drop(&mut self) {
        self.input.close();
        if let Some(detach) = self.detach.take() {
            detach();
        }
    }
}
