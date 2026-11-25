//! A fake core for the model's tests: it answers with what the test set, records what the
//! model asked of it, and sends the events the test sends.

use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::future::{Future, ready};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;

use dailies_core::api::{ApiError, ErrorKind, ProjectChoices};
use dailies_core::view_models::{
    AddedProjectView, ColourFamily, ConfigFileView, EventView, FindingView, MainCheckoutView,
    NeedsInputView, OverviewView, ProcessStateView, ProcessView, ProjectOverviewView,
    ProjectPreviewView, ProjectView, QuitView, RowStateView, SessionAgentView, SessionModeView,
    SessionRowView, SessionStatus, SessionView, TerminalRunView,
};
use dailies_linux_model::{CoreApi, CoreCall, CoreError};

/// Answers a preview of a folder with the choices it was asked with.
pub type Previewer = Box<dyn Fn(&Path, &ProjectChoices) -> Result<ProjectPreviewView, CoreError>>;

pub struct FakeCore {
    pub overview: RefCell<OverviewView>,
    pub sessions: RefCell<Vec<SessionView>>,
    pub quit_stops: RefCell<Result<QuitView, CoreError>>,
    pub shutdowns: Cell<u32>,
    /// The project preview of a folder with the choices it was asked with.
    pub preview: RefCell<Previewer>,
    /// Why adding a project fails; `None` adds it, and the overview lists it.
    pub add_refusal: RefCell<Option<CoreError>>,
    /// Adding writes the draft `.dailies.toml`, which isn't committed then.
    pub writes_file: Cell<bool>,
    /// The previews and adds the model asked for, as `preview <path> <choices>` and
    /// `add <path> <choices>`.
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
            writes_file: Cell::new(false),
            calls: RefCell::default(),
            events: async_channel::unbounded(),
        });
        core.set_projects(projects);
        core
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

    /// From now on the core says `needing_input` wait for the user.
    pub fn set_needing_input(&self, needing_input: Vec<NeedsInputView>) {
        self.overview.borrow_mut().needing_input = needing_input;
    }

    /// Sends `event` as the host would.
    pub fn send(&self, event: EventView) {
        self.events.0.try_send(event).expect("the model listens");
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

    fn subscribe(&self) -> async_channel::Receiver<EventView> {
        self.events.1.clone()
    }

    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()>>> {
        self.shutdowns.set(self.shutdowns.get() + 1);
        Box::pin(ready(()))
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
        outcomes: Vec::new(),
        pull_request: None,
    }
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

/// The core's refusal of a request, as an invalid one.
pub fn invalid(message: &str) -> CoreError {
    CoreError::Api(ApiError {
        kind: ErrorKind::Invalid,
        message: message.to_owned(),
    })
}
