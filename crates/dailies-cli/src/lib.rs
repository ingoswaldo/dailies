//! The `dailies` command line (architecture §4.12).
//!
//! `dailies serve` hosts the core in the foreground; every other command is a client of the
//! running host's control endpoint (ADR-0001).

mod commands;
mod output;

use std::path::PathBuf;

use clap::{Args, CommandFactory, Parser, Subcommand};
use dailies_core::api::{
    AgentEdit, KeepChoices, NewAgent, NewPullRequest, ProjectChoices, SessionChoices,
};
use dailies_core::host::DEFAULT_HTTP_PORT;
use dailies_core::view_models::{PromptArgumentView, ResumeArgumentView};

/// The parsed `dailies` command line.
#[derive(Debug, Parser)]
#[command(name = "dailies", version, about, long_about = None)]
pub struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the Dailies host in the foreground: the session proxy and the control endpoint
    /// every other command talks to. Ctrl-C, or closing the terminal, stops it and every
    /// session's processes; the next `dailies serve` starts again the sessions that were
    /// running, on the same ports and URLs.
    Serve {
        /// The port the session proxy serves HTTPS on, on 127.0.0.1, for this run: the port
        /// in every session URL while clean URLs are off. Without it, the session URL port
        /// setting (`dailies settings port`), 7443 unless changed.
        #[arg(long)]
        proxy_port: Option<u16>,
        /// The port on 127.0.0.1 whose plain HTTP redirects to the session proxy.
        #[arg(long, default_value_t = DEFAULT_HTTP_PORT)]
        http_port: u16,
    },
    /// Manage projects: the git repositories Dailies knows.
    #[command(subcommand)]
    Project(ProjectCommand),
    /// Inspect a project's config: its stack preset, .dailies.toml and .dailies.local.toml.
    #[command(subcommand)]
    Config(ConfigCommand),
    /// Manage sessions: worktree sessions, and single sessions in the main checkout.
    #[command(subcommand)]
    Session(SessionCommand),
    /// Manage agent definitions: how Dailies launches each coding agent.
    #[command(subcommand)]
    Agent(AgentCommand),
    /// Inspect and control a worktree session's environment: its processes, database, env
    /// values and setup. Stopping or starting it leaves the session's agent running.
    #[command(subcommand)]
    Env(EnvCommand),
    /// Review a session's changes: its uncommitted changes, or a worktree session's branch
    /// changes against its base branch, each file's diff, and staging, discarding and
    /// committing its uncommitted changes. A single session's changes are in the main
    /// checkout, on its current branch.
    #[command(subcommand)]
    Changes(ChangesCommand),
    /// Push a session's branch: a worktree session's branch, or the main checkout's current
    /// branch for a single session. It goes to the branch's upstream remote, else the only
    /// remote, else origin, and a branch without an upstream gets one. Dailies never forces
    /// and never fetches: a push the remote rejects prints git's own output.
    Push {
        /// The session, as <project>/<slug>.
        session: String,
    },
    /// Show a worktree session's pull request, or create one, in a project whose
    /// .dailies.toml sets landing = "pull-request". Dailies asks the code host of the
    /// branch's remote through gh (GitHub) or glab (GitLab), whichever is logged in to it;
    /// without either, it only pushes. A pull request the agent or you opened is shown too.
    /// --create, --title, --body or --draft create one against the session's base branch,
    /// pushing the branch first when it needs to.
    Pr(PullRequestArgs),
    /// Print the output of a session's processes, each line after its process's name. Dailies
    /// keeps the last 2,000 lines of each process while its session runs; its own notes about
    /// a process (it crashed, started again or stopped) start with [dailies].
    Logs {
        /// The session, as <project>/<slug>.
        session: String,
        /// Only this process's output, without its name before each line.
        process: Option<String>,
        /// Keep printing new lines as they are written, until interrupted.
        #[arg(long, short)]
        follow: bool,
    },
    /// Open a session's URL, or a project's main checkout URL, in the browser your settings
    /// choose (`dailies settings browser`). A single session has no session URL, so it opens
    /// its project's main checkout URL. With System default, that is `$BROWSER` when the
    /// Dailies host runs with it set, otherwise your default browser.
    Open {
        /// The session, as <project>/<slug>, or the project, as <project>.
        target: String,
    },
    /// Open a checkout in the editor your settings choose (`dailies settings editor`): a
    /// session's checkout, whatever its status, or a project's main checkout, which the
    /// editor only reads. With a path, open that file or folder inside it.
    Edit {
        /// The session, as <project>/<slug>, or the project, as <project>.
        target: String,
        /// A file or folder inside the checkout, relative to its top folder.
        path: Option<String>,
    },
    /// Show or change your settings, which apply to every project: the browser sessions
    /// open in, the editor checkouts open in, and the session URL port. Clean URLs are shown
    /// here but set up in the Dailies app.
    Settings {
        #[command(subcommand)]
        setting: Option<SettingsCommand>,
    },
    /// Trust the local certificate authority, so browsers accept session URLs. On macOS it
    /// becomes a trusted root in your login keychain, which asks for your password. On Linux
    /// it goes into your NSS databases, which Chrome, Chromium and Firefox read, with
    /// `certutil` from the NSS tools, and this prints the command that would trust it
    /// system-wide. Running it again changes nothing.
    Trust {
        /// Stop trusting it: delete it from your login keychain or your NSS databases.
        #[arg(long)]
        remove: bool,
    },
}

#[derive(Debug, Subcommand)]
enum SettingsCommand {
    /// List the browsers Dailies knows, with whether each is installed, or choose the one
    /// session URLs open in.
    Browser(ChooseApp),
    /// List the editors Dailies knows, with whether each is installed, or choose the one
    /// checkouts open in.
    Editor(ChooseApp),
    /// Show or change the session URL port: the port the proxy serves session URLs on, on
    /// 127.0.0.1, from the next time the Dailies host starts. 7443 unless changed.
    Port {
        /// The new port, from 1024 to 65535.
        port: Option<u16>,
    },
    /// Show or change the resolver port: the UDP port on 127.0.0.1 that answers macOS's
    /// *.localhost lookups while clean URLs are on (macOS 14 and 15). 7053 unless changed;
    /// it can change only while clean URLs are off.
    #[command(name = "resolver-port")]
    ResolverPort {
        /// The new port, from 1024 to 65535.
        port: Option<u16>,
    },
    /// Clean URLs drop the port from session URLs. They are set up, and turned off, in the
    /// Dailies app: Settings › Domains & HTTPS.
    #[command(name = "clean-urls")]
    CleanUrls {
        /// `on` or `off`: refused, as only the app can do the setup.
        state: Option<String>,
    },
}

// `dailies settings browser` and `… editor`; their help is the variants'.
#[derive(Debug, Args)]
struct ChooseApp {
    /// The key to choose, as the list shows it.
    #[arg(conflicts_with = "default")]
    key: Option<String>,
    /// Go back to the default: System default for the browser, First detected for the
    /// editor.
    #[arg(long)]
    default: bool,
}

#[derive(Debug, Subcommand)]
enum ProjectCommand {
    /// Add a git repository as a project, named after its folder unless --name says
    /// otherwise. With --stack or --default-mode, writes a .dailies.toml holding them into a
    /// repository that has none.
    Add {
        /// The top folder of the repository.
        path: PathBuf,
        /// The project's name: lowercase letters, digits and single dashes.
        #[arg(long)]
        name: Option<String>,
        /// The stack preset for the .dailies.toml Dailies writes.
        #[arg(long, value_parser = ["laravel", "none"])]
        stack: Option<String>,
        /// Whether new sessions are worktree or single sessions, for the .dailies.toml
        /// Dailies writes.
        #[arg(long, value_parser = ["worktree", "single"])]
        default_mode: Option<String>,
        /// Where your own setup serves the main checkout, such as `https://shop.test` or
        /// `http://localhost:3000`. Dailies only shows it.
        #[arg(long)]
        url: Option<String>,
    },
    /// Set or clear where your own setup serves a project's main checkout. Dailies only
    /// shows it; it never serves or changes the main checkout.
    Url {
        /// The project's name.
        project: String,
        /// An absolute http or https URL, such as `https://shop.test`.
        #[arg(required_unless_present = "clear")]
        url: Option<String>,
        /// Clear it instead.
        #[arg(long, conflicts_with = "url")]
        clear: bool,
    },
    /// List every project with its stack preset, main checkout, the main checkout's current
    /// branch and its URL.
    List,
    /// Remove a project from Dailies. Its folder stays on disk exactly as it is. Refused
    /// while the project has any session: keep, cut or end them first.
    Remove {
        /// The project's name.
        project: String,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    /// Print the effective config of a project's main checkout, with a comment after each
    /// value naming where it came from: the stack preset, .dailies.toml or
    /// .dailies.local.toml.
    Show {
        /// The project's name.
        project: String,
    },
}

// `dailies pr`'s arguments; its help is the Pr variant's.
#[derive(Debug, Args)]
struct PullRequestArgs {
    /// The session, as <project>/<slug>.
    session: String,
    /// Create the pull request, with the proposed title and body unless given.
    #[arg(long)]
    create: bool,
    /// The new pull request's title. By default, the only commit's subject, else the
    /// branch name.
    #[arg(long, value_name = "TEXT")]
    title: Option<String>,
    /// The new pull request's body. By default, the subject of each commit.
    #[arg(long, value_name = "TEXT")]
    body: Option<String>,
    /// Create it as a draft.
    #[arg(long)]
    draft: bool,
}

// `dailies session keep`'s arguments; its help is the Keep variant's.
#[derive(Debug, Args)]
struct KeepSession {
    /// The session, as <project>/<slug>.
    session: String,
    /// Only print the Keep check: where the merge runs, each precondition there, and the
    /// clean-up items. Changes nothing.
    #[arg(long, conflicts_with_all = ["strategy", "message", "commit_message", "leave", "yes"])]
    check: bool,
    /// How to merge: squash makes one commit, merge makes a merge commit that keeps the
    /// branch's commits, rebase replays them on the base branch.
    #[arg(long, value_name = "STRATEGY", value_parser = ["squash", "merge", "rebase"])]
    strategy: Option<String>,
    /// The squash commit's message. By default, a single commit's message, or the branch
    /// name followed by each commit's subject.
    #[arg(long, value_name = "TEXT")]
    message: Option<String>,
    /// The message to commit the session's uncommitted files with first. Needed when it
    /// has some.
    #[arg(long, value_name = "TEXT")]
    commit_message: Option<String>,
    /// Clean-up items to leave in place, no longer Dailies': database, worktree or branch.
    /// Leaving the worktree leaves the branch too.
    #[arg(
        long,
        value_name = "ITEM",
        num_args = 1..,
        value_parser = ["database", "worktree", "branch"]
    )]
    leave: Vec<String>,
    /// In a pull-request project whose code host Dailies can't ask (no gh or glab logged
    /// in, or the code host can't be reached): confirm the branch was merged there.
    #[arg(long)]
    merged: bool,
    /// Don't ask for confirmation, and clean up even when a `before_delete` hook fails.
    #[arg(long)]
    yes: bool,
}

// `dailies session create`'s arguments; its help is the Create variant's.
#[derive(Debug, Args)]
struct CreateSession {
    /// The project's name.
    project: String,
    /// The branch: a new one, an existing local one Dailies leaves when the session is
    /// cut, or a remote one Dailies makes a local tracking branch for. Not with
    /// --single.
    #[arg(required_unless_present = "single", conflicts_with = "single")]
    branch: Option<String>,
    /// The base branch, an existing local branch: where a new branch starts, and what
    /// the session merges into when kept. By default, the config's `base_branch`, or
    /// else the main checkout's branch.
    #[arg(long, value_name = "BRANCH", conflicts_with = "single")]
    base: Option<String>,
    /// The session's database mode, in place of the config's [database] mode.
    #[arg(
        long,
        value_name = "MODE",
        value_parser = ["shared", "clone", "empty"],
        conflicts_with = "single"
    )]
    database: Option<String>,
    /// Create a single session, named `<agent> on <branch>`. Needs --agent.
    #[arg(long, requires = "agent")]
    single: bool,
    /// The key of the session's agent (see `dailies agent list`). It must be detected: found
    /// on the PATH the Dailies host runs with, or in the folders agent installers use.
    #[arg(long, value_name = "KEY")]
    agent: Option<String>,
    /// The agent's first prompt, sent only on its first launch.
    #[arg(long, value_name = "TEXT", requires = "agent")]
    prompt: Option<String>,
    /// With --single: start another single session even while one is active in the
    /// same main checkout.
    #[arg(long, requires = "single")]
    anyway: bool,
    /// Run the branch's own .dailies.toml, though it differs from the main checkout's.
    /// Its commands run as you, so read it first.
    #[arg(long, conflicts_with = "single")]
    accept_config: bool,
}

#[derive(Debug, Subcommand)]
enum SessionCommand {
    /// Create a worktree session on a branch and start its processes, then its agent, if
    /// it has one. A new branch starts from the base branch; an existing local branch, or
    /// one exactly one remote has, works too, and nothing is fetched. With --single, create
    /// a single session instead: the agent works in the main checkout, on its current
    /// branch, and Dailies changes nothing there.
    Create(CreateSession),
    /// End a single session: stop its agent, and the session leaves Dailies. The main
    /// checkout stays exactly as the agent left it.
    End {
        /// The session, as <project>/<slug>.
        session: String,
    },
    /// Start or stop a session's agent.
    #[command(subcommand)]
    Agent(SessionAgentCommand),
    /// List every session.
    List,
    /// Show a session: its mode, status, URL, worktree, agent and agent state, and process
    /// ports.
    Show {
        /// The session, as <project>/<slug>.
        session: String,
    },
    /// Stop a session's processes, keeping its worktree, branch, session database, ports
    /// and URL. It stays stopped when `dailies serve` starts again.
    Stop {
        /// The session, as <project>/<slug>.
        session: String,
    },
    /// Start a stopped session again: run its `before_start` hooks, then its processes on
    /// the same ports.
    Start {
        /// The session, as <project>/<slug>.
        session: String,
    },
    /// Restart a session's processes on the same ports: one, or all of them.
    Restart {
        /// The session, as <project>/<slug>.
        session: String,
        /// Only this process.
        process: Option<String>,
    },
    /// Keep a worktree session: commit its uncommitted files, merge its branch into its
    /// base branch, then stop its processes and remove what Dailies created for it, but
    /// what --leave names; the session leaves Dailies. The merge runs in the main checkout
    /// when that has the base branch checked out, is clean and has no active single
    /// session, and without a checkout when nothing has the base branch checked out.
    /// Dailies never switches, stashes or resets the main checkout. On a conflict nothing
    /// changes. In a project whose .dailies.toml sets landing = "pull-request", Keep
    /// merges nothing: it goes ahead once the session's pull request is merged on the code
    /// host, and refuses while the session has uncommitted or unpushed work.
    Keep(KeepSession),
    /// Run a session's `before_delete` hooks, then stop its processes and remove its route,
    /// session database, worktree and branch, without merging. Only what Dailies created is
    /// removed.
    Cut {
        /// The session, as <project>/<slug>.
        session: String,
        /// Don't ask for confirmation, and cut even when a `before_delete` hook fails.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
enum EnvCommand {
    /// Show the environment: each process with its state, port and command, the session
    /// database, the env values Dailies wrote next to the main checkout's, and the setup
    /// steps with how long each took.
    Show {
        /// The session, as <project>/<slug>.
        session: String,
    },
    /// Stop one process, which stays down until it is started; or, without a process, the
    /// whole environment: its processes and session URL. The agent keeps running either
    /// way, and a stopped environment stays stopped when the host starts again.
    Stop {
        /// The session, as <project>/<slug>.
        session: String,
        /// Only this process.
        process: Option<String>,
    },
    /// Start one process that is down; or, without a process, the whole environment: its
    /// `before_start` hooks, its processes on the same ports, and its session URL. Never
    /// starts the agent.
    Start {
        /// The session, as <project>/<slug>.
        session: String,
        /// Only this process.
        process: Option<String>,
    },
    /// Restart one process, or every process, on the same ports, even one stopped by hand.
    Restart {
        /// The session, as <project>/<slug>.
        session: String,
        /// Only this process.
        process: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum ChangesCommand {
    /// List the changed files: each one's kind (M, A, D, R or U for untracked), staging
    /// state, path and lines added and removed, then the totals. With --branch, the branch
    /// changes and the commits on the branch.
    List {
        /// The session, as <project>/<slug>.
        session: String,
        /// The branch changes since the branch split from its base branch, uncommitted
        /// work included, instead of the uncommitted changes.
        #[arg(long)]
        branch: bool,
    },
    /// Print one changed file's diff.
    Diff {
        /// The session, as <project>/<slug>.
        session: String,
        /// The file, as `changes list` shows it.
        file: String,
        /// Its diff in the branch changes instead of the uncommitted changes.
        #[arg(long)]
        branch: bool,
    },
    /// Stage changed files, or all of them.
    Stage {
        /// The session, as <project>/<slug>.
        session: String,
        /// The files, as `changes list` shows them.
        #[arg(required_unless_present = "all", conflicts_with = "all")]
        files: Vec<String>,
        /// Every changed file.
        #[arg(long)]
        all: bool,
    },
    /// Unstage changed files, or all of them, leaving the files as they are.
    Unstage {
        /// The session, as <project>/<slug>.
        session: String,
        /// The files, as `changes list` shows them.
        #[arg(required_unless_present = "all", conflicts_with = "all")]
        files: Vec<String>,
        /// Every changed file.
        #[arg(long)]
        all: bool,
    },
    /// Return changed files to their last commit, which can't be undone: an untracked or
    /// new file is deleted, a rename goes back to its old path.
    Discard {
        /// The session, as <project>/<slug>.
        session: String,
        /// The files, as `changes list` shows them.
        #[arg(required = true)]
        files: Vec<String>,
        /// Don't ask for confirmation.
        #[arg(long)]
        yes: bool,
    },
    /// Commit the staged changes on the session's branch, running the repository's git
    /// hooks, as your git identity.
    Commit {
        /// The session, as <project>/<slug>.
        session: String,
        /// The commit message.
        #[arg(long, short)]
        message: String,
    },
}

#[derive(Debug, Subcommand)]
enum SessionAgentCommand {
    /// Start the session's agent with its agent definition as it is now. Once it has
    /// launched before, it gets no first prompt and resumes its conversation, when its
    /// agent definition says how. A session whose setup failed starts it anyway.
    Start {
        /// The session, as <project>/<slug>.
        session: String,
        /// Start a new conversation instead of resuming, and resume that one from now on.
        #[arg(long)]
        new: bool,
    },
    /// Stop the session's agent, leaving its environment running.
    Stop {
        /// The session, as <project>/<slug>.
        session: String,
    },
    /// Ask the session's running agent to rebase its branch onto the base branch and
    /// resolve the files merging it conflicts in, as Keep offers after a conflict.
    Rebase {
        /// The session, as <project>/<slug>.
        session: String,
    },
}

#[derive(Debug, Subcommand)]
enum AgentCommand {
    /// List every agent, built in first, with where its command was found on the PATH the
    /// Dailies host runs with. Each list looks again, so run it again after installing one.
    List,
    /// Add a custom agent. Its key is its name slugged, and never changes. The command
    /// needn't be installed yet.
    Add {
        /// The agent's name, unique ignoring case.
        name: String,
        #[command(flatten)]
        prompt: PromptOption,
        #[command(flatten)]
        resume: ResumeOption,
        /// The program, a name on PATH or an absolute path, then its arguments.
        #[arg(last = true, required = true, value_name = "COMMAND")]
        launch: Vec<String>,
    },
    /// Change a custom agent; what isn't given stays as it is. Built-in agents can't be
    /// changed: add a custom agent to run one differently.
    Edit {
        /// The agent's key.
        key: String,
        /// A new name.
        #[arg(long)]
        name: Option<String>,
        #[command(flatten)]
        prompt: PromptOption,
        /// The agent takes no first prompt.
        #[arg(long, group = "prompt_argument")]
        no_prompt: bool,
        #[command(flatten)]
        resume: ResumeOption,
        /// The agent can't resume its conversation, so it starts fresh every time.
        #[arg(long, conflicts_with_all = ["resume_args", "resume_start_flag"])]
        no_resume: bool,
        /// A new program, a name on PATH or an absolute path, then its arguments.
        #[arg(last = true, value_name = "COMMAND")]
        launch: Vec<String>,
    },
    /// Remove a custom agent. Agents already running keep running.
    Remove {
        /// The agent's key.
        key: String,
    },
}

/// How an agent takes its first prompt. Without either option, it takes none.
#[derive(Debug, clap::Args)]
struct PromptOption {
    /// The first prompt goes last, after the agent's arguments.
    #[arg(long, group = "prompt_argument")]
    prompt_positional: bool,
    /// The first prompt goes after this flag, such as --message.
    #[arg(
        long,
        group = "prompt_argument",
        value_name = "FLAG",
        allow_hyphen_values = true
    )]
    prompt_flag: Option<String>,
}

impl PromptOption {
    /// The prompt argument these options give, if any.
    fn given(self) -> Option<PromptArgumentView> {
        match (self.prompt_positional, self.prompt_flag) {
            (_, Some(flag)) => Some(PromptArgumentView::Flag { flag }),
            (true, None) => Some(PromptArgumentView::Positional),
            (false, None) => None,
        }
    }
}

/// How an agent resumes its conversation (AG-7). Without any option, it can't, and starts
/// fresh every time.
#[derive(Debug, clap::Args)]
struct ResumeOption {
    /// An argument that resumes the latest conversation in the checkout, such as
    /// --continue. Repeat it for each argument.
    #[arg(
        long = "resume-arg",
        id = "resume_args",
        value_name = "ARG",
        allow_hyphen_values = true,
        conflicts_with = "resume_start_flag"
    )]
    args: Vec<String>,
    /// The flag that starts a conversation with the id Dailies picks, such as
    /// --session-id. Needs --resume-flag.
    #[arg(
        long = "resume-start-flag",
        id = "resume_start_flag",
        value_name = "FLAG",
        allow_hyphen_values = true,
        requires = "resume_flag"
    )]
    start_flag: Option<String>,
    /// The flag that resumes a conversation by its id, such as --resume. Needs
    /// --resume-start-flag.
    #[arg(
        long = "resume-flag",
        id = "resume_flag",
        value_name = "FLAG",
        allow_hyphen_values = true,
        requires = "resume_start_flag"
    )]
    flag: Option<String>,
}

impl ResumeOption {
    /// The resume argument these options give, if any.
    fn given(self) -> Option<ResumeArgumentView> {
        match (self.start_flag, self.flag) {
            (Some(start_flag), Some(resume_flag)) => Some(ResumeArgumentView::Exact {
                start_flag,
                resume_flag,
            }),
            _ if !self.args.is_empty() => Some(ResumeArgumentView::Latest {
                arguments: self.args,
            }),
            _ => None,
        }
    }
}

/// Runs the command `cli` asks for.
pub fn run(cli: Cli) -> anyhow::Result<()> {
    let Some(command) = cli.command else {
        Cli::command().print_help()?;
        return Ok(());
    };
    match command {
        Command::Serve {
            proxy_port,
            http_port,
        } => commands::serve::run(proxy_port, http_port),
        Command::Project(ProjectCommand::Add {
            path,
            name,
            stack,
            default_mode,
            url,
        }) => commands::project::add(
            &path,
            ProjectChoices {
                name,
                stack: stack.filter(|stack| stack != "none"),
                default_mode,
                url,
            },
        ),
        Command::Project(ProjectCommand::Url { project, url, .. }) => {
            commands::project::url(&project, url.as_deref())
        }
        Command::Project(ProjectCommand::List) => commands::project::list(),
        Command::Project(ProjectCommand::Remove { project }) => commands::project::remove(&project),
        Command::Config(ConfigCommand::Show { project }) => commands::config::show(&project),
        Command::Session(SessionCommand::Create(create)) => create_session(create),
        Command::Session(SessionCommand::End { session }) => commands::session::end(&session),
        Command::Session(SessionCommand::Agent(SessionAgentCommand::Start { session, new })) => {
            commands::session::start_agent(&session, new)
        }
        Command::Session(SessionCommand::Agent(SessionAgentCommand::Stop { session })) => {
            commands::session::stop_agent(&session)
        }
        Command::Session(SessionCommand::Agent(SessionAgentCommand::Rebase { session })) => {
            commands::session::rebase_agent(&session)
        }
        Command::Session(SessionCommand::Keep(keep)) => keep_session(keep),
        Command::Session(SessionCommand::List) => commands::session::list(),
        Command::Session(SessionCommand::Show { session }) => commands::session::show(&session),
        Command::Session(SessionCommand::Stop { session }) => commands::session::stop(&session),
        Command::Session(SessionCommand::Start { session }) => commands::session::start(&session),
        Command::Session(SessionCommand::Restart { session, process }) => {
            commands::session::restart(&session, process.as_deref())
        }
        Command::Env(command) => env(command),
        Command::Changes(command) => changes(command),
        Command::Push { session } => commands::changes::push(&session),
        Command::Pr(args) => pull_request(args),
        Command::Agent(command) => agent(command),
        Command::Logs {
            session,
            process,
            follow,
        } => commands::logs::run(&session, process.as_deref(), follow),
        Command::Session(SessionCommand::Cut { session, yes }) => {
            commands::session::cut(&session, yes)
        }
        Command::Open { target } => commands::open::run(&target),
        Command::Edit { target, path } => commands::edit::run(&target, path.as_deref()),
        Command::Settings { setting } => settings(setting),
        Command::Trust { remove } => commands::trust::run(remove),
    }
}

/// `dailies session keep …`.
fn keep_session(keep: KeepSession) -> anyhow::Result<()> {
    if keep.check {
        return commands::session::keep_check(&keep.session);
    }
    let choices = KeepChoices {
        strategy: keep.strategy,
        message: keep.message,
        commit_message: keep.commit_message,
        leave: keep.leave,
        merged_confirmed: keep.merged,
        ..KeepChoices::default()
    };
    commands::session::keep(&keep.session, choices, keep.yes)
}

/// `dailies pr …`.
fn pull_request(args: PullRequestArgs) -> anyhow::Result<()> {
    if !(args.create || args.draft || args.title.is_some() || args.body.is_some()) {
        return commands::pull_request::show(&args.session);
    }
    let new = NewPullRequest {
        title: args.title,
        body: args.body,
        draft: args.draft,
    };
    commands::pull_request::create(&args.session, &new)
}

/// `dailies settings …`.
fn settings(setting: Option<SettingsCommand>) -> anyhow::Result<()> {
    match setting {
        None => commands::settings::show(),
        Some(SettingsCommand::Browser(choice)) => {
            commands::settings::browser(choice.key.as_deref(), choice.default)
        }
        Some(SettingsCommand::Editor(choice)) => {
            commands::settings::editor(choice.key.as_deref(), choice.default)
        }
        Some(SettingsCommand::Port { port }) => commands::settings::port(port),
        Some(SettingsCommand::ResolverPort { port }) => commands::settings::resolver_port(port),
        Some(SettingsCommand::CleanUrls { state }) => {
            commands::settings::clean_urls(state.as_deref())
        }
    }
}

/// `dailies agent …`.
fn agent(command: AgentCommand) -> anyhow::Result<()> {
    match command {
        AgentCommand::List => commands::agent::list(),
        AgentCommand::Add {
            name,
            prompt,
            resume,
            launch,
        } => commands::agent::add(
            NewAgent {
                name,
                command: String::new(),
                arguments: Vec::new(),
                prompt: prompt.given().unwrap_or(PromptArgumentView::None),
                resume: resume.given().unwrap_or_default(),
            },
            launch,
        ),
        AgentCommand::Edit {
            key,
            name,
            prompt,
            no_prompt,
            resume,
            no_resume,
            launch,
        } => commands::agent::edit(
            &key,
            AgentEdit {
                name,
                prompt: prompt
                    .given()
                    .or(no_prompt.then_some(PromptArgumentView::None)),
                resume: resume
                    .given()
                    .or(no_resume.then_some(ResumeArgumentView::None)),
                ..AgentEdit::default()
            },
            launch,
        ),
        AgentCommand::Remove { key } => commands::agent::remove(&key),
    }
}

/// `dailies env …`.
fn env(command: EnvCommand) -> anyhow::Result<()> {
    match command {
        EnvCommand::Show { session } => commands::env::show(&session),
        EnvCommand::Stop { session, process } => commands::env::stop(&session, process.as_deref()),
        EnvCommand::Start { session, process } => {
            commands::env::start(&session, process.as_deref())
        }
        EnvCommand::Restart { session, process } => {
            commands::env::restart(&session, process.as_deref())
        }
    }
}

/// `dailies changes …`.
fn changes(command: ChangesCommand) -> anyhow::Result<()> {
    match command {
        ChangesCommand::List { session, branch } => commands::changes::list(&session, branch),
        ChangesCommand::Diff {
            session,
            file,
            branch,
        } => commands::changes::diff(&session, &file, branch),
        ChangesCommand::Stage {
            session,
            files,
            all,
        } => commands::changes::stage(&session, &files, all),
        ChangesCommand::Unstage {
            session,
            files,
            all,
        } => commands::changes::unstage(&session, &files, all),
        ChangesCommand::Discard {
            session,
            files,
            yes,
        } => commands::changes::discard(&session, &files, yes),
        ChangesCommand::Commit { session, message } => {
            commands::changes::commit(&session, &message)
        }
    }
}

/// `dailies session create`: a worktree session, or with `--single` a single one.
fn create_session(create: CreateSession) -> anyhow::Result<()> {
    let CreateSession {
        project,
        branch,
        base,
        database,
        single,
        agent,
        prompt,
        anyway,
        accept_config,
    } = create;
    match (single, branch, agent) {
        (true, _, Some(agent)) => {
            commands::session::create_single(&project, &agent, prompt.as_deref(), anyway)
        }
        (_, Some(branch), agent) => commands::session::create(
            &project,
            &branch,
            &SessionChoices {
                agent,
                first_prompt: prompt,
                base_branch: base,
                database,
                accepts_branch_config: accept_config,
            },
        ),
        // clap already requires --agent with --single, and a branch without it.
        (_, None, _) => Err(anyhow::anyhow!("give a branch, or --single with --agent")),
    }
}
