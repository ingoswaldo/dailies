//! Create a worktree session (SE-2, architecture §7): branch → worktree → copied files →
//! dependencies → session database → certificate → env file → `[database] after` →
//! processes → route. Each step that creates something records it as owned
//! before the next step runs (principle 10), so a setup that fails halfway can still be cut
//! cleanly.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dailies_domain::checkout_path::CheckoutPath;
use dailies_domain::config::merge::{DatabaseConfig, EnvConfig, Origin, ProcessesConfig, Sourced};
use dailies_domain::config::placeholders::{MissingValue, Placeholder, Template};
use dailies_domain::config::schema::DependencyPair;
use dailies_domain::database::{Connection, DatabaseMode, DbRef, Login, Mysql, Server};
use dailies_domain::env_file::EnvKey;
use dailies_domain::environment::{
    PortVariableClash, ProcessName, ProcessSourceKind, ProcessSpec, dailies_variables,
    merge_processes, own_port_variables,
};
use dailies_domain::naming::{ProjectName, SessionDatabaseName, SessionRef, SessionSlug};
use dailies_domain::session::{OwnedResource, ResourceKind, SessionId, SetupState};
use dailies_domain::session_url::SessionHost;
use tokio::net::TcpStream;
use tracing::{debug, info, warn};

use crate::api::{ApiError, Chain, ErrorKind};
use crate::app::Core;
use crate::config::{self, ConfigError};
use crate::db::{self, MysqlAdmin, MysqlError, SqliteError};
use crate::env::{
    self, CopyError, CopyList, DepsError, DotenvError, Replaced, Reuse, SkipReason, Skipped,
};
use crate::git::{self, GitError};
use crate::procs::{self, CommandError, Listed, Process, ProcessGroup, SourceError, allocate_port};
use crate::proxy::ca::{CaError, TlsFiles};
use crate::store::{NewSession, SessionRecord, SessionRow, StoreError};
use crate::workflows::database::{self, ReadConnectionError};

/// The process the session URL routes to when the config's `[proxy] process` names none
/// (EN-5).
fn default_routed_process() -> ProcessName {
    "web".parse().expect("`web` is a valid process name")
}

/// How long the routed process gets to start accepting connections.
const START_TIMEOUT: Duration = Duration::from_secs(30);

/// Output lines shown when a process exits during setup.
const OUTPUT_SHOWN: usize = 10;

pub(crate) async fn run(
    core: &Core,
    name: &ProjectName,
    branch: &str,
) -> Result<SessionRecord, ApiError> {
    let _workflow = core.begin_workflow().await?;

    let project = {
        let lookup = name.clone();
        core.store
            .run(move |store| store.project_by_name(&lookup))
            .await?
            .ok_or_else(|| ApiError::not_found(format!("there is no project {name}")))?
    };
    let repo = &project.path;
    if !git::is_valid_branch_name(repo, branch)
        .await
        .map_err(|error| git_failed(&error))?
    {
        return Err(ApiError::invalid(format!(
            "`{branch}` is not a valid branch name"
        )));
    }
    if git::branch_exists(repo, branch)
        .await
        .map_err(|error| git_failed(&error))?
    {
        return Err(ApiError::conflict(format!(
            "the branch {branch} already exists in {name}; Dailies starts sessions on new \
             branches only, so it created and adopted nothing"
        )));
    }
    let base = git::current_branch(repo)
        .await
        .map_err(|error| git_failed(&error))?
        .ok_or_else(|| {
            ApiError::invalid(format!(
                "the main checkout of {name} is not on a branch, so there is no base branch"
            ))
        })?;

    let slug = free_slug(core, &project.name, project.id, branch).await?;
    let worktree = core.home.worktree(&project.name, &slug);
    let session = {
        let (project, slug, branch, base, worktree) = (
            project.clone(),
            slug.clone(),
            branch.to_owned(),
            base.clone(),
            worktree.clone(),
        );
        core.store
            .run(move |store| {
                store.insert_session(&NewSession {
                    project: &project,
                    slug: &slug,
                    branch: &branch,
                    base_branch: &base,
                    worktree: &worktree,
                })
            })
            .await?
    };

    let reference = SessionRef {
        project: name.clone(),
        slug,
    };
    match set_up(core, &session, &reference).await {
        Ok(processes) => {
            core.environments().insert(session.id, processes);
            set_setup(core, session.id, SetupState::Ready, None).await?;
            info!(session = %reference, "created a worktree session");
        }
        Err(failure) => {
            let message = Chain(&failure).to_string();
            warn!(session = %reference, error = %message, "setting up a worktree session failed");
            set_setup(core, session.id, SetupState::Failed, Some(message.clone())).await?;
            return Err(ApiError::new(
                ErrorKind::Failed,
                format!(
                    "setting up {reference} failed: {message}; cutting the session removes \
                     what was created"
                ),
            ));
        }
    }
    core.store
        .run(move |store| store.session_record(&reference))
        .await?
        .ok_or_else(|| {
            ApiError::new(
                ErrorKind::Failed,
                "the new session is missing from the store",
            )
        })
}

/// The steps after the session is in the store. Stops at the first failure, leaving what
/// it created recorded as owned and no process running.
async fn set_up(
    core: &Core,
    session: &SessionRow,
    reference: &SessionRef,
) -> Result<ProcessGroup, SetupError> {
    let repo = &session.project.path;
    git::create_branch(repo, &session.branch, &session.base_branch)
        .await
        .map_err(SetupError::Branch)?;
    record_owned(
        core,
        session.id,
        ResourceKind::Branch,
        session.branch.clone(),
    )
    .await?;

    if let Some(parent) = session.worktree.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|source| SetupError::Folder {
                path: parent.to_owned(),
                source,
            })?;
    }
    git::add_worktree(repo, &session.worktree, &session.branch)
        .await
        .map_err(SetupError::Worktree)?;
    record_owned(
        core,
        session.id,
        ResourceKind::Worktree,
        path_name(&session.worktree),
    )
    .await?;

    let config = config::load(&session.worktree, repo).await?;
    let skipped = env::bring_in(repo, &session.worktree, CopyList::from(config.copy)).await?;
    warn_skipped(reference, &skipped);
    let pairs = config.install.map(|pairs| pairs.value).unwrap_or_default();
    bring_in_dependencies(core, session, reference, &pairs).await?;
    let EnvConfig {
        file: env_file,
        set: env_values,
    } = config.env;
    let env_file = env_file.map_or_else(env::default_env_file, |file| file.value);
    let database = set_up_database(
        core,
        session,
        reference,
        &config.database,
        &env_file,
        &env_values,
    )
    .await?;

    let host = SessionHost::new(&session.project.name, &session.slug);
    let env = EnvFile {
        file: env_file,
        set: env_values,
        database: database.as_ref(),
    };
    let specs = list_processes(core, session, reference, config.processes, &env, &host).await?;
    let routed = config
        .proxy
        .process
        .map_or_else(default_routed_process, |process| process.value);
    let ports = allocate_ports(core, session, &specs).await?;
    let tls = if specs.iter().any(|spec| spec.name == routed) {
        Some(prepare_route(core, session.id, &host).await?)
    } else {
        None
    };
    let values = SessionValues {
        session,
        host: &host,
        proxy_port: core.proxy_port,
        ports: &ports,
        tls: tls.as_ref(),
        database: database.as_ref().map(|setup| setup.database.value()),
    };
    rewrite_env_file(reference, &env, &values, Pass::Full).await?;
    if let Some(after) = &config.database.after {
        run_after(core, reference, &after.value, database.as_ref(), &values).await?;
    }
    let processes = start_processes(core, reference, &specs, &routed, &values).await?;
    // The routed process is among the processes exactly when the route was prepared.
    let live = match processes.get(routed.as_str()) {
        Some(process) => go_live(core, &host, process).await,
        None => Ok(()),
    };
    match live {
        Ok(()) => Ok(processes),
        Err(failure) => {
            processes.stop().await;
            Err(failure)
        }
    }
}

/// The session's env file and what setup sets in it.
struct EnvFile<'a> {
    file: CheckoutPath,
    /// `[env.set]`.
    set: BTreeMap<EnvKey, Sourced<Template>>,
    database: Option<&'a DatabaseSetup>,
}

/// Which of the env file's values a rewrite sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pass {
    /// Before the processes are listed: every value but those that name a process's port
    /// or the session's certificate, which don't exist yet.
    BeforeProcesses,
    /// Every value.
    Full,
}

/// The environment's processes (EN-5, ADR-0006): those the process source lists, or the
/// stack preset's fallback when the checkout doesn't have the source, with the
/// `[processes]` entries laid over them. The source lists them from the worktree once its
/// env file names the session, as an app may choose its processes from its env (one served
/// by Valet may leave out `server` when `APP_URL` is a `.test` domain).
async fn list_processes(
    core: &Core,
    session: &SessionRow,
    reference: &SessionRef,
    config: ProcessesConfig,
    env: &EnvFile<'_>,
    host: &SessionHost,
) -> Result<Vec<ProcessSpec>, SetupError> {
    let ProcessesConfig {
        from,
        entries,
        fallback,
    } = config;
    let entries = entries
        .into_iter()
        .map(|(name, command)| (name, command.value))
        .collect();
    let Some(source) = from else {
        return Ok(merge_processes(Vec::new(), entries));
    };
    let kind = source.value;
    let values = SessionValues {
        session,
        host,
        proxy_port: core.proxy_port,
        ports: &BTreeMap::new(),
        tls: None,
        database: env.database.map(|setup| setup.database.value()),
    };
    rewrite_env_file(reference, env, &values, Pass::BeforeProcesses).await?;
    let listed = tokio::select! {
        listed = procs::list(kind, &session.worktree) => {
            listed.map_err(|error| SetupError::ListProcesses { kind, source: error })?
        }
        () = core.stopped() => return Err(SetupError::HostStopping),
    };
    let listed = match listed {
        Listed::Processes(listed) => {
            info!(session = %reference, source = kind.as_str(), count = listed.len(), "listed the processes");
            listed
        }
        Listed::Missing if fallback.is_empty() => {
            return Err(SetupError::NoProcessSource {
                kind,
                origin: source.origin,
            });
        }
        Listed::Missing => {
            info!(
                session = %reference,
                source = kind.as_str(),
                "the checkout doesn't have the process source; running the stack preset's \
                 fallback processes"
            );
            fallback
        }
    };
    Ok(merge_processes(listed, entries))
}

/// Logs each `[copy]` entry the copy step left out.
fn warn_skipped(reference: &SessionRef, skipped: &[Skipped]) {
    for Skipped { path, reason } in skipped {
        match reason {
            SkipReason::Missing => warn!(
                session = %reference,
                %path,
                "left out a [copy] path the main checkout doesn't have"
            ),
            SkipReason::Exists => warn!(
                session = %reference,
                %path,
                "left a [copy] path as the worktree has it, instead of replacing it"
            ),
        }
    }
}

/// Gives the worktree the folder of each dependency pair (EN-2), in the order the config
/// lists them: cloned from the main checkout when it can be, made by the pair's install
/// command otherwise.
async fn bring_in_dependencies(
    core: &Core,
    session: &SessionRow,
    reference: &SessionRef,
    pairs: &[DependencyPair],
) -> Result<(), SetupError> {
    for pair in pairs {
        match env::reuse(&session.project.path, &session.worktree, pair).await? {
            Reuse::Cloned => info!(
                session = %reference,
                dir = %pair.dir,
                "cloned a dependency folder from the main checkout"
            ),
            Reuse::Install(reason) => {
                info!(
                    session = %reference,
                    dir = %pair.dir,
                    reason = %reason,
                    "installing a dependency folder with its install command"
                );
                install(core, session, reference, pair).await?;
                info!(session = %reference, dir = %pair.dir, "installed a dependency folder");
            }
            Reuse::LeftOut(reason) => warn!(
                session = %reference,
                dir = %pair.dir,
                lockfile = %pair.lockfile,
                reason = %reason,
                "left out a dependency pair"
            ),
        }
    }
    Ok(())
}

/// Runs `pair`'s install command in the worktree, its output going to the setup log, the
/// host's log for now. It runs before the session has ports or a database, so no
/// placeholder has a value in it yet.
async fn install(
    core: &Core,
    session: &SessionRow,
    reference: &SessionRef,
    pair: &DependencyPair,
) -> Result<(), SetupError> {
    let command = pair
        .command
        .render(|_| None)
        .map_err(|source| SetupError::InstallCommand {
            dir: pair.dir.clone(),
            source,
        })?;
    let (logged_session, logged_dir) = (reference.clone(), pair.dir.clone());
    let output = move |line: &str| {
        info!(session = %logged_session, dir = %logged_dir, line, "install output");
    };
    run_in_worktree(core, session, &command, output, |source| {
        SetupError::Install {
            dir: pair.dir.clone(),
            source,
        }
    })
    .await
}

/// The database the session's env file names once setup has rewritten it.
enum Database {
    /// The session database, which setup made.
    Session(String),
    /// The main checkout's own database, which a `shared` session uses.
    Shared(String),
}

impl Database {
    /// What `{{database}}` stands for: a SQLite file's absolute path, or a database's name
    /// on its server.
    fn value(&self) -> &str {
        match self {
            Self::Session(value) | Self::Shared(value) => value,
        }
    }
}

/// What the session's env file needs for its database.
struct DatabaseSetup {
    database: Database,
    /// Values set in the env file besides `[env.set]`'s, which can override them: the
    /// server's address, when the env file names a Sail container the host can't reach by
    /// name.
    env_values: BTreeMap<EnvKey, String>,
}

/// How a session database starts: a clone of the main checkout's, or empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    CloneOfMain,
    Empty,
}

/// Gives the session its database (EN-3) as `[database] mode` says, from the connection
/// the worktree's copied env file names: a clone of the main checkout's, an empty one, or
/// the main checkout's own. Nothing when no mode is set.
async fn set_up_database(
    core: &Core,
    session: &SessionRow,
    reference: &SessionRef,
    config: &DatabaseConfig,
    env_file: &CheckoutPath,
    env_values: &BTreeMap<EnvKey, Sourced<Template>>,
) -> Result<Option<DatabaseSetup>, SetupError> {
    let Some(mode) = &config.mode else {
        return Ok(None);
    };
    let (connection, env) =
        database::read_connection(config, &session.worktree, env_file, &session.project.path)
            .await?;
    let start = match mode.value {
        DatabaseMode::Shared => return Ok(Some(share_main(session, reference, connection))),
        DatabaseMode::Clone => Start::CloneOfMain,
        DatabaseMode::Empty => Start::Empty,
    };
    // Otherwise the env file keeps naming the main checkout's database, and `after` would
    // migrate it (NF-6).
    let named = env_values.values().any(|template| {
        template
            .value
            .placeholders()
            .any(|placeholder| *placeholder == Placeholder::Database)
    });
    if !named {
        return Err(SetupError::DatabaseUnnamed {
            file: env_file.clone(),
        });
    }
    let setup = match connection {
        Connection::Sqlite(file) => DatabaseSetup {
            database: set_up_sqlite(core, session, reference, start, &file).await?,
            env_values: BTreeMap::new(),
        },
        Connection::Mysql(mysql) => {
            let admin = database::admin(&config.admin, &env, &mysql.app);
            DatabaseSetup {
                database: set_up_mysql(core, session, reference, start, &mysql, &admin).await?,
                env_values: mysql.env_values,
            }
        }
    };
    Ok(Some(setup))
}

/// The main checkout's own database, for a `shared` session: its SQLite file's absolute
/// path, or its MySQL database's name.
fn share_main(
    session: &SessionRow,
    reference: &SessionRef,
    connection: Connection,
) -> DatabaseSetup {
    let (main, env_values) = match connection {
        Connection::Sqlite(file) => (
            path_name(&session.project.path.join(file.as_path())),
            BTreeMap::new(),
        ),
        Connection::Mysql(mysql) => (mysql.database, mysql.env_values),
    };
    warn!(
        session = %reference,
        database = %main,
        "the session shares the main checkout's database, so its migrations change the main \
         checkout's data; [database] after doesn't run"
    );
    DatabaseSetup {
        database: Database::Shared(main),
        env_values,
    }
}

/// A SQLite session database: the file at `file` in the worktree, as the main checkout has
/// it at `file`.
async fn set_up_sqlite(
    core: &Core,
    session: &SessionRow,
    reference: &SessionRef,
    start: Start,
    file: &CheckoutPath,
) -> Result<Database, SetupError> {
    let session_file = db::create_sqlite(&session.worktree, file).await?;
    record_owned(
        core,
        session.id,
        ResourceKind::Database,
        path_name(&session_file),
    )
    .await?;
    match start {
        Start::CloneOfMain => {
            let main_file = session.project.path.join(file.as_path());
            db::clone_sqlite(&main_file, &session_file, file).await?;
            info!(session = %reference, %file, "cloned the main checkout's SQLite database");
        }
        Start::Empty => info!(session = %reference, %file, "made an empty SQLite database"),
    }
    Ok(Database::Session(path_name(&session_file)))
}

/// A MySQL session database (ADR-0007): `<project>_<slug>` on the server of the main
/// checkout's database, made with the `admin` login.
async fn set_up_mysql(
    core: &Core,
    session: &SessionRow,
    reference: &SessionRef,
    start: Start,
    mysql: &Mysql,
    admin: &Login,
) -> Result<Database, SetupError> {
    let name = SessionDatabaseName::new(&session.project.name, &session.slug);
    let mut server = MysqlAdmin::connect(&session.project.name, &mysql.server, admin).await?;
    let outcome = make_mysql(core, session, start, mysql, admin, &name, &mut server).await;
    server.close().await;
    outcome?;
    match start {
        Start::CloneOfMain => info!(
            session = %reference,
            database = %name,
            server = %mysql.server,
            "cloned the main checkout's MySQL database"
        ),
        Start::Empty => info!(
            session = %reference,
            database = %name,
            server = %mysql.server,
            "made an empty MySQL database"
        ),
    }
    Ok(Database::Session(name.to_string()))
}

/// Creates the database `name` with the main checkout's character set and collation,
/// records it as owned, gives the app user access to it, and for a clone copies the main
/// checkout's database into it.
async fn make_mysql(
    core: &Core,
    session: &SessionRow,
    start: Start,
    mysql: &Mysql,
    admin: &Login,
    name: &SessionDatabaseName,
    server: &mut MysqlAdmin,
) -> Result<(), SetupError> {
    let charset = server.charset(&mysql.database).await?;
    if start == Start::CloneOfMain && charset.is_none() {
        return Err(SetupError::NoMainMysqlDatabase {
            name: mysql.database.clone(),
            server: mysql.server.clone(),
        });
    }
    server.create(name.as_str(), charset.as_ref()).await?;
    // Recorded once made, not before like a route: had the server already had a database
    // by this name, it isn't Dailies' to drop.
    let owned = DbRef::Mysql {
        server: mysql.server.clone(),
        name: name.to_string(),
    };
    record_owned(core, session.id, ResourceKind::Database, owned.to_string()).await?;
    if mysql.app.user != admin.user {
        server.grant(name.as_str(), &mysql.app.user).await?;
    }
    if start == Start::CloneOfMain {
        tokio::select! {
            copied = server.copy_database(&mysql.database, name.as_str()) => copied?,
            () = core.stopped() => return Err(SetupError::HostStopping),
        }
    }
    Ok(())
}

/// Runs `[database] after`, such as `php artisan migrate --force`, in the worktree once its
/// env file names the session database, so the command works on that database. Only for a
/// session database: not without one, nor against the main checkout's that a shared session
/// uses.
async fn run_after(
    core: &Core,
    reference: &SessionRef,
    after: &Template,
    database: Option<&DatabaseSetup>,
    values: &SessionValues<'_>,
) -> Result<(), SetupError> {
    match database.map(|setup| &setup.database) {
        Some(Database::Session(_)) => {}
        // Its warning already said why after doesn't run.
        Some(Database::Shared(_)) => return Ok(()),
        None => {
            warn!(
                session = %reference,
                "[database] after is set but [database] mode isn't, so it doesn't run"
            );
            return Ok(());
        }
    }
    let session = values.session;
    let command = after
        .render(|placeholder| values.command_value(placeholder))
        .map_err(SetupError::AfterCommand)?;
    let logged_session = reference.clone();
    let output = move |line: &str| {
        info!(session = %logged_session, line, "[database] after output");
    };
    run_in_worktree(core, session, &command, output, SetupError::After).await?;
    info!(session = %reference, "ran [database] after");
    Ok(())
}

/// Runs `command` in the session's worktree to its end, unless the host starts to stop
/// first. `failed` says why setup failed when the command does.
async fn run_in_worktree(
    core: &Core,
    session: &SessionRow,
    command: &str,
    output: impl Fn(&str) + Send + Sync + 'static,
    failed: impl FnOnce(CommandError) -> SetupError,
) -> Result<(), SetupError> {
    tokio::select! {
        ran = procs::run_to_end(command, &session.worktree, OUTPUT_SHOWN, output) => {
            ran.map_err(failed)
        }
        () = core.stopped() => Err(SetupError::HostStopping),
    }
}

/// What a session's placeholders stand for, once its ports are allocated and its route
/// prepared.
struct SessionValues<'a> {
    session: &'a SessionRow,
    host: &'a SessionHost,
    proxy_port: u16,
    ports: &'a BTreeMap<ProcessName, u16>,
    /// The session host's certificate, when the session has a route.
    tls: Option<&'a TlsFiles>,
    /// What `{{database}}` stands for, when the session has a database.
    database: Option<&'a str>,
}

impl SessionValues<'_> {
    /// The value of `placeholder` in the env file. `{{database}}` has none when the session
    /// has no database, and `{{database_url}}` none yet, as SQLite databases have no URL
    /// (EN-3).
    fn env_value(&self, placeholder: &Placeholder) -> Option<String> {
        match placeholder {
            Placeholder::Url => Some(self.host.url(self.proxy_port)),
            Placeholder::Domain => Some(self.host.to_string()),
            Placeholder::Session => Some(self.session.slug.to_string()),
            Placeholder::Branch => Some(self.session.branch.clone()),
            Placeholder::Port(name) => self.ports.get(name).map(u16::to_string),
            Placeholder::ProxyPort => Some(self.proxy_port.to_string()),
            Placeholder::TlsCert => self.tls.map(|files| path_name(&files.certificate)),
            Placeholder::TlsKey => self.tls.map(|files| path_name(&files.key)),
            Placeholder::Database => self.database.map(str::to_owned),
            Placeholder::DatabaseUrl => None,
        }
    }

    /// The value of `placeholder` in a command. `{{branch}}` has none on purpose: a branch
    /// name may hold shell syntax, and commands run through a shell.
    fn command_value(&self, placeholder: &Placeholder) -> Option<String> {
        match placeholder {
            Placeholder::Branch => None,
            other => self.env_value(other),
        }
    }

    /// The `DAILIES_*` variables every process of the session gets (ADR-0005).
    fn variables(&self) -> Result<BTreeMap<String, String>, PortVariableClash> {
        dailies_variables(
            &self.host.url(self.proxy_port),
            &self.session.slug,
            self.env_value(&Placeholder::Database).as_deref(),
            self.ports,
        )
    }
}

/// Sets the `[env.set]` values in the worktree's env file (EN-4, ADR-0005), so that every
/// command run in the worktree, by anyone, uses the session's URL and database, along with
/// the values its database needs, which `[env.set]` can override. Renders every value before
/// it writes, so a value it can't fill in leaves the file as it was. `pass` says which
/// values it sets.
async fn rewrite_env_file(
    reference: &SessionRef,
    env: &EnvFile<'_>,
    values: &SessionValues<'_>,
    pass: Pass,
) -> Result<(), SetupError> {
    let mut rendered = env
        .database
        .map_or_else(BTreeMap::new, |setup| setup.env_values.clone());
    if rendered.is_empty() && env.set.is_empty() {
        return Ok(());
    }
    for (key, template) in &env.set {
        if pass == Pass::BeforeProcesses && needs_ports_or_tls(&template.value) {
            continue;
        }
        let value = template
            .value
            .render(|placeholder| values.env_value(placeholder))
            .map_err(|source| SetupError::EnvValue {
                key: key.clone(),
                origin: template.origin,
                source,
            })?;
        rendered.insert(key.clone(), value);
    }
    let shown = env.file.to_string();
    match env::rewrite(&values.session.worktree, env.file.clone(), rendered).await? {
        Replaced::Nothing | Replaced::File => match pass {
            Pass::BeforeProcesses => debug!(
                session = %reference,
                file = %shown,
                "rewrote the session's env file before listing its processes"
            ),
            Pass::Full => {
                info!(session = %reference, file = %shown, "rewrote the session's env file");
            }
        },
        Replaced::Symlink => warn!(
            session = %reference,
            file = %shown,
            "the env file was a symlink; a rewritten copy took its place, so the file it \
             led to stays as it was"
        ),
    }
    Ok(())
}

/// Whether `template` names a process's port or the session's certificate, which only
/// exist once the processes are listed.
fn needs_ports_or_tls(template: &Template) -> bool {
    template.placeholders().any(|placeholder| {
        matches!(
            placeholder,
            Placeholder::Port(_) | Placeholder::TlsCert | Placeholder::TlsKey
        )
    })
}

/// Gives each process a port and records it, before any process starts, so commands can
/// refer to each other's ports.
async fn allocate_ports(
    core: &Core,
    session: &SessionRow,
    specs: &[ProcessSpec],
) -> Result<BTreeMap<ProcessName, u16>, SetupError> {
    let names: Vec<ProcessName> = specs.iter().map(|spec| spec.name.clone()).collect();
    let (id, project, slug) = (
        session.id,
        session.project.name.clone(),
        session.slug.clone(),
    );
    core.store
        .run(move |store| {
            let mut allocated = store.allocated_ports()?;
            let mut ports = BTreeMap::new();
            for name in names {
                let Some(port) = allocate_port(&project, &slug, &name, &allocated) else {
                    return Ok(Err(SetupError::NoFreePort(name)));
                };
                store.record_port(id, &name, port)?;
                allocated.insert(port);
                ports.insert(name, port);
            }
            Ok(Ok(ports))
        })
        .await
        .map_err(SetupError::Record)?
}

/// Starts every process in the worktree, each with the session's `DAILIES_*` variables and
/// its own port. If one can't start, stops the ones that did.
async fn start_processes(
    core: &Core,
    reference: &SessionRef,
    specs: &[ProcessSpec],
    routed: &ProcessName,
    values: &SessionValues<'_>,
) -> Result<ProcessGroup, SetupError> {
    let variables = values.variables()?;
    let mut commands = Vec::with_capacity(specs.len());
    for spec in specs {
        let command = spec
            .command
            .render(|placeholder| values.command_value(placeholder))
            .map_err(|source| SetupError::Placeholder {
                process: spec.name.clone(),
                source,
            })?;
        commands.push((spec.name.clone(), command, values.ports[&spec.name]));
    }

    let mut processes = ProcessGroup::new(reference.clone(), core.events.clone());
    for (name, command, port) in commands {
        let worktree = &values.session.worktree;
        let mut variables = variables.clone();
        variables.extend(own_port_variables(port, name == *routed));
        if let Err(source) = processes.spawn(name.clone(), &command, worktree, port, &variables) {
            processes.stop().await;
            return Err(SetupError::Spawn {
                process: name,
                source,
            });
        }
    }
    Ok(processes)
}

/// Records the session URL's route and issues its host's certificate, before the processes
/// start, so they can serve TLS with it themselves.
async fn prepare_route(
    core: &Core,
    session: SessionId,
    host: &SessionHost,
) -> Result<TlsFiles, SetupError> {
    // Recorded before anything is made for it, unlike the branch and worktree: cutting a
    // route that was never made removes nothing, while a certificate or live route without
    // a record could never be cut.
    record_owned(core, session, ResourceKind::Route, host.to_string()).await?;
    core.certificates
        .issue(host)
        .await
        .map_err(SetupError::Certificate)
}

/// Routes the session URL to the `routed` process and waits until it accepts connections.
async fn go_live(core: &Core, host: &SessionHost, routed: &Process) -> Result<(), SetupError> {
    core.routes.insert(host, routed.port());
    wait_until_serving(core, routed).await
}

/// Waits until `process` accepts connections on its port. Fails if it exits first, takes
/// longer than [`START_TIMEOUT`], or the host starts to stop.
async fn wait_until_serving(core: &Core, process: &Process) -> Result<(), SetupError> {
    let port = process.port();
    let serving = async {
        while TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .is_err()
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::select! {
        () = serving => Ok(()),
        status = process.exited() => Err(SetupError::Exited {
            process: process.name().clone(),
            status,
            output: process.output_tail(OUTPUT_SHOWN),
        }),
        () = tokio::time::sleep(START_TIMEOUT) => Err(SetupError::NotServing {
            process: process.name().clone(),
            port,
        }),
        () = core.stopped() => Err(SetupError::HostStopping),
    }
}

/// A slug for `branch` that no other session of the project uses and whose worktree folder
/// doesn't exist yet, so Dailies never takes over a folder it didn't create.
async fn free_slug(
    core: &Core,
    project: &ProjectName,
    project_id: dailies_domain::project::ProjectId,
    branch: &str,
) -> Result<SessionSlug, ApiError> {
    let mut taken: HashSet<String> = core
        .store
        .run(move |store| store.session_slugs(project_id))
        .await?
        .into_iter()
        .collect();
    let folder = core.home.root().join("worktrees").join(project.as_str());
    match tokio::fs::read_dir(&folder).await {
        Ok(mut entries) => {
            while let Some(entry) = entries
                .next_entry()
                .await
                .map_err(|error| ApiError::failed("could not list the worktrees", &error))?
            {
                taken.insert(entry.file_name().to_string_lossy().into_owned());
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(ApiError::failed("could not list the worktrees", &error)),
    }
    Ok(SessionSlug::for_branch(branch, |slug| taken.contains(slug)))
}

async fn record_owned(
    core: &Core,
    session: SessionId,
    kind: ResourceKind,
    name: String,
) -> Result<(), SetupError> {
    let resource = OwnedResource { kind, name };
    core.store
        .run(move |store| store.record_owned(session, &resource))
        .await
        .map_err(SetupError::Record)
}

async fn set_setup(
    core: &Core,
    session: SessionId,
    state: SetupState,
    error: Option<String>,
) -> Result<(), StoreError> {
    core.store
        .run(move |store| store.set_setup(session, state, error.as_deref()))
        .await
}

fn path_name(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn git_failed(error: &GitError) -> ApiError {
    ApiError::failed("git failed", error)
}

/// Why a setup step failed.
#[derive(Debug, thiserror::Error)]
enum SetupError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Copy(#[from] CopyError),
    #[error(transparent)]
    Deps(#[from] DepsError),
    #[error("could not fill in the install command of {dir}")]
    InstallCommand {
        dir: CheckoutPath,
        #[source]
        source: MissingValue,
    },
    #[error("could not install {dir}")]
    Install {
        dir: CheckoutPath,
        #[source]
        source: CommandError,
    },
    #[error("could not fill in the env value {key} (from the {origin})")]
    EnvValue {
        key: EnvKey,
        origin: Origin,
        #[source]
        source: MissingValue,
    },
    #[error(transparent)]
    Dotenv(#[from] DotenvError),
    #[error(
        "no [env.set] value uses {{{{database}}}}, so the env file {file} would still name \
         the main checkout's database; set one, such as DB_DATABASE = \"{{{{database}}}}\""
    )]
    DatabaseUnnamed { file: CheckoutPath },
    #[error(transparent)]
    ReadConnection(#[from] ReadConnectionError),
    #[error(transparent)]
    Database(#[from] SqliteError),
    #[error(transparent)]
    Mysql(#[from] MysqlError),
    #[error(
        "the main checkout's database {name} isn't on the MySQL server at {server}, so there \
         is nothing to clone"
    )]
    NoMainMysqlDatabase { name: String, server: Server },
    #[error("could not fill in the [database] after command")]
    AfterCommand(#[source] MissingValue),
    #[error("[database] after failed")]
    After(#[source] CommandError),
    #[error("could not list the processes with `{}`", kind.list_command())]
    ListProcesses {
        kind: ProcessSourceKind,
        #[source]
        source: SourceError,
    },
    #[error(
        "the checkout has no process source `{}` (from the {origin}), and no stack preset \
         says what to run instead; list the processes in [processes]",
        kind.as_str()
    )]
    NoProcessSource {
        kind: ProcessSourceKind,
        origin: Origin,
    },
    #[error("no session port is free for the process {0}")]
    NoFreePort(ProcessName),
    #[error(transparent)]
    PortVariables(#[from] PortVariableClash),
    #[error("could not fill in the command of the process {process}")]
    Placeholder {
        process: ProcessName,
        #[source]
        source: MissingValue,
    },
    #[error("could not start the process {process}")]
    Spawn {
        process: ProcessName,
        #[source]
        source: io::Error,
    },
    #[error(
        "{process} exited before it accepted connections ({status}); its last output:\n{}",
        output.join("\n")
    )]
    Exited {
        process: ProcessName,
        status: String,
        output: Vec<String>,
    },
    #[error(
        "{process} did not accept connections on port {port} within {} seconds",
        START_TIMEOUT.as_secs()
    )]
    NotServing { process: ProcessName, port: u16 },
    #[error("the Dailies host started to stop")]
    HostStopping,
    #[error("could not create the branch")]
    Branch(#[source] GitError),
    #[error("could not create {}", path.display())]
    Folder {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not create the worktree")]
    Worktree(#[source] GitError),
    #[error("could not record what was created")]
    Record(#[source] StoreError),
    #[error("could not issue the session URL's certificate")]
    Certificate(#[source] CaError),
}
