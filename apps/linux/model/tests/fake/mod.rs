//! A fake core for the model's tests: it answers with what the test set, records what the
//! model asked of it, and sends the events the test sends.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::future::{Future, ready};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;

use dailies_core::api::{
    AgentEdit, ApiError, BeforeDelete, ErrorKind, KeepChoices, NewAgent, NewPullRequest,
    ProjectChoices, SessionChoices,
};
use dailies_core::view_models::{
    ActiveSingleView, AddedProjectView, AgentView, BaseBranchView, BranchCheckView,
    BranchCommitView, BranchOutcomeView, BrowserOpenedView, BrowserView, ChangedFileView,
    ChangesKindView, ChangesView, CleanupItemView, ColourFamily, CommitView, CommittedView,
    ConfigFileView, CutView, DatabaseEngine, DatabaseModeView, DatabasePreviewView, DatabaseView,
    DiffView, EditorOpenedView, EditorView, EndedView, EnvValuesView, EnvironmentView, EventView,
    FindingView, KeepCheckView, KeepOutcomeView, KeptView, KnownAppView, LandingModeView,
    ListingView, LossView, LossesView, MainCheckoutView, MergePlaceView, NeedsInputView,
    OfferedOutcomeView, OverviewView, OwnedView, PreconditionKind, PreconditionView,
    ProcessStateView, ProcessView, ProjectOverviewView, ProjectPreviewView, ProjectView,
    PromptArgumentView, PullRequestProposalView, PullRequestStateView, PullRequestStatusView,
    PullRequestView, PushView, PushedView, QuitView, RebaseRequestView, ReminderCommandView,
    ReminderView, ResumeArgumentView, RowStateView, SessionAgentView, SessionModeView,
    SessionOutcomeView, SessionPreviewView, SessionRowView, SessionStatus, SessionView,
    SettingsView, SetupStepView, StagingView, TerminalRunView, TrustOutcome, TrustStoreView,
    TrustView,
};
use dailies_linux_model::{
    CoreApi, CoreCall, CoreError, LogLine, LogStream, TerminalInput, TerminalKind, TerminalStream,
};

/// Answers a preview of a folder with the choices it was asked with.
pub type Previewer = Box<dyn Fn(&Path, &ProjectChoices) -> Result<ProjectPreviewView, CoreError>>;

/// Answers a session preview of a project with the mode, branch and choices it was asked
/// with.
pub type SessionPreviewer =
    Box<dyn Fn(&str, Option<&str>, &str, &SessionChoices) -> Result<SessionPreviewView, CoreError>>;

/// A terminal the model attached to: what the test writes as its output, what the model
/// sent it, and whether the model detached.
#[derive(Debug, Clone)]
pub struct FakeTerminal {
    pub output: async_channel::Sender<Vec<u8>>,
    pub input: async_channel::Receiver<TerminalInput>,
    pub is_detached: Rc<Cell<bool>>,
}

/// Logs the model attached to: what the test writes as their lines, and whether the model
/// detached.
#[derive(Debug, Clone)]
pub struct FakeLogs {
    pub lines: async_channel::Sender<Vec<LogLine>>,
    pub is_detached: Rc<Cell<bool>>,
}

/// A session's setup steps, and how long setup took in all once they were done.
pub type FakeSetup = (Vec<SetupStepView>, Option<u64>);

pub struct FakeCore {
    pub overview: RefCell<OverviewView>,
    pub sessions: RefCell<Vec<SessionView>>,
    pub quit_stops: RefCell<Result<QuitView, CoreError>>,
    pub shutdowns: Cell<u32>,
    /// The project preview of a folder with the choices it was asked with.
    pub preview: RefCell<Previewer>,
    /// Why adding a project fails; `None` adds it, and the overview lists it.
    pub add_refusal: RefCell<Option<CoreError>>,
    /// Why removing a project fails; `None` removes it, unless it has sessions, which the
    /// core names in its refusal.
    pub remove_refusal: RefCell<Option<CoreError>>,
    /// Adding writes the draft `.dailies.toml`, which isn't committed then.
    pub writes_file: Cell<bool>,
    /// The session preview of a project with what it was asked with.
    pub session_preview: RefCell<SessionPreviewer>,
    /// Why creating a session fails; `None` creates it, and the overview lists it.
    pub create_refusal: RefCell<Option<CoreError>>,
    /// Why stopping, starting or ending a session fails; `None` does it.
    pub outcome_refusal: RefCell<Option<CoreError>>,
    /// Why starting or stopping an agent fails; `None` does it.
    pub agent_refusal: RefCell<Option<CoreError>>,
    /// Why starting a session shell fails; `None` starts it.
    pub shell_refusal: RefCell<Option<CoreError>>,
    /// The terminals the model attached to, in order.
    pub terminals: RefCell<Vec<FakeTerminal>>,
    /// Why restarting, stopping or starting a process or a whole environment fails; `None`
    /// does it.
    pub process_refusal: RefCell<Option<CoreError>>,
    /// While set, a process or environment call answers only once the test sends on its
    /// sender.
    process_gate: RefCell<Option<async_channel::Receiver<()>>>,
    /// The logs the model attached to, in order.
    pub logs: RefCell<Vec<FakeLogs>>,
    /// How many times the model read a session's environment; reads only, so not in
    /// `calls`.
    environment_reads: Cell<usize>,
    /// While set, a read of an environment answers only once the test sends on its
    /// sender, with the environment as it was when it was asked for.
    environment_gate: RefCell<Option<async_channel::Receiver<()>>>,
    /// Each session's database, by `<project>/<slug>`; a session without one has none.
    pub databases: RefCell<HashMap<String, DatabaseView>>,
    /// Why giving a connection URL fails; `None` gives one for a session database of its
    /// own.
    pub database_url_refusal: RefCell<Option<CoreError>>,
    /// Each session's env values, by `<project>/<slug>`; a session without any has none.
    pub env_values: RefCell<HashMap<String, EnvValuesView>>,
    /// Each session's setup steps and how long setup took, by `<project>/<slug>`; a session
    /// without any has none recorded, and was ready in 21 s.
    pub setups: RefCell<HashMap<String, FakeSetup>>,
    /// Each session's changes, by `<project>/<slug>`; a session without any has none.
    changes: RefCell<HashMap<String, FakeChanges>>,
    /// How many times the model read a view of a session's changes.
    changes_reads: Cell<usize>,
    /// How many times the model read a file's diff.
    diff_reads: Cell<usize>,
    /// Why opening a file in the editor fails; `None` opens it.
    pub editor_refusal: RefCell<Option<CoreError>>,
    /// Why staging, unstaging, discarding or committing fails; `None` does it.
    pub review_refusal: RefCell<Option<CoreError>>,
    /// Why pushing fails, alone or after a commit; `None` pushes.
    pub push_refusal: RefCell<Option<CoreError>>,
    /// Each session's Keep check, by `<project>/<slug>`; a session without one is refused.
    pub keep_checks: RefCell<HashMap<String, KeepCheckView>>,
    /// What keeping answers; `None` keeps the session, and the core no longer has it.
    pub keep_outcome: RefCell<Option<Result<KeepOutcomeView, CoreError>>>,
    /// What cutting each session loses, by `<project>/<slug>`; a session without any is
    /// refused.
    pub cut_losses: RefCell<HashMap<String, Result<LossesView, CoreError>>>,
    /// What cutting answers; `None` cuts the session, and the core no longer has it. A cut
    /// that left something leaves the session broken.
    pub cut_outcome: RefCell<Option<Result<CutView, CoreError>>>,
    /// Why asking an agent to rebase fails; `None` asks it.
    pub rebase_refusal: RefCell<Option<CoreError>>,
    /// Each session's pull request, by `<project>/<slug>`; a session without one is in a
    /// merge project.
    pub pull_requests: RefCell<HashMap<String, Result<PullRequestStatusView, CoreError>>>,
    /// How many times the model read a session's pull request; reads only, so not in
    /// `calls`.
    pull_request_reads: Cell<usize>,
    /// What each Create pull request asked for, in order.
    pub created_pull_requests: RefCell<Vec<NewPullRequest>>,
    /// Why creating a pull request fails; `None` creates #13 on GitHub.
    pub create_pull_request_refusal: RefCell<Option<CoreError>>,
    /// The browser and editor settings, as the core keeps them.
    pub settings: RefCell<SettingsView>,
    /// The known browsers, in list order; `chosen` follows the settings.
    pub browsers: RefCell<Vec<BrowserView>>,
    /// The known editors, in list order; `chosen` follows the settings.
    pub editors: RefCell<Vec<EditorView>>,
    /// Why reading the settings fails; `None` reads them.
    pub settings_problem: RefCell<Option<CoreError>>,
    /// Why changing a setting fails; `None` changes it.
    pub setting_refusal: RefCell<Option<CoreError>>,
    /// What trusting the certificate authority answers.
    pub trust: RefCell<Result<TrustView, CoreError>>,
    /// While set, trusting answers only once the test sends on its sender.
    trust_gate: RefCell<Option<async_channel::Receiver<()>>>,
    /// Why opening a session in the browser fails; `None` opens its session URL, which it
    /// refuses without one.
    pub browser_refusal: RefCell<Option<CoreError>>,
    /// The agent definitions, built in first then custom, each with where it was found.
    pub agents: RefCell<Vec<AgentView>>,
    /// Why listing the agents fails; `None` lists them.
    pub agents_problem: RefCell<Option<CoreError>>,
    /// Why adding, editing or removing an agent fails; `None` does it.
    pub agent_change_refusal: RefCell<Option<CoreError>>,
    /// The custom agents the model asked to add, in order.
    pub new_agents: RefCell<Vec<NewAgent>>,
    /// The edits the model sent, with the key of the agent each changes, in order.
    pub agent_edits: RefCell<Vec<(String, AgentEdit)>>,
    /// How many times the model listed the agents; reads only, so not in `calls`.
    agent_reads: Cell<usize>,
    /// While set, listing the agents answers only once the test sends on its sender.
    listing_gate: RefCell<Option<async_channel::Receiver<()>>>,
    /// While set, adding, editing or removing an agent answers only once the test sends on
    /// its sender.
    agent_change_gate: RefCell<Option<async_channel::Receiver<()>>>,
    /// What the model asked for: `preview <path> <choices>`, `add <path> <choices>`,
    /// `remove-project <project>`,
    /// `preview-session <project> <mode> <branch> <choices>`, `create <project> <branch>
    /// <choices>`, `create-single <project> <agent> <prompt>`, `stop <session>`, `start
    /// <session>`, `end <session>`, `start-agent <session>`, `new-conversation <session>`,
    /// `stop-agent <session>`, `attach <session> <agent|shell>`, `start-shell <session>`,
    /// `new-shell <session>`, `restart-environment <session>`, `stop-environment <session>`,
    /// `start-environment <session>`, `restart <session> <process>`, `stop-process <session>
    /// <process>`, `start-process <session> <process>`, `logs <session> <process>`,
    /// `database-url <session>`,
    /// `open-in-editor <session> [<path>]`, `open-session <session>`, `set-browser
    /// <key|default>`, `set-editor <key|default>`, `trust`, `stage <session> <paths|all>`, `unstage <session>
    /// <paths|all>`, `discard <session> <paths>`, `commit <session> <message>`,
    /// `commit-and-push <session> <message>`, `push <session>`, `keep-check <session>`, `keep
    /// <session> <choices>`, `ask-agent <session>`, `cut-losses <session>`, `cut
    /// <session> [skip-hooks]`, `add-agent <name>`, `edit-agent <key>` and `remove-agent
    /// <key>`.
    pub calls: RefCell<Vec<String>>,
    events: (
        async_channel::Sender<EventView>,
        async_channel::Receiver<EventView>,
    ),
}

impl FakeCore {
    /// A core with `projects`, each session of which it also lists as a session.
    pub fn new(projects: Vec<ProjectOverviewView>) -> Rc<Self> {
        let core = Rc::new(Self {
            overview: RefCell::new(OverviewView {
                projects: Vec::new(),
                needing_input: Vec::new(),
            }),
            sessions: RefCell::default(),
            quit_stops: RefCell::new(Ok(QuitView {
                sessions: Vec::new(),
            })),
            shutdowns: Cell::new(0),
            preview: RefCell::new(Box::new(|path, _| Ok(preview_of(path)))),
            add_refusal: RefCell::default(),
            remove_refusal: RefCell::default(),
            writes_file: Cell::new(false),
            session_preview: RefCell::new(Box::new(|project, mode, branch, choices| {
                Ok(session_preview_of(project, mode, branch, choices))
            })),
            create_refusal: RefCell::default(),
            outcome_refusal: RefCell::default(),
            agent_refusal: RefCell::default(),
            shell_refusal: RefCell::default(),
            terminals: RefCell::default(),
            process_refusal: RefCell::default(),
            process_gate: RefCell::default(),
            logs: RefCell::default(),
            environment_reads: Cell::new(0),
            environment_gate: RefCell::default(),
            databases: RefCell::default(),
            database_url_refusal: RefCell::default(),
            env_values: RefCell::default(),
            setups: RefCell::default(),
            changes: RefCell::default(),
            changes_reads: Cell::new(0),
            diff_reads: Cell::new(0),
            editor_refusal: RefCell::default(),
            review_refusal: RefCell::default(),
            push_refusal: RefCell::default(),
            keep_checks: RefCell::default(),
            keep_outcome: RefCell::default(),
            cut_losses: RefCell::default(),
            cut_outcome: RefCell::default(),
            rebase_refusal: RefCell::default(),
            pull_requests: RefCell::default(),
            pull_request_reads: Cell::new(0),
            created_pull_requests: RefCell::default(),
            create_pull_request_refusal: RefCell::default(),
            settings: RefCell::new(settings_of(None, None)),
            browsers: RefCell::new(linux_browsers()),
            editors: RefCell::new(linux_editors()),
            settings_problem: RefCell::default(),
            setting_refusal: RefCell::default(),
            trust: RefCell::new(Ok(trusted_in_nss(TrustOutcome::Trusted))),
            trust_gate: RefCell::default(),
            browser_refusal: RefCell::default(),
            agents: RefCell::new(agents()),
            agents_problem: RefCell::default(),
            agent_change_refusal: RefCell::default(),
            new_agents: RefCell::default(),
            agent_edits: RefCell::default(),
            agent_reads: Cell::new(0),
            listing_gate: RefCell::default(),
            agent_change_gate: RefCell::default(),
            calls: RefCell::default(),
            events: async_channel::unbounded(),
        });
        core.set_projects(projects);
        core
    }

    /// From now on, trusting answers only once the test sends on the returned sender.
    pub fn hold_trust(&self) -> async_channel::Sender<()> {
        let (sender, receiver) = async_channel::unbounded();
        self.trust_gate.replace(Some(receiver));
        sender
    }

    /// From now on, listing the agents answers only once the test sends on the returned
    /// sender, with the agents as they were when they were asked for.
    pub fn hold_agents(&self) -> async_channel::Sender<()> {
        let (sender, receiver) = async_channel::unbounded();
        self.listing_gate.replace(Some(receiver));
        sender
    }

    /// From now on, adding, editing or removing an agent answers only once the test sends
    /// on the returned sender.
    pub fn hold_agent_changes(&self) -> async_channel::Sender<()> {
        let (sender, receiver) = async_channel::unbounded();
        self.agent_change_gate.replace(Some(receiver));
        sender
    }

    /// How many times the model listed the agents.
    pub fn agent_reads(&self) -> usize {
        self.agent_reads.get()
    }

    /// Answers an agent change with `change` run on the agents, unless the change is
    /// refused, once the gate, if any, lets it.
    fn agent_change(
        &self,
        call: String,
        change: impl FnOnce(&mut Vec<AgentView>) -> Result<AgentView, CoreError>,
    ) -> CoreCall<AgentView> {
        self.calls.borrow_mut().push(call);
        let changed = match self.agent_change_refusal.borrow().clone() {
            Some(refusal) => Err(refusal),
            None => change(&mut self.agents.borrow_mut()),
        };
        held(changed, self.agent_change_gate.borrow().clone())
    }
}

/// Answers with `answer` once `gate`, if any, lets it.
fn held<T: 'static>(
    answer: Result<T, CoreError>,
    gate: Option<async_channel::Receiver<()>>,
) -> CoreCall<T> {
    Box::pin(async move {
        if let Some(gate) = gate {
            let _ = gate.recv().await;
        }
        answer
    })
}

impl FakeCore {
    /// From now on, the known browsers `keys` name are detected, and no other.
    pub fn detect_browsers(&self, keys: &[&str]) {
        for browser in self.browsers.borrow_mut().iter_mut() {
            browser.detected = keys.contains(&browser.key.as_str());
        }
    }

    /// From now on, the known editors `keys` name are detected, in list order, and no
    /// other.
    pub fn detect_editors(&self, keys: &[&str]) {
        for editor in self.editors.borrow_mut().iter_mut() {
            editor.detected = keys.contains(&editor.key.as_str());
        }
        let first = self
            .editors
            .borrow()
            .iter()
            .find(|editor| editor.detected)
            .map(known);
        self.settings.borrow_mut().first_detected_editor = first;
    }

    /// From now on the core has `projects` and their sessions.
    pub fn set_projects(&self, projects: Vec<ProjectOverviewView>) {
        let sessions = projects
            .iter()
            .flat_map(|project| {
                project.sessions.iter().map(|row| {
                    let (project, slug) = row
                        .session
                        .split_once('/')
                        .expect("a session is <project>/<slug>");
                    worktree_session(project, slug, SessionStatus::Running)
                })
            })
            .collect();
        *self.sessions.borrow_mut() = sessions;
        self.overview.borrow_mut().projects = projects;
    }

    /// From now on cutting its session loses `losses`.
    pub fn set_cut_losses(&self, losses: LossesView) {
        self.cut_losses
            .borrow_mut()
            .insert(losses.session.clone(), Ok(losses));
    }

    /// From now on the Keep check of its session is `check`.
    pub fn set_keep_check(&self, check: KeepCheckView) {
        self.keep_checks
            .borrow_mut()
            .insert(check.session.clone(), check);
    }

    /// How many times the model read a session's pull request.
    pub fn pull_request_reads(&self) -> usize {
        self.pull_request_reads.get()
    }

    /// From now on the code host says `status` of its session's pull request.
    pub fn set_pull_request(&self, status: PullRequestStatusView) {
        self.pull_requests
            .borrow_mut()
            .insert(status.session.clone(), Ok(status));
    }

    /// From now on the core says `needing_input` wait for the user.
    pub fn set_needing_input(&self, needing_input: Vec<NeedsInputView>) {
        self.overview.borrow_mut().needing_input = needing_input;
    }

    /// Sends `event` as the host would.
    pub fn send(&self, event: EventView) {
        self.events.0.try_send(event).expect("the model listens");
    }

    /// From now on the core has `session` too, its row in its project.
    pub fn add_session(&self, session: SessionView) {
        let row = row_of(&session);
        self.overview
            .borrow_mut()
            .projects
            .iter_mut()
            .find(|project| project.name == session.project)
            .expect("the session's project exists")
            .sessions
            .push(row);
        self.sessions.borrow_mut().push(session);
    }

    /// From now on the session `reference` is in `status`, and offers what it then does.
    pub fn set_status(&self, reference: &str, status: SessionStatus) {
        let mut sessions = self.sessions.borrow_mut();
        let session = sessions
            .iter_mut()
            .find(|session| session.reference() == reference)
            .expect("the core has the session");
        session.status = Some(status);
        session.outcomes = offered(status);
        let row = row_of(session);
        drop(sessions);
        for project in &mut self.overview.borrow_mut().projects {
            for shown in &mut project.sessions {
                if shown.session == reference {
                    shown.clone_from(&row);
                }
            }
        }
    }

    /// From now on the process `name` of the session `reference` is in `state`.
    pub fn set_process(&self, reference: &str, name: &str, state: ProcessStateView) {
        let mut sessions = self.sessions.borrow_mut();
        let process = sessions
            .iter_mut()
            .find(|session| session.reference() == reference)
            .expect("the core has the session")
            .processes
            .iter_mut()
            .find(|process| process.name == name)
            .expect("the session has the process");
        process.pid = (state == ProcessStateView::Running).then_some(4243);
        process.state = state;
    }

    /// How many times the model read a session's environment.
    pub fn environment_reads(&self) -> usize {
        self.environment_reads.get()
    }

    /// Holds the process calls from now on: each answers once the test sends on the
    /// sender returned.
    pub fn hold_process_calls(&self) -> async_channel::Sender<()> {
        let (release, gate) = async_channel::unbounded();
        self.process_gate.replace(Some(gate));
        release
    }

    /// Holds the reads of environments from now on: each answers once the test sends on
    /// the sender returned.
    pub fn hold_environment_reads(&self) -> async_channel::Sender<()> {
        let (release, gate) = async_channel::unbounded();
        self.environment_gate.replace(Some(gate));
        release
    }

    /// From now on the `view` of the changes of the session `reference` lists `files`, and
    /// no diffs of them until [`set_diff`](Self::set_diff).
    pub fn set_changes(&self, reference: &str, view: ChangesKindView, files: Vec<ChangedFileView>) {
        let mut changes = self.changes.borrow_mut();
        let changes = changes.entry(reference.to_owned()).or_default();
        match view {
            ChangesKindView::Uncommitted => changes.uncommitted = files,
            ChangesKindView::Branch => changes.branch = files,
        }
    }

    /// From now on the branch of the session `reference` has `commits`, newest first.
    pub fn set_commits(&self, reference: &str, commits: Vec<BranchCommitView>) {
        self.changes
            .borrow_mut()
            .entry(reference.to_owned())
            .or_default()
            .commits = commits;
    }

    /// From now on the `view` of the changes of the session `reference` can't be read, for
    /// `problem`, as when its checkout is missing.
    pub fn set_changes_problem(&self, reference: &str, problem: &str) {
        self.changes
            .borrow_mut()
            .entry(reference.to_owned())
            .or_default()
            .problem = Some(problem.to_owned());
    }

    /// From now on `diff` is the diff of its file in its view of its session's changes.
    pub fn set_diff(&self, diff: DiffView) {
        self.changes
            .borrow_mut()
            .entry(diff.session.clone())
            .or_default()
            .diffs
            .insert((diff.view.as_str(), diff.file.path.clone()), diff);
    }

    /// From now on pushing the branch of the session `reference` names would send `push`;
    /// `None` when it is pushed.
    pub fn set_push(&self, reference: &str, push: Option<PushView>) {
        self.changes
            .borrow_mut()
            .entry(reference.to_owned())
            .or_default()
            .push = push;
    }

    /// Records `call` of the session `reference` names, then answers with the review
    /// refusal, if any, or with what `then` does to the session's changes.
    fn review_call<T: 'static>(
        &self,
        call: String,
        reference: &str,
        then: impl FnOnce(&mut FakeChanges) -> Result<T, CoreError>,
    ) -> CoreCall<T> {
        self.calls.borrow_mut().push(call);
        if let Some(refusal) = self.review_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        answer(then(
            self.changes
                .borrow_mut()
                .entry(reference.to_owned())
                .or_default(),
        ))
    }

    /// Pushes the branch of `changes`, unless the push refusal or the branch's own refusal
    /// stops it.
    fn push_branch(
        &self,
        reference: &str,
        changes: &mut FakeChanges,
    ) -> Result<PushedView, CoreError> {
        if let Some(refusal) = self.push_refusal.borrow().clone() {
            return Err(refusal);
        }
        let push = changes
            .push
            .take()
            .ok_or_else(|| invalid("there is nothing to push"))?;
        if let Some(refused) = &push.refused {
            let refusal = invalid(refused);
            changes.push = Some(push);
            return Err(refusal);
        }
        Ok(PushedView {
            session: reference.to_owned(),
            remote_branch: push.branch.clone(),
            branch: push.branch,
            remote: push.remote.unwrap_or_else(|| "origin".to_owned()),
            commits: push.commits,
            set_upstream: !push.has_upstream,
        })
    }

    /// How many times the model read a view of a session's changes.
    pub fn changes_reads(&self) -> usize {
        self.changes_reads.get()
    }

    /// How many times the model read a file's diff.
    pub fn diff_reads(&self) -> usize {
        self.diff_reads.get()
    }

    /// The `index`th logs the model attached to.
    pub fn logs(&self, index: usize) -> FakeLogs {
        self.logs.borrow()[index].clone()
    }

    /// Records `call` of `process` of the session `reference` names, then, once the gate
    /// opens, answers with the process refusal, if any, or with the process in `state`.
    fn process_call(
        &self,
        call: &str,
        reference: &str,
        process: &str,
        state: ProcessStateView,
    ) -> CoreCall<SessionView> {
        self.calls
            .borrow_mut()
            .push(format!("{call} {reference} {process}"));
        let refusal = self.process_refusal.borrow().clone();
        let result = if let Some(refusal) = refusal {
            Err(refusal)
        } else {
            self.set_process(reference, process, state);
            Ok(self.session(reference).expect("the core has the session"))
        };
        let gate = self.process_gate.borrow().clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            result
        })
    }

    /// Records `call` of the session `reference` names, then, once the gate opens, answers
    /// with the process refusal, if any, or with the session in `status` and every process
    /// in `state`.
    fn environment_call(
        &self,
        call: &str,
        reference: &str,
        status: SessionStatus,
        state: &ProcessStateView,
    ) -> CoreCall<SessionView> {
        self.calls.borrow_mut().push(format!("{call} {reference}"));
        let refusal = self.process_refusal.borrow().clone();
        let result = if let Some(refusal) = refusal {
            Err(refusal)
        } else {
            self.set_status(reference, status);
            let session = self.session(reference).expect("the core has the session");
            for process in &session.processes {
                self.set_process(reference, &process.name, state.clone());
            }
            Ok(self.session(reference).expect("the core has the session"))
        };
        let gate = self.process_gate.borrow().clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            result
        })
    }

    /// The main checkout URL of `project`, if it has one.
    fn main_checkout_url(&self, project: &str) -> Option<String> {
        self.overview
            .borrow()
            .projects
            .iter()
            .find(|known| known.name == project)
            .and_then(|known| known.main_checkout.url.clone())
    }

    /// The session `reference` names, as the core has it now.
    pub fn session(&self, reference: &str) -> Option<SessionView> {
        self.sessions
            .borrow()
            .iter()
            .find(|session| session.reference() == reference)
            .cloned()
    }

    /// Records `call`, then answers with the agent refusal, if any, or runs the agent of
    /// the session `reference` names as `run`.
    fn agent_call(
        &self,
        call: &str,
        reference: &str,
        run: TerminalRunView,
    ) -> CoreCall<SessionView> {
        self.calls.borrow_mut().push(format!("{call} {reference}"));
        if let Some(refusal) = self.agent_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        let mut sessions = self.sessions.borrow_mut();
        let session = sessions
            .iter_mut()
            .find(|session| session.reference() == reference)
            .expect("the core has the session");
        let agent = session.agent.as_mut().expect("the session has an agent");
        // It has launched once it ran: a new conversation can start while it doesn't run.
        agent.can_start_new_conversation = !run.is_running();
        agent.run = run;
        agent.state = None;
        answer(Ok(session.clone()))
    }

    /// The `index`th terminal the model attached to.
    pub fn terminal(&self, index: usize) -> FakeTerminal {
        self.terminals.borrow()[index].clone()
    }

    /// Records `call`, then answers with the shell refusal, if any, or runs the shell of
    /// the session `reference` names.
    fn shell_call(&self, call: &str, reference: &str) -> CoreCall<SessionView> {
        self.calls.borrow_mut().push(format!("{call} {reference}"));
        if let Some(refusal) = self.shell_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        let mut sessions = self.sessions.borrow_mut();
        let session = sessions
            .iter_mut()
            .find(|session| session.reference() == reference)
            .expect("the core has the session");
        session.shell = TerminalRunView::Running { pid: 4400 };
        answer(Ok(session.clone()))
    }

    fn remove_session(&self, reference: &str) {
        self.sessions
            .borrow_mut()
            .retain(|session| session.reference() != reference);
        for project in &mut self.overview.borrow_mut().projects {
            project.sessions.retain(|row| row.session != reference);
        }
    }

    /// Records `call`, then answers with the outcome refusal, if any, or with `then`.
    fn outcome<T: 'static>(&self, call: String, then: impl FnOnce() -> T) -> CoreCall<T> {
        self.calls.borrow_mut().push(call);
        if let Some(refusal) = self.outcome_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        answer(Ok(then()))
    }
}

impl std::fmt::Debug for FakeCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeCore")
            .field("calls", &self.calls.borrow())
            .finish_non_exhaustive()
    }
}

/// `<path> name=<name> stack=<stack> mode=<mode> url=<url>`, each choice only when made.
fn asked(path: &Path, choices: &ProjectChoices) -> String {
    let mut asked = path.display().to_string();
    for (key, value) in [
        ("name", &choices.name),
        ("stack", &choices.stack),
        ("mode", &choices.default_mode),
        ("url", &choices.url),
    ] {
        if let Some(value) = value {
            let _ = write!(asked, " {key}={value}");
        }
    }
    asked
}

/// ` agent=<key> prompt=<prompt> base=<branch> database=<mode>`, each choice only when made.
fn session_asked(choices: &SessionChoices) -> String {
    let mut asked = String::new();
    for (key, value) in [
        ("agent", &choices.agent),
        ("prompt", &choices.first_prompt),
        ("base", &choices.base_branch),
        ("database", &choices.database),
    ] {
        if let Some(value) = value {
            let _ = write!(asked, " {key}={value}");
        }
    }
    asked
}

/// ` strategy=<s> message=<m> commit=<m> leave=<kinds> skip-hooks merged-confirmed`, each
/// choice only when made.
fn keep_asked(choices: &KeepChoices) -> String {
    let mut asked = String::new();
    for (key, value) in [
        ("strategy", &choices.strategy),
        ("message", &choices.message),
        ("commit", &choices.commit_message),
    ] {
        if let Some(value) = value {
            let _ = write!(asked, " {key}={value}");
        }
    }
    if !choices.leave.is_empty() {
        let _ = write!(asked, " leave={}", choices.leave.join(","));
    }
    if choices.before_delete == BeforeDelete::Skip {
        asked.push_str(" skip-hooks");
    }
    if choices.merged_confirmed {
        asked.push_str(" merged-confirmed");
    }
    asked
}

/// `file` has changes in the index: it is staged, whole or in part.
fn has_staged_changes(file: &ChangedFileView) -> bool {
    matches!(
        file.staging,
        Some(StagingView::Staged | StagingView::Partly)
    )
}

/// `paths`, space-separated, or `all`.
fn listed(paths: Option<&[String]>) -> String {
    paths.map_or_else(|| "all".to_owned(), |paths| paths.join(" "))
}

fn answer<T: 'static>(value: Result<T, CoreError>) -> CoreCall<T> {
    Box::pin(ready(value))
}

impl CoreApi for FakeCore {
    fn overview(&self) -> CoreCall<OverviewView> {
        answer(Ok(self.overview.borrow().clone()))
    }

    fn sessions(&self) -> CoreCall<Vec<SessionView>> {
        answer(Ok(self.sessions.borrow().clone()))
    }

    fn quit_stops(&self) -> CoreCall<QuitView> {
        answer(self.quit_stops.borrow().clone())
    }

    fn preview_project(
        &self,
        path: &Path,
        choices: ProjectChoices,
    ) -> CoreCall<ProjectPreviewView> {
        self.calls
            .borrow_mut()
            .push(format!("preview {}", asked(path, &choices)));
        answer((self.preview.borrow())(path, &choices))
    }

    fn add_project(&self, path: &Path, choices: ProjectChoices) -> CoreCall<AddedProjectView> {
        self.calls
            .borrow_mut()
            .push(format!("add {}", asked(path, &choices)));
        if let Some(refusal) = self.add_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        let name = choices.name.clone().unwrap_or_else(|| folder_name(path));
        let mut added = project(&name, "main", &[]);
        path.clone_into(&mut added.main_checkout.path);
        self.overview.borrow_mut().projects.push(added);
        answer(Ok(AddedProjectView {
            project: ProjectView {
                name,
                path: path.to_owned(),
                main_checkout_url: choices.url,
            },
            written_file: self.writes_file.get().then(|| path.join(".dailies.toml")),
            note: self
                .writes_file
                .get()
                .then(|| ".dailies.toml isn't committed".to_owned()),
        }))
    }

    fn remove_project(&self, project: &str) -> CoreCall<ProjectView> {
        self.calls
            .borrow_mut()
            .push(format!("remove-project {project}"));
        if let Some(refusal) = self.remove_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        let mut overview = self.overview.borrow_mut();
        let Some(index) = overview
            .projects
            .iter()
            .position(|known| known.name == project)
        else {
            return answer(Err(CoreError::Api(ApiError {
                kind: ErrorKind::NotFound,
                message: format!("there is no project {project}"),
            })));
        };
        let sessions: Vec<_> = overview.projects[index]
            .sessions
            .iter()
            .map(|row| row.name.clone())
            .collect();
        if !sessions.is_empty() {
            return answer(Err(CoreError::Api(ApiError {
                kind: ErrorKind::Conflict,
                message: format!(
                    "{project} still has sessions: {}; keep, cut or end them first",
                    sessions.join(", ")
                ),
            })));
        }
        let removed = overview.projects.remove(index);
        answer(Ok(ProjectView {
            name: removed.name,
            path: removed.main_checkout.path,
            main_checkout_url: removed.main_checkout.url,
        }))
    }

    fn preview_session(
        &self,
        project: &str,
        mode: Option<&str>,
        branch: &str,
        choices: SessionChoices,
    ) -> CoreCall<SessionPreviewView> {
        self.calls.borrow_mut().push(format!(
            "preview-session {project} {} {branch}{}",
            mode.unwrap_or("default"),
            session_asked(&choices)
        ));
        answer((self.session_preview.borrow())(
            project, mode, branch, &choices,
        ))
    }

    fn create_session(
        &self,
        project: &str,
        branch: &str,
        choices: SessionChoices,
    ) -> CoreCall<SessionView> {
        self.calls.borrow_mut().push(format!(
            "create {project} {branch}{}",
            session_asked(&choices)
        ));
        if let Some(refusal) = self.create_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        let mut session = worktree_session(project, branch, SessionStatus::Creating);
        if let Some(agent) = &choices.agent {
            session = with_agent(session, &agent_name(agent));
            if let Some(agent_view) = &mut session.agent {
                agent_view.run = TerminalRunView::NotStarted;
            }
        }
        self.add_session(session.clone());
        answer(Ok(session))
    }

    fn create_single_session(
        &self,
        project: &str,
        agent: &str,
        first_prompt: Option<&str>,
        acknowledge_active: bool,
    ) -> CoreCall<SessionView> {
        let mut call = format!("create-single {project} {agent}");
        if let Some(prompt) = first_prompt {
            let _ = write!(call, " prompt={prompt}");
        }
        if acknowledge_active {
            call.push_str(" acknowledged");
        }
        self.calls.borrow_mut().push(call);
        if let Some(refusal) = self.create_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        let session = single_session(project, &agent_name(agent));
        self.add_session(session.clone());
        answer(Ok(session))
    }

    fn stop_session(&self, reference: &str) -> CoreCall<SessionView> {
        self.outcome(format!("stop {reference}"), || {
            self.set_status(reference, SessionStatus::Stopped);
            self.session(reference).expect("the core has the session")
        })
    }

    fn start_session(&self, reference: &str) -> CoreCall<SessionView> {
        self.outcome(format!("start {reference}"), || {
            self.set_status(reference, SessionStatus::Running);
            self.session(reference).expect("the core has the session")
        })
    }

    fn end_session(&self, reference: &str) -> CoreCall<EndedView> {
        self.outcome(format!("end {reference}"), || {
            let session = self.session(reference).expect("the core has the session");
            self.remove_session(reference);
            EndedView {
                session: reference.to_owned(),
                name: session.name,
            }
        })
    }

    fn start_agent(&self, reference: &str) -> CoreCall<SessionView> {
        self.agent_call(
            "start-agent",
            reference,
            TerminalRunView::Running { pid: 4344 },
        )
    }

    fn start_new_conversation(&self, reference: &str) -> CoreCall<SessionView> {
        self.agent_call(
            "new-conversation",
            reference,
            TerminalRunView::Running { pid: 4344 },
        )
    }

    fn stop_agent(&self, reference: &str) -> CoreCall<SessionView> {
        self.agent_call(
            "stop-agent",
            reference,
            TerminalRunView::Exited {
                code: None,
                status: "signal 1 (SIGHUP)".to_owned(),
            },
        )
    }

    fn attach_terminal(&self, reference: &str, kind: TerminalKind) -> CoreCall<TerminalStream> {
        let kind_name = match kind {
            TerminalKind::Agent => "agent",
            TerminalKind::Shell => "shell",
        };
        self.calls
            .borrow_mut()
            .push(format!("attach {reference} {kind_name}"));
        let (output, read) = async_channel::unbounded();
        let (typed, input) = async_channel::unbounded();
        let is_detached = Rc::new(Cell::new(false));
        self.terminals.borrow_mut().push(FakeTerminal {
            output,
            input,
            is_detached: Rc::clone(&is_detached),
        });
        answer(Ok(TerminalStream::new(read, typed, move || {
            is_detached.set(true);
        })))
    }

    fn start_shell(&self, reference: &str) -> CoreCall<SessionView> {
        self.shell_call("start-shell", reference)
    }

    fn new_shell(&self, reference: &str) -> CoreCall<SessionView> {
        self.shell_call("new-shell", reference)
    }

    fn environment(&self, reference: &str) -> CoreCall<EnvironmentView> {
        self.environment_reads.set(self.environment_reads.get() + 1);
        let session = self.session(reference).expect("the core has the session");
        let mut environment = environment_of(&session);
        environment.database = self.databases.borrow().get(reference).cloned();
        environment.env = self.env_values.borrow().get(reference).cloned();
        if let Some((steps, ready_in_ms)) = self.setups.borrow().get(reference).cloned() {
            environment.setup_steps = steps;
            environment.ready_in_ms = ready_in_ms;
        }
        let gate = self.environment_gate.borrow().clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            Ok(environment)
        })
    }

    fn database_url(&self, reference: &str) -> CoreCall<String> {
        self.calls
            .borrow_mut()
            .push(format!("database-url {reference}"));
        if let Some(refusal) = self.database_url_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        let databases = self.databases.borrow();
        let url = databases
            .get(reference)
            .filter(|database| database.has_connection_url)
            .and_then(|database| database.name.as_deref())
            .map(|name| format!("mysql://shop:secret@127.0.0.1:3306/{name}"))
            .ok_or_else(|| invalid("the session has no database of its own"));
        answer(url)
    }

    fn restart_environment(&self, reference: &str) -> CoreCall<SessionView> {
        self.environment_call(
            "restart-environment",
            reference,
            SessionStatus::Running,
            &ProcessStateView::Running,
        )
    }

    fn stop_environment(&self, reference: &str) -> CoreCall<SessionView> {
        self.environment_call(
            "stop-environment",
            reference,
            SessionStatus::Stopped,
            &ProcessStateView::Stopped,
        )
    }

    fn start_environment(&self, reference: &str) -> CoreCall<SessionView> {
        self.environment_call(
            "start-environment",
            reference,
            SessionStatus::Running,
            &ProcessStateView::Running,
        )
    }

    fn restart_process(&self, reference: &str, process: &str) -> CoreCall<SessionView> {
        self.process_call("restart", reference, process, ProcessStateView::Running)
    }

    fn stop_process(&self, reference: &str, process: &str) -> CoreCall<SessionView> {
        self.process_call(
            "stop-process",
            reference,
            process,
            ProcessStateView::Stopped,
        )
    }

    fn start_process(&self, reference: &str, process: &str) -> CoreCall<SessionView> {
        self.process_call(
            "start-process",
            reference,
            process,
            ProcessStateView::Running,
        )
    }

    fn attach_logs(&self, reference: &str, process: &str) -> CoreCall<LogStream> {
        self.calls
            .borrow_mut()
            .push(format!("logs {reference} {process}"));
        let (lines, read) = async_channel::unbounded();
        let is_detached = Rc::new(Cell::new(false));
        self.logs.borrow_mut().push(FakeLogs {
            lines,
            is_detached: Rc::clone(&is_detached),
        });
        answer(Ok(LogStream::new(read, move || is_detached.set(true))))
    }

    fn changes(&self, reference: &str, view: ChangesKindView) -> CoreCall<ChangesView> {
        self.changes_reads.set(self.changes_reads.get() + 1);
        let session = self.session(reference).expect("the core has the session");
        let is_single = session.mode == SessionModeView::Single;
        if is_single && view == ChangesKindView::Branch {
            return answer(Err(invalid("a single session has no branch changes")));
        }
        let changes = self
            .changes
            .borrow()
            .get(reference)
            .cloned()
            .unwrap_or_default();
        answer(Ok(changes.view(reference, view, &session)))
    }

    fn file_diff(&self, reference: &str, view: ChangesKindView, path: &str) -> CoreCall<DiffView> {
        self.diff_reads.set(self.diff_reads.get() + 1);
        let diff = self.changes.borrow().get(reference).and_then(|changes| {
            changes
                .diffs
                .get(&(view.as_str(), path.to_owned()))
                .cloned()
        });
        answer(diff.ok_or_else(|| invalid(&format!("{path} isn't in these changes"))))
    }

    fn open_in_editor(&self, reference: &str, path: Option<&str>) -> CoreCall<EditorOpenedView> {
        self.calls.borrow_mut().push(match path {
            Some(path) => format!("open-in-editor {reference} {path}"),
            None => format!("open-in-editor {reference}"),
        });
        if let Some(refusal) = self.editor_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        let checkout = PathBuf::from(format!("/home/dev/.dailies/worktrees/{reference}"));
        answer(Ok(EditorOpenedView {
            editor: KnownAppView {
                key: "vscode".to_owned(),
                name: "Visual Studio Code".to_owned(),
            },
            opened: path.map_or_else(|| checkout.clone(), |path| checkout.join(path)),
            checkout,
        }))
    }

    fn open_session(&self, reference: &str) -> CoreCall<BrowserOpenedView> {
        self.calls
            .borrow_mut()
            .push(format!("open-session {reference}"));
        if let Some(refusal) = self.browser_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        // A single session opens its project's main checkout URL.
        let url = self
            .session(reference)
            .and_then(|session| match session.mode {
                SessionModeView::Worktree => session.url,
                SessionModeView::Single => self.main_checkout_url(&session.project),
            });
        answer(
            url.map(|url| BrowserOpenedView { url })
                .ok_or_else(|| invalid(&format!("{reference} has no session URL"))),
        )
    }

    fn open_main_checkout(&self, project: &str) -> CoreCall<BrowserOpenedView> {
        self.calls
            .borrow_mut()
            .push(format!("open-main-checkout {project}"));
        if let Some(refusal) = self.browser_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        answer(
            self.main_checkout_url(project)
                .map(|url| BrowserOpenedView { url })
                .ok_or_else(|| invalid(&format!("{project} has no main checkout URL"))),
        )
    }

    fn settings(&self) -> CoreCall<SettingsView> {
        if let Some(problem) = self.settings_problem.borrow().clone() {
            return answer(Err(problem));
        }
        answer(Ok(self.settings.borrow().clone()))
    }

    fn browsers(&self) -> CoreCall<Vec<BrowserView>> {
        if let Some(problem) = self.settings_problem.borrow().clone() {
            return answer(Err(problem));
        }
        let chosen = self.settings.borrow().browser.clone().map(|app| app.key);
        let mut browsers = self.browsers.borrow().clone();
        for browser in &mut browsers {
            browser.chosen = chosen.as_ref() == Some(&browser.key);
        }
        answer(Ok(browsers))
    }

    fn editors(&self) -> CoreCall<Vec<EditorView>> {
        if let Some(problem) = self.settings_problem.borrow().clone() {
            return answer(Err(problem));
        }
        let chosen = self.settings.borrow().editor.clone().map(|app| app.key);
        let mut editors = self.editors.borrow().clone();
        for editor in &mut editors {
            editor.chosen = chosen.as_ref() == Some(&editor.key);
        }
        answer(Ok(editors))
    }

    fn set_browser(&self, key: Option<&str>) -> CoreCall<SettingsView> {
        self.calls
            .borrow_mut()
            .push(format!("set-browser {}", key.unwrap_or("default")));
        if let Some(refusal) = self.setting_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        let browser = key.map(|key| {
            self.browsers
                .borrow()
                .iter()
                .find(|browser| browser.key == key)
                .map(|browser| KnownAppView {
                    key: browser.key.clone(),
                    name: browser.name.clone(),
                })
                .expect("the browser is known")
        });
        self.settings.borrow_mut().browser = browser;
        answer(Ok(self.settings.borrow().clone()))
    }

    fn set_session_url_port(&self, port: u16) -> CoreCall<SettingsView> {
        self.calls
            .borrow_mut()
            .push(format!("set-session-url-port {port}"));
        if let Some(refusal) = self.setting_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        self.settings.borrow_mut().session_url_port = port;
        answer(Ok(self.settings.borrow().clone()))
    }

    fn set_editor(&self, key: Option<&str>) -> CoreCall<SettingsView> {
        self.calls
            .borrow_mut()
            .push(format!("set-editor {}", key.unwrap_or("default")));
        if let Some(refusal) = self.setting_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        let editor = key.map(|key| {
            self.editors
                .borrow()
                .iter()
                .find(|editor| editor.key == key)
                .map(known)
                .expect("the editor is known")
        });
        self.settings.borrow_mut().editor = editor;
        answer(Ok(self.settings.borrow().clone()))
    }

    fn trust(&self) -> CoreCall<TrustView> {
        self.calls.borrow_mut().push("trust".to_owned());
        let trusted = self.trust.borrow().clone();
        let gate = self.trust_gate.borrow().clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            trusted
        })
    }

    fn agents(&self) -> CoreCall<Vec<AgentView>> {
        self.agent_reads.set(self.agent_reads.get() + 1);
        let listed = match self.agents_problem.borrow().clone() {
            Some(problem) => Err(problem),
            None => Ok(self.agents.borrow().clone()),
        };
        held(listed, self.listing_gate.borrow().clone())
    }

    fn add_agent(&self, agent: NewAgent) -> CoreCall<AgentView> {
        self.new_agents.borrow_mut().push(agent.clone());
        self.agent_change(format!("add-agent {}", agent.name), move |agents| {
            let added = AgentView {
                key: agent.name.to_lowercase().replace(' ', "-"),
                name: agent.name,
                command: agent.command,
                arguments: agent.arguments,
                prompt: agent.prompt,
                resume: agent.resume,
                built_in: false,
                found: None,
            };
            agents.push(added.clone());
            Ok(added)
        })
    }

    fn edit_agent(&self, key: &str, edit: AgentEdit) -> CoreCall<AgentView> {
        self.agent_edits
            .borrow_mut()
            .push((key.to_owned(), edit.clone()));
        let key = key.to_owned();
        self.agent_change(format!("edit-agent {key}"), move |agents| {
            let agent = agents
                .iter_mut()
                .find(|agent| agent.key == key && !agent.built_in)
                .ok_or_else(|| invalid(&format!("no custom agent {key}")))?;
            if let Some(name) = edit.name {
                agent.name = name;
            }
            if let Some(command) = edit.command {
                agent.command = command;
            }
            if let Some(arguments) = edit.arguments {
                agent.arguments = arguments;
            }
            if let Some(prompt) = edit.prompt {
                agent.prompt = prompt;
            }
            if let Some(resume) = edit.resume {
                agent.resume = resume;
            }
            Ok(agent.clone())
        })
    }

    fn remove_agent(&self, key: &str) -> CoreCall<AgentView> {
        let key = key.to_owned();
        self.agent_change(format!("remove-agent {key}"), move |agents| {
            let index = agents
                .iter()
                .position(|agent| agent.key == key && !agent.built_in)
                .ok_or_else(|| invalid(&format!("no custom agent {key}")))?;
            Ok(agents.remove(index))
        })
    }

    fn stage(&self, reference: &str, paths: Option<&[String]>) -> CoreCall<()> {
        let call = format!("stage {reference} {}", listed(paths));
        self.review_call(call, reference, |changes| {
            changes.set_staging(paths, StagingView::Staged);
            Ok(())
        })
    }

    fn unstage(&self, reference: &str, paths: Option<&[String]>) -> CoreCall<()> {
        let call = format!("unstage {reference} {}", listed(paths));
        self.review_call(call, reference, |changes| {
            changes.set_staging(paths, StagingView::Unstaged);
            Ok(())
        })
    }

    fn discard(&self, reference: &str, paths: &[String]) -> CoreCall<()> {
        let call = format!("discard {reference} {}", paths.join(" "));
        self.review_call(call, reference, |changes| {
            changes
                .uncommitted
                .retain(|file| !paths.contains(&file.path));
            Ok(())
        })
    }

    fn commit(&self, reference: &str, message: &str) -> CoreCall<CommittedView> {
        let call = format!("commit {reference} {message}");
        self.review_call(call, reference, |changes| changes.commit(reference))
    }

    fn commit_and_push(&self, reference: &str, message: &str) -> CoreCall<CommittedView> {
        let call = format!("commit-and-push {reference} {message}");
        self.review_call(call, reference, |changes| {
            let mut committed = changes.commit(reference)?;
            match self.push_branch(reference, changes) {
                Ok(pushed) => committed.pushed = Some(pushed),
                Err(error) => committed.push_failure = Some(error.to_string()),
            }
            Ok(committed)
        })
    }

    fn push(&self, reference: &str) -> CoreCall<PushedView> {
        self.calls.borrow_mut().push(format!("push {reference}"));
        let mut changes = self.changes.borrow_mut();
        let changes = changes.entry(reference.to_owned()).or_default();
        answer(self.push_branch(reference, changes))
    }

    fn keep_check(&self, reference: &str) -> CoreCall<KeepCheckView> {
        self.calls
            .borrow_mut()
            .push(format!("keep-check {reference}"));
        let check = self.keep_checks.borrow().get(reference).cloned();
        answer(check.ok_or_else(|| invalid("no Keep check")))
    }

    fn keep_session(&self, reference: &str, choices: KeepChoices) -> CoreCall<KeepOutcomeView> {
        self.calls
            .borrow_mut()
            .push(format!("keep {reference}{}", keep_asked(&choices)));
        let outcome = self.keep_outcome.borrow().clone();
        if let Some(outcome) = outcome {
            return answer(outcome);
        }
        let check = self.keep_checks.borrow().get(reference).cloned();
        let check = check.expect("the session has a Keep check");
        self.remove_session(reference);
        answer(Ok(KeepOutcomeView::Kept(kept_of(&check, &choices))))
    }

    fn cut_losses(&self, reference: &str) -> CoreCall<LossesView> {
        self.calls
            .borrow_mut()
            .push(format!("cut-losses {reference}"));
        let losses = self.cut_losses.borrow().get(reference).cloned();
        answer(losses.unwrap_or_else(|| Err(invalid("no losses"))))
    }

    fn cut_session(&self, reference: &str, before_delete: BeforeDelete) -> CoreCall<CutView> {
        let skipping = if before_delete == BeforeDelete::Skip {
            " skip-hooks"
        } else {
            ""
        };
        self.calls
            .borrow_mut()
            .push(format!("cut {reference}{skipping}"));
        let outcome = self.cut_outcome.borrow().clone();
        if let Some(outcome) = outcome {
            if outcome.as_ref().is_ok_and(|cut| !cut.left.is_empty()) {
                self.set_status(reference, SessionStatus::Broken);
            }
            return answer(outcome);
        }
        self.remove_session(reference);
        answer(Ok(CutView {
            session: reference.to_owned(),
            removed: Vec::new(),
            left: Vec::new(),
            kept_branch: None,
        }))
    }

    fn ask_agent_to_rebase(&self, reference: &str) -> CoreCall<RebaseRequestView> {
        self.calls
            .borrow_mut()
            .push(format!("ask-agent {reference}"));
        if let Some(refusal) = self.rebase_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        answer(Ok(RebaseRequestView {
            session: reference.to_owned(),
            request: "Rebase onto main".to_owned(),
        }))
    }

    fn pull_request(&self, reference: &str) -> CoreCall<PullRequestStatusView> {
        self.pull_request_reads
            .set(self.pull_request_reads.get() + 1);
        let status = self.pull_requests.borrow().get(reference).cloned();
        answer(status.unwrap_or_else(|| {
            Ok(PullRequestStatusView {
                session: reference.to_owned(),
                landing: LandingModeView::Merge,
                code_host: None,
                pull_request: None,
                problem: None,
                proposal: None,
            })
        }))
    }

    fn create_pull_request(
        &self,
        reference: &str,
        new: NewPullRequest,
    ) -> CoreCall<PullRequestStatusView> {
        self.calls
            .borrow_mut()
            .push(format!("create pull request {reference}"));
        self.created_pull_requests.borrow_mut().push(new.clone());
        if let Some(refusal) = self.create_pull_request_refusal.borrow().clone() {
            return answer(Err(refusal));
        }
        let state = if new.draft {
            PullRequestStateView::Draft
        } else {
            PullRequestStateView::Open
        };
        let created = PullRequestView {
            number: 13,
            state,
            url: "https://github.com/acme/shop/pull/13".to_owned(),
        };
        // The core records it on the session, and reads it from the code host again.
        if let Some(session) = self
            .sessions
            .borrow_mut()
            .iter_mut()
            .find(|session| session.reference() == reference)
        {
            session.pull_request = Some(created.clone());
        }
        let mut status = pull_request_status(reference, state);
        status.pull_request = Some(created);
        self.set_pull_request(status.clone());
        answer(Ok(status))
    }

    fn subscribe(&self) -> async_channel::Receiver<EventView> {
        self.events.1.clone()
    }

    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()>>> {
        self.shutdowns.set(self.shutdowns.get() + 1);
        Box::pin(ready(()))
    }
}

/// A session's changes, as the fake core has them.
#[derive(Debug, Clone, Default)]
struct FakeChanges {
    uncommitted: Vec<ChangedFileView>,
    branch: Vec<ChangedFileView>,
    /// The commits on the branch, newest first.
    commits: Vec<BranchCommitView>,
    /// By the view's name and the file's path.
    diffs: HashMap<(&'static str, String), DiffView>,
    /// Why neither view can be read.
    problem: Option<String>,
    /// What pushing the branch would send; `None` when it is pushed.
    push: Option<PushView>,
}

impl FakeChanges {
    /// Puts `paths` of its uncommitted files, or every one of them, in `staging`.
    fn set_staging(&mut self, paths: Option<&[String]>, staging: StagingView) {
        for file in &mut self.uncommitted {
            if paths.is_none_or(|paths| paths.contains(&file.path)) {
                file.staging = Some(staging);
            }
        }
    }

    /// Commits what is staged, as `c0ffee1`: its files staged whole leave the uncommitted
    /// changes, those partly staged keep what wasn't, and the branch has one more commit
    /// to push.
    fn commit(&mut self, reference: &str) -> Result<CommittedView, CoreError> {
        if !self.uncommitted.iter().any(has_staged_changes) {
            return Err(invalid("nothing is staged to commit"));
        }
        self.uncommitted
            .retain(|file| file.staging != Some(StagingView::Staged));
        for file in &mut self.uncommitted {
            file.staging = Some(StagingView::Unstaged);
        }
        let push = self.push.get_or_insert_with(|| PushView {
            branch: reference.rsplit('/').next().unwrap_or(reference).to_owned(),
            remote: Some("origin".to_owned()),
            commits: 0,
            has_upstream: true,
            refused: None,
        });
        push.commits += 1;
        Ok(CommittedView {
            session: reference.to_owned(),
            commit: "c0ffee1".to_owned(),
            pushed: None,
            push_failure: None,
        })
    }

    /// Its `view`, as the core reports it of `session`, `reference`.
    fn view(&self, reference: &str, view: ChangesKindView, session: &SessionView) -> ChangesView {
        let files = match (&self.problem, view) {
            (Some(_), _) => Vec::new(),
            (None, ChangesKindView::Uncommitted) => self.uncommitted.clone(),
            (None, ChangesKindView::Branch) => self.branch.clone(),
        };
        let count = |files: &[ChangedFileView]| u32::try_from(files.len()).expect("a few files");
        let is_worktree = session.mode == SessionModeView::Worktree;
        ChangesView {
            session: reference.to_owned(),
            view,
            base_branch: session.base_branch.clone(),
            added: files
                .iter()
                .filter_map(|file| file.added)
                .map(u64::from)
                .sum(),
            removed: files
                .iter()
                .filter_map(|file| file.removed)
                .map(u64::from)
                .sum(),
            files,
            uncommitted_count: count(&self.uncommitted),
            branch_count: is_worktree.then(|| count(&self.branch)),
            staged_count: u32::try_from(
                self.uncommitted
                    .iter()
                    .filter(|file| has_staged_changes(file))
                    .count(),
            )
            .expect("a few files"),
            commits: match view {
                ChangesKindView::Uncommitted => Vec::new(),
                ChangesKindView::Branch => self.commits.clone(),
            },
            live: true,
            problem: self.problem.clone(),
            push: self.push.clone(),
        }
    }
}

/// The environment view of the worktree session `session`: its processes, up while it
/// runs, its session URL routed to `web`, set up in 21 s by the `laravel` preset and
/// `.dailies.toml`, its processes from `php artisan dev`.
pub fn environment_of(session: &SessionView) -> EnvironmentView {
    let status = session.status.expect("a worktree session has a status");
    let running = session
        .processes
        .iter()
        .filter(|process| process.is_running());
    EnvironmentView {
        session: session.reference(),
        status,
        problem: session.problem.clone(),
        preset: Some("laravel".to_owned()),
        config_files: vec![".dailies.toml".to_owned()],
        process_source: Some("php artisan dev".to_owned()),
        ready_in_ms: Some(21_000),
        processes: session.processes.clone(),
        running_processes: u32::try_from(running.count()).expect("a few processes"),
        can_stop: matches!(
            status,
            SessionStatus::Running | SessionStatus::Crashing | SessionStatus::NoProcesses
        ),
        can_start: status == SessionStatus::Stopped,
        routed_process: session
            .processes
            .iter()
            .any(|process| process.name == "web")
            .then(|| "web".to_owned()),
        database: None,
        env: None,
        setup_steps: Vec::new(),
    }
}

/// The project `name`, on `branch` in its main checkout, with `sessions` (slugs).
pub fn project(name: &str, branch: &str, sessions: &[&str]) -> ProjectOverviewView {
    ProjectOverviewView {
        name: name.to_owned(),
        preset: Some("laravel".to_owned()),
        database: None,
        process_source: None,
        main_checkout: MainCheckoutView {
            path: PathBuf::from(format!("/code/{name}")),
            branch: Some(branch.to_owned()),
            problem: None,
            url: None,
            label: branch.to_owned(),
        },
        sessions: sessions
            .iter()
            .map(|slug| SessionRowView {
                session: format!("{name}/{slug}"),
                name: (*slug).to_owned(),
                mode: "worktree".to_owned(),
                agent: "Claude Code".to_owned(),
                detail: "Claude Code".to_owned(),
                url: None,
                state: RowStateView {
                    label: "Running".to_owned(),
                    colour: ColourFamily::Green,
                    guess: false,
                },
                is_pull_request_merged: false,
            })
            .collect(),
    }
}

/// The worktree session `<project>/<slug>` in `status`, with a `web` process and no agent.
pub fn worktree_session(project: &str, slug: &str, status: SessionStatus) -> SessionView {
    SessionView {
        project: project.to_owned(),
        slug: slug.to_owned(),
        name: slug.to_owned(),
        mode: SessionModeView::Worktree,
        branch: slug.to_owned(),
        base_branch: Some("main".to_owned()),
        worktree: Some(PathBuf::from(format!(
            "/home/dev/.dailies/worktrees/{project}/{slug}"
        ))),
        main_checkout: None,
        status: Some(status),
        problem: None,
        url: None,
        processes: vec![ProcessView {
            name: "web".to_owned(),
            port: 41000,
            command: None,
            state: ProcessStateView::Running,
            pid: Some(4242),
        }],
        owned: Vec::new(),
        agent: None,
        shell: TerminalRunView::NotStarted,
        is_merged: false,
        outcomes: offered(status),
        pull_request: None,
    }
}

/// The single session `<agent> on main` of `project`, whose agent `agent` runs in its main
/// checkout.
pub fn single_session(project: &str, agent: &str) -> SessionView {
    let name = format!("{agent} on main");
    let session = SessionView {
        project: project.to_owned(),
        slug: name.to_lowercase().replace(' ', "-"),
        name,
        mode: SessionModeView::Single,
        branch: "main".to_owned(),
        base_branch: None,
        worktree: None,
        main_checkout: Some(PathBuf::from(format!("/code/{project}"))),
        status: None,
        problem: None,
        url: None,
        processes: Vec::new(),
        owned: Vec::new(),
        agent: None,
        shell: TerminalRunView::NotStarted,
        is_merged: false,
        outcomes: vec![OfferedOutcomeView {
            outcome: SessionOutcomeView::End,
            disabled: None,
        }],
        pull_request: None,
    };
    with_agent(session, agent)
}

/// What a worktree session in `status` offers, as the core's policy says.
fn offered(status: SessionStatus) -> Vec<OfferedOutcomeView> {
    use SessionOutcomeView::{Cut, Keep, Start, Stop};
    let enabled = |outcome| OfferedOutcomeView {
        outcome,
        disabled: None,
    };
    let setting_up = |outcome| OfferedOutcomeView {
        outcome,
        disabled: Some("still being set up".to_owned()),
    };
    match status {
        SessionStatus::Creating => vec![setting_up(Keep), setting_up(Cut)],
        SessionStatus::Running | SessionStatus::Crashing | SessionStatus::NoProcesses => {
            vec![enabled(Keep), enabled(Stop), enabled(Cut)]
        }
        SessionStatus::Stopped => vec![enabled(Keep), enabled(Start), enabled(Cut)],
        SessionStatus::Failed | SessionStatus::Broken => vec![enabled(Cut)],
    }
}

/// The sidebar row of `session`: its state as the core words its session status.
fn row_of(session: &SessionView) -> SessionRowView {
    let (label, colour) = match session.status {
        Some(SessionStatus::Creating) => ("Setting up", ColourFamily::Grey),
        Some(SessionStatus::Stopped) => ("Stopped", ColourFamily::Grey),
        Some(SessionStatus::Failed) => ("Setup failed", ColourFamily::Red),
        _ => ("Running", ColourFamily::Green),
    };
    let agent = session
        .agent
        .as_ref()
        .map_or_else(|| "No agent".to_owned(), |agent| agent.name.clone());
    SessionRowView {
        session: session.reference(),
        name: session.name.clone(),
        mode: session.mode.as_str().to_owned(),
        agent: agent.clone(),
        detail: agent,
        url: session.url.clone(),
        state: RowStateView {
            label: label.to_owned(),
            colour,
            guess: false,
        },
        is_pull_request_merged: false,
    }
}

/// The name of the agent `key`, as the fake's agents are named.
fn agent_name(key: &str) -> String {
    agents()
        .into_iter()
        .find(|agent| agent.key == key)
        .map_or_else(|| key.to_owned(), |agent| agent.name)
}

/// The fake's agents: Claude Code and Gemini CLI are detected, Codex isn't.
pub fn agents() -> Vec<AgentView> {
    [
        ("claude", "Claude Code", true),
        ("codex", "Codex", false),
        ("gemini", "Gemini CLI", true),
    ]
    .into_iter()
    .map(|(key, name, is_found)| AgentView {
        key: key.to_owned(),
        name: name.to_owned(),
        command: key.to_owned(),
        arguments: Vec::new(),
        prompt: PromptArgumentView::Positional,
        resume: ResumeArgumentView::None,
        built_in: true,
        found: is_found.then(|| PathBuf::from(format!("/usr/bin/{key}"))),
    })
    .collect()
}

/// The custom agent Aider, not detected: `aider --no-git`, which takes its first prompt
/// after `--message` and resumes by the id Dailies picks.
pub fn aider() -> AgentView {
    AgentView {
        key: "aider".to_owned(),
        name: "Aider".to_owned(),
        command: "aider".to_owned(),
        arguments: vec!["--no-git".to_owned()],
        prompt: PromptArgumentView::Flag {
            flag: "--message".to_owned(),
        },
        resume: ResumeArgumentView::Exact {
            start_flag: "--session-id".to_owned(),
            resume_flag: "--resume".to_owned(),
        },
        built_in: false,
        found: None,
    }
}

/// The session preview of `project` (a Laravel project at `/code/<project>` on `main`, with
/// the branches `main` and `develop` and a cloned session database) for `mode`, `branch` and
/// `choices`: a worktree session by default, which a new branch can be created for.
pub fn session_preview_of(
    project: &str,
    mode: Option<&str>,
    branch: &str,
    choices: &SessionChoices,
) -> SessionPreviewView {
    let is_single = mode == Some("single");
    let base = choices
        .base_branch
        .clone()
        .unwrap_or_else(|| "main".to_owned());
    let agents = agents();
    let agent_problem = match &choices.agent {
        Some(key) => agents
            .iter()
            .find(|agent| &agent.key == key)
            .filter(|agent| agent.found.is_none())
            .map(|agent| format!("{} isn't detected on this computer", agent.name)),
        None if is_single => Some("a single session needs an agent".to_owned()),
        None => None,
    };
    let database = choices
        .database
        .clone()
        .unwrap_or_else(|| "clone".to_owned());
    let check = (!branch.is_empty()).then(|| BranchCheckView {
        outcome: BranchOutcomeView::New,
        remote: None,
        message: format!("A new branch {branch} from {base}"),
        session_url: Some(format!("https://{branch}.{project}.localhost:7443")),
        is_slug_suffixed: false,
    });
    SessionPreviewView {
        project: project.to_owned(),
        default_mode: SessionModeView::Worktree,
        mode: if is_single {
            SessionModeView::Single
        } else {
            SessionModeView::Worktree
        },
        base_branches: ["develop", "main"]
            .into_iter()
            .map(|name| BaseBranchView {
                name: name.to_owned(),
                is_default: name == "main",
            })
            .collect(),
        base_branch: Some(base),
        base_branch_problem: None,
        branch: check,
        database: Some(DatabasePreviewView {
            default_mode: "clone".to_owned(),
            default_origin: "stack preset".to_owned(),
            mode: database.clone(),
            description: format!("{database} the main checkout's database"),
        }),
        database_problem: None,
        can_create: agent_problem.is_none() && (is_single || !branch.is_empty()),
        agents,
        agent_problem,
        main_checkout: PathBuf::from(format!("/code/{project}")),
        main_checkout_branch: "main".to_owned(),
        active_single_sessions: Vec::new(),
        single_warning: None,
        config_problem: None,
        config_warning: None,
    }
}

/// `preview` while the single session `Claude Code on main` of its project is active.
pub fn with_active_single_session(mut preview: SessionPreviewView) -> SessionPreviewView {
    preview.active_single_sessions = vec![ActiveSingleView {
        session: format!("{}/claude-code-on-main", preview.project),
        name: "Claude Code on main".to_owned(),
        agent: "Claude Code".to_owned(),
        is_agent_running: true,
    }];
    preview.single_warning =
        Some("Claude Code on main is already working in the main checkout.".to_owned());
    preview
}

/// `session` with the agent `name` running.
pub fn with_agent(mut session: SessionView, name: &str) -> SessionView {
    session.agent = Some(SessionAgentView {
        key: "claude".to_owned(),
        name: name.to_owned(),
        run: TerminalRunView::Running { pid: 4343 },
        state: None,
        resumes: false,
        can_start_new_conversation: false,
    });
    session
}

/// `project` with the row of its session `slug` saying `label` in `colour`.
pub fn with_row_state(
    mut project: ProjectOverviewView,
    slug: &str,
    label: &str,
    colour: ColourFamily,
) -> ProjectOverviewView {
    let row = project
        .sessions
        .iter_mut()
        .find(|row| row.name == slug)
        .expect("the project has the session");
    row.state = RowStateView {
        label: label.to_owned(),
        colour,
        guess: label.ends_with("(guess)"),
    };
    project
}

/// The session `<project>/<slug>`, whose agent `agent` waits for the user.
pub fn needing_input(project: &str, slug: &str, agent: &str) -> NeedsInputView {
    NeedsInputView {
        session: format!("{project}/{slug}"),
        project: project.to_owned(),
        name: slug.to_owned(),
        agent: agent.to_owned(),
        guess: false,
        message: format!("{project} / {slug} \u{2014} {agent} needs your input"),
    }
}

fn folder_name(path: &Path) -> String {
    path.file_name()
        .expect("a folder has a name")
        .to_string_lossy()
        .into_owned()
}

/// The project preview of a Laravel repository at `path` without a `.dailies.toml`, whose
/// draft names the preset.
pub fn preview_of(path: &Path) -> ProjectPreviewView {
    ProjectPreviewView {
        path: path.to_owned(),
        folder_problem: None,
        suggested_name: Some(folder_name(path)),
        name_problem: None,
        suggested_stack: Some("laravel".to_owned()),
        config_file: Some(ConfigFileView {
            text: "stack = \"laravel\"\n".to_owned(),
            is_existing: false,
        }),
        effective_config: Some("[app]\nport = 8000  # laravel preset\n".to_owned()),
        config_problem: None,
        findings: vec![
            FindingView {
                label: "Laravel 13".to_owned(),
                evidence: "composer.json laravel/framework ^13.0".to_owned(),
            },
            FindingView {
                label: "SQLite".to_owned(),
                evidence: ".env DB_CONNECTION=sqlite".to_owned(),
            },
        ],
    }
}

/// The project preview of the folder at `path`, which the core refuses with `problem`.
pub fn refused_folder(path: &Path, problem: &str) -> ProjectPreviewView {
    ProjectPreviewView {
        path: path.to_owned(),
        folder_problem: Some(problem.to_owned()),
        ..ProjectPreviewView::default()
    }
}

/// What keeping the session `check` is of with `choices` did: merged with the strategy
/// chosen as `c0ffee1`, and removed every clean-up item but those left.
pub fn kept_of(check: &KeepCheckView, choices: &KeepChoices) -> KeptView {
    // The processes always stop; their item names the session URL, which goes with them.
    let (removed, left_behind) = check
        .cleanup
        .iter()
        .filter_map(|item| {
            let kind = match item.kind.as_str() {
                "processes" => "route",
                kind => kind,
            };
            Some(OwnedView {
                kind: kind.to_owned(),
                name: item.name.clone()?,
            })
        })
        .partition(|owned| !choices.leave.contains(&owned.kind));
    let landed = check.landing == LandingModeView::PullRequest;
    KeptView {
        session: check.session.clone(),
        branch: check.branch.clone(),
        base_branch: check.base_branch.clone(),
        strategy: choices
            .strategy
            .clone()
            .unwrap_or_else(|| "squash".to_owned()),
        commit: (!landed && !check.is_nothing_to_merge).then(|| "c0ffee1".to_owned()),
        removed,
        left_behind,
        failed: Vec::new(),
        reminder: ReminderView {
            general: "The main checkout may need its dependencies and migrations.".to_owned(),
            commands: vec![ReminderCommandView {
                command: "php artisan migrate".to_owned(),
                reason: "the branch adds 1 migration".to_owned(),
            }],
        },
        pull_request: check.pull_request.clone(),
    }
}

/// The Keep check of the worktree session `reference` names in a merge project: two
/// commits to squash into `main` in its main checkout, which is ready, and its session
/// URL, session database, worktree and branch to clean up.
pub fn merge_check(reference: &str) -> KeepCheckView {
    let (project, slug) = reference
        .split_once('/')
        .expect("a session is <project>/<slug>");
    let passed = |kind| PreconditionView {
        kind,
        is_passed: true,
        instead: None,
        is_detached: false,
        files: Vec::new(),
        sessions: Vec::new(),
    };
    KeepCheckView {
        session: reference.to_owned(),
        branch: slug.to_owned(),
        base_branch: "main".to_owned(),
        commits: 2,
        files: 3,
        added: 40,
        removed: 6,
        uncommitted: Vec::new(),
        main_checkout: PathBuf::from(format!("/code/{project}")),
        place: Some(MergePlaceView::MainCheckout),
        preconditions: vec![
            passed(PreconditionKind::OnBaseBranch),
            passed(PreconditionKind::NoUncommittedChanges),
            passed(PreconditionKind::NoActiveSingleSession),
        ],
        blocked: None,
        is_nothing_to_merge: false,
        is_merged: false,
        cleanup: vec![
            cleanup_item(
                "processes",
                Some(&format!("{slug}.{project}.localhost:7443")),
                true,
                &[],
            ),
            cleanup_item("database", Some(&format!("{project}_{slug}")), false, &[]),
            cleanup_item(
                "worktree",
                Some(&format!("/home/dev/.dailies/worktrees/{project}/{slug}")),
                false,
                &[],
            ),
            cleanup_item("branch", Some(slug), false, &["worktree"]),
        ],
        squash_message: format!("Merge {slug}"),
        main_database: Some(project.to_owned()),
        can_keep: true,
        landing: LandingModeView::Merge,
        pull_request: None,
        confirm_merged: None,
    }
}

/// The Keep check of the worktree session `reference` names in a `pull-request` project,
/// whose pull request #12 is in `state` on GitHub: Keep merges nothing, and is refused
/// until it is merged.
pub fn landing_check(reference: &str, state: PullRequestStateView) -> KeepCheckView {
    let is_merged = state == PullRequestStateView::Merged;
    KeepCheckView {
        place: None,
        preconditions: Vec::new(),
        blocked: (!is_merged)
            .then(|| "#12 isn't merged on GitHub yet: merge it there first".to_owned()),
        can_keep: is_merged,
        landing: LandingModeView::PullRequest,
        pull_request: Some(pull_request_of(state)),
        ..merge_check(reference)
    }
}

/// Pull request #12 in `state`.
pub fn pull_request_of(state: PullRequestStateView) -> PullRequestView {
    PullRequestView {
        number: 12,
        state,
        url: "https://github.com/acme/shop/pull/12".to_owned(),
    }
}

/// What GitHub says of the pull request of the session `reference` names in a
/// `pull-request` project: #12 in `state`.
pub fn pull_request_status(reference: &str, state: PullRequestStateView) -> PullRequestStatusView {
    PullRequestStatusView {
        session: reference.to_owned(),
        landing: LandingModeView::PullRequest,
        code_host: Some("GitHub".to_owned()),
        pull_request: Some(pull_request_of(state)),
        problem: None,
        proposal: None,
    }
}

/// What GitHub says of the session `reference` names in a `pull-request` project whose
/// branch has no pull request yet: Create pull request, against `main`, refused for
/// `refused`.
pub fn proposing_status(reference: &str, refused: Option<&str>) -> PullRequestStatusView {
    PullRequestStatusView {
        pull_request: None,
        proposal: Some(PullRequestProposalView {
            title: "Add the cart".to_owned(),
            body: "Add the cart\nShow the total".to_owned(),
            base_branch: "main".to_owned(),
            refused: refused.map(str::to_owned),
        }),
        ..pull_request_status(reference, PullRequestStateView::Open)
    }
}

/// What cutting the worktree session `reference` names loses: its session URL, its MySQL
/// session database, its worktree with two uncommitted files, and its branch with one
/// commit main doesn't have, pushed to `origin`.
pub fn losses_of(reference: &str) -> LossesView {
    let (project, slug) = reference
        .split_once('/')
        .expect("a session is <project>/<slug>");
    LossesView {
        session: reference.to_owned(),
        losses: vec![
            LossView::SessionUrl {
                url: format!("https://{slug}.{project}.localhost:7443"),
            },
            LossView::Database {
                engine: DatabaseEngine::Mysql,
                name: format!("{project}_{slug}"),
                server: Some("127.0.0.1:3306".to_owned()),
            },
            LossView::Worktree {
                path: PathBuf::from(format!("/home/dev/.dailies/worktrees/{project}/{slug}")),
                uncommitted: ListingView::Listed {
                    items: vec!["app/Cart.php".to_owned(), "tests/CartTest.php".to_owned()],
                },
            },
            LossView::Branch {
                name: slug.to_owned(),
                base_branch: "main".to_owned(),
                lost: ListingView::Listed {
                    items: vec![CommitView {
                        id: "c0ffee1".to_owned(),
                        subject: "Add the cart".to_owned(),
                    }],
                },
                pushed: vec![format!("origin/{slug}")],
            },
        ],
        kept_branch: None,
    }
}

/// A clean-up item of `kind`, ticked.
fn cleanup_item(
    kind: &str,
    name: Option<&str>,
    is_required: bool,
    requires: &[&str],
) -> CleanupItemView {
    CleanupItemView {
        kind: kind.to_owned(),
        name: name.map(str::to_owned),
        is_ticked: true,
        is_required,
        requires: requires.iter().map(|kind| (*kind).to_owned()).collect(),
    }
}

/// The browser and editor settings: `browser` and `editor` chosen by their keys, or the
/// defaults; Visual Studio Code is the first detected editor, and the proxy listens on
/// 7443.
pub fn settings_of(browser: Option<(&str, &str)>, editor: Option<(&str, &str)>) -> SettingsView {
    let app = |(key, name): (&str, &str)| KnownAppView {
        key: key.to_owned(),
        name: name.to_owned(),
    };
    SettingsView {
        browser: browser.map(app),
        editor: editor.map(app),
        first_detected_editor: Some(app(("vscode", "Visual Studio Code"))),
        session_url_port: 7443,
        proxy_port: 7443,
        clean_urls: false,
        resolver_port: 7053,
    }
}

/// Linux's known browsers in list order, Google Chrome and Firefox detected.
pub fn linux_browsers() -> Vec<BrowserView> {
    [
        ("chrome", "Google Chrome", true),
        ("firefox", "Firefox", true),
        ("brave", "Brave Browser", false),
        ("edge", "Microsoft Edge", false),
    ]
    .into_iter()
    .map(|(key, name, detected)| BrowserView {
        key: key.to_owned(),
        name: name.to_owned(),
        detected,
        chosen: false,
        needs_clean_urls: false,
    })
    .collect()
}

/// Linux's known editors in list order, Visual Studio Code and Zed detected.
pub fn linux_editors() -> Vec<EditorView> {
    [
        ("vscode", "Visual Studio Code", true),
        ("cursor", "Cursor", false),
        ("phpstorm", "PhpStorm", false),
        ("zed", "Zed", true),
        ("sublime", "Sublime Text", false),
    ]
    .into_iter()
    .map(|(key, name, detected)| EditorView {
        key: key.to_owned(),
        name: name.to_owned(),
        detected,
        chosen: false,
    })
    .collect()
}

/// What trusting in the user's NSS databases did: `outcome`, in the shared database and
/// one Firefox profile's, with the command that trusts it system-wide.
pub fn trusted_in_nss(outcome: TrustOutcome) -> TrustView {
    TrustView {
        certificate: PathBuf::from("/home/dev/.dailies/ca/root.crt"),
        outcome,
        store: TrustStoreView::NssDatabases {
            databases: vec![
                PathBuf::from("/home/dev/.pki/nssdb"),
                PathBuf::from("/home/dev/.mozilla/firefox/abc.default-release"),
            ],
        },
        should_replace: false,
        system_command: Some(
            "sudo cp /home/dev/.dailies/ca/root.crt /usr/local/share/ca-certificates/dailies.crt && sudo update-ca-certificates".to_owned(),
        ),
    }
}

/// `editor` as the settings name it.
fn known(editor: &EditorView) -> KnownAppView {
    KnownAppView {
        key: editor.key.clone(),
        name: editor.name.clone(),
    }
}

/// The core's refusal of a request, as an invalid one.
pub fn invalid(message: &str) -> CoreError {
    CoreError::Api(ApiError {
        kind: ErrorKind::Invalid,
        message: message.to_owned(),
    })
}

/// A MySQL session database `name` on `127.0.0.1:3306` in `mode`: a `clone` copies
/// `shop` then runs `php artisan migrate --force`; one of its own was created by Dailies
/// and has a connection URL.
pub fn mysql_database(name: &str, mode: DatabaseModeView) -> DatabaseView {
    let is_owned = mode != DatabaseModeView::Shared;
    DatabaseView {
        engine: Some(DatabaseEngine::Mysql),
        name: Some(name.to_owned()),
        server: Some("127.0.0.1:3306".to_owned()),
        mode: Some(mode),
        source: (mode == DatabaseModeView::Clone).then(|| "shop".to_owned()),
        after: is_owned.then(|| "php artisan migrate --force".to_owned()),
        is_owned,
        has_connection_url: is_owned,
    }
}
