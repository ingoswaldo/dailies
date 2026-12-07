//! The host (ADR-0001): the one process that runs the core. It holds the host lock, opens
//! the store, watches each session's checkout for its changes (RV-1), restores the sessions
//! that were running when the last host stopped (SE-7), and runs the proxy and the control endpoint until it is told to stop.

pub(crate) mod env;
pub(crate) mod lock;
mod login_shell;

use std::error::Error;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::signal::unix::{SignalKind, signal};
use tokio::task::JoinHandle;
use tracing::{info, warn};

use self::env::HostEnv;
use self::lock::{HostInfo, HostLock, LockError};
pub use self::login_shell::LoginShell;
use crate::app::Core;
use crate::clean_urls::{CleanUrls, CleanUrlsOptions};
use crate::procs;
use crate::proxy::auth::Token;
use crate::proxy::ca::{Authority, Certificates};
use crate::proxy::control::ControlServer;
use crate::proxy::{Proxy, Redirect, Routes};
use crate::session_events;
use crate::store::{Settings, SharedStore, Store, StoreError};
use crate::workflows::{changes, restore};
use crate::{DailiesHome, HomeError};

/// The port the proxy serves session URLs on over HTTPS, unless the session URL port setting
/// or `--proxy-port` says otherwise (EN-6).
pub const DEFAULT_PROXY_PORT: u16 = dailies_domain::settings::DEFAULT_SESSION_URL_PORT;

/// The port whose plain HTTP redirects to the proxy, unless told otherwise (EN-6).
pub const DEFAULT_HTTP_PORT: u16 = 7080;

/// How to run a host.
#[derive(Debug, Clone)]
pub struct HostOptions {
    /// `None` for `$DAILIES_HOME` from the host's variables, or `~/.dailies` (see
    /// [`DailiesHome::from_env`]).
    pub home: Option<DailiesHome>,
    /// The proxy's HTTPS port on 127.0.0.1, the port in every session URL while clean URLs
    /// are off; 0 picks a free one. `None` for the session URL port setting.
    pub proxy_port: Option<u16>,
    /// The port on 127.0.0.1 whose plain HTTP redirects to the proxy; 0 picks a free one.
    pub http_port: u16,
    /// The login shell whose variables the host starts every program with, read once as it
    /// starts, `DAILIES_HOME` included; the app's. `None` keeps the variables the host
    /// inherited, as `dailies serve` does. A shell that fails or doesn't answer in time
    /// leaves the inherited ones, with a warning.
    pub login_shell: Option<LoginShell>,
    /// Where clean URLs meet the system: [`CleanUrlsOptions::system`] but in tests.
    pub clean_urls: CleanUrlsOptions,
}

/// A running host.
#[derive(Debug)]
pub struct Host {
    core: Arc<Core>,
    proxy_addr: SocketAddr,
    http_addr: SocketAddr,
    control_addr: SocketAddr,
    tasks: Vec<JoinHandle<()>>,
    /// Starts the sessions that were running again; `None` once waited for.
    restore: Option<JoinHandle<()>>,
    /// Released last, once everything else has stopped.
    _lock: HostLock,
}

impl Host {
    /// Becomes the host: takes the lock, opens the store, and starts the proxy, its HTTP
    /// redirect and the control endpoint. Fails if another host is running.
    pub async fn start(options: HostOptions) -> Result<Self, HostError> {
        let HostOptions {
            home,
            proxy_port,
            http_port,
            login_shell,
            clean_urls,
        } = options;
        let host_env = match login_shell {
            Some(shell) => login_shell_env(&shell).await,
            None => HostEnv::inherited(),
        };
        let home = match home {
            Some(home) => home,
            None => DailiesHome::from_vars(|name| host_env.var(name)).map_err(HostError::NoHome)?,
        };
        let Prepared {
            home,
            mut lock,
            token,
            store,
            authority,
            settings,
        } = tokio::task::spawn_blocking(move || prepare(&home))
            .await
            .map_err(|error| HostError::Prepare(io::Error::other(error)))??;

        let routes = Routes::default();
        let certificates = Certificates::new(authority, home.certs_dir());
        certificates
            .serve_probe()
            .map_err(|error| HostError::CertificateAuthority(Box::new(error)))?;
        let proxy_port = proxy_port.unwrap_or(settings.session_url_port);
        let proxy = Proxy::bind(proxy_port, routes.clone(), &certificates)
            .await
            .map_err(|source| HostError::Bind {
                what: "proxy",
                port: proxy_port,
                source,
            })?;
        let proxy_addr = proxy.local_addr();
        let clean_urls = CleanUrls::new(clean_urls, proxy_addr.port(), settings.resolver_port);
        let redirect = Redirect::bind(http_port, routes.clone(), clean_urls.shared_url_port())
            .await
            .map_err(|source| HostError::Bind {
                what: "HTTP redirect",
                port: http_port,
                source,
            })?;
        let http_addr = redirect.local_addr();
        // On a free port; clients find it in the lock file.
        let control = ControlServer::bind(token)
            .await
            .map_err(|source| HostError::Bind {
                what: "control endpoint",
                port: 0,
                source,
            })?;
        let control_addr = control.local_addr();
        let store = SharedStore::new(store);
        let core = Arc::new_cyclic(|this| {
            Core::new(
                home,
                store,
                routes,
                certificates,
                clean_urls,
                control_addr,
                host_env,
                this.clone(),
            )
        });

        lock.publish(&HostInfo {
            pid: std::process::id(),
            control: control_addr,
            proxy: proxy_addr,
        })
        .map_err(HostError::Prepare)?;
        let watching = Arc::clone(&core);
        let tasks = vec![
            tokio::spawn(proxy.run()),
            tokio::spawn(redirect.run()),
            tokio::spawn(control.run(Arc::clone(&core))),
            tokio::spawn(session_events::watch(Arc::clone(&core))),
            // Beside restoring, so neither waits for the other.
            tokio::spawn(async move { changes::watch_all(&watching).await }),
        ];
        info!(proxy = %proxy_addr, http = %http_addr, control = %control_addr, "the Dailies host is running");
        if settings.clean_urls {
            // Before the sessions are restored, so their URLs follow what is found.
            core.resume_clean_urls().await;
        }
        // In the background, so the host answers, and can stop, while sessions start.
        let restoring = Arc::clone(&core);
        let restore = tokio::spawn(async move { restore::run(&restoring).await });
        Ok(Self {
            core,
            proxy_addr,
            http_addr,
            control_addr,
            tasks,
            restore: Some(restore),
            _lock: lock,
        })
    }

    pub fn core(&self) -> &Core {
        &self.core
    }

    /// `$DAILIES_HOME`, canonical.
    pub fn home(&self) -> &DailiesHome {
        &self.core.home
    }

    /// Where the proxy serves HTTPS.
    pub fn proxy_addr(&self) -> SocketAddr {
        self.proxy_addr
    }

    /// Where plain HTTP is redirected to the proxy.
    pub fn http_addr(&self) -> SocketAddr {
        self.http_addr
    }

    /// Where the control endpoint listens.
    pub fn control_addr(&self) -> SocketAddr {
        self.control_addr
    }

    /// Waits until the host has tried to start again every session that was running when
    /// the last host stopped.
    pub async fn restored(&mut self) {
        if let Some(restore) = self.restore.take()
            && let Err(error) = restore.await
        {
            warn!(%error, "restoring the sessions stopped unexpectedly");
        }
    }

    /// Stops serving and every session's processes, then releases the host lock. A restore
    /// still running gives up on the sessions it hasn't started.
    pub async fn shutdown(mut self) {
        for task in &self.tasks {
            task.abort();
        }
        self.core.stop().await;
        self.restored().await;
        info!("the Dailies host stopped");
    }
}

/// The variables `shell` sets, or the inherited ones, with a warning, when it can't say.
async fn login_shell_env(shell: &LoginShell) -> HostEnv {
    match shell.vars().await {
        Ok(vars) => {
            info!(shell = %shell.program().display(), "running with the login shell's environment");
            HostEnv::resolved(vars)
        }
        Err(error) => {
            warn!(
                shell = %shell.program().display(),
                error = %crate::api::Chain(&error),
                "could not read the login shell's environment; running with the inherited one"
            );
            HostEnv::inherited()
        }
    }
}

/// Runs a host in the foreground until Ctrl-C, SIGTERM or SIGHUP (`dailies serve`).
pub fn serve(options: HostOptions) -> Result<(), HostError> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(HostError::Runtime)?;
    runtime.block_on(async {
        let host = Host::start(options).await?;
        shutdown_signal().await.map_err(HostError::Signal)?;
        info!("stopping the Dailies host");
        host.shutdown().await;
        Ok(())
    })
}

/// Waits for Ctrl-C, SIGTERM, or SIGHUP (the terminal running `serve` was closed). Session
/// processes run in process groups of their own, so none of these reach them; the host
/// has to stop them itself.
async fn shutdown_signal() -> io::Result<()> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut hangup = signal(SignalKind::hangup())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result,
        _ = terminate.recv() => Ok(()),
        _ = hangup.recv() => Ok(()),
    }
}

/// Why a session that was still being set up when the host stopped is marked failed.
const SETUP_INTERRUPTED: &str = "setup was interrupted because the Dailies host stopped";

/// What [`prepare`] gets ready.
struct Prepared {
    /// `$DAILIES_HOME`, canonical.
    home: DailiesHome,
    lock: HostLock,
    token: Token,
    store: Store,
    authority: Authority,
    settings: Settings,
}

/// The blocking part of starting: creates `$DAILIES_HOME`, takes the lock, loads the
/// control token and the certificate authority (making them the first time), writes the
/// Laravel router, and opens the store.
fn prepare(home: &DailiesHome) -> Result<Prepared, HostError> {
    home.create().map_err(|source| HostError::Home {
        path: home.root().to_owned(),
        source,
    })?;
    // Canonical, so worktree paths match what git reports for them.
    let home = home.canonical().map_err(|source| HostError::Home {
        path: home.root().to_owned(),
        source,
    })?;
    let lock = match HostLock::acquire(&home.lock_file()) {
        Ok(lock) => lock,
        Err(LockError::Held { pid }) => return Err(HostError::AlreadyRunning { pid }),
        Err(LockError::Io(source)) => {
            return Err(HostError::Home {
                path: home.lock_file(),
                source,
            });
        }
    };
    let token = Token::load_or_create(&home.token_file()).map_err(|source| HostError::Home {
        path: home.token_file(),
        source,
    })?;
    let authority = Authority::load_or_create(&home.ca_dir())
        .map_err(|error| HostError::CertificateAuthority(Box::new(error)))?;
    let router = home.laravel_router();
    procs::laravel_router::write(&router).map_err(|source| HostError::Home {
        path: router,
        source,
    })?;
    let mut store = Store::open(&home.store_file())?;
    let unfinished = store.fail_unfinished_setups(SETUP_INTERRUPTED)?;
    if unfinished > 0 {
        warn!(
            sessions = unfinished,
            "marked sessions whose setup was interrupted as failed"
        );
    }
    let settings = store.settings()?;
    Ok(Prepared {
        home,
        lock,
        token,
        store,
        authority,
        settings,
    })
}

/// Why the host couldn't start or run.
#[derive(Debug, thiserror::Error)]
pub enum HostError {
    #[error(
        "another Dailies host is already running{}; quit the Dailies app or stop `dailies \
         serve` before starting a new one",
        pid.map(|pid| format!(" (pid {pid})")).unwrap_or_default()
    )]
    AlreadyRunning { pid: Option<u32> },
    #[error("could not work out the Dailies home")]
    NoHome(#[source] HomeError),
    #[error("could not prepare {}", path.display())]
    Home {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// The store couldn't be opened or brought up to date. Its own error type is internal,
    /// so it travels boxed, as the source.
    #[error("the store failed")]
    Store(#[source] Box<dyn Error + Send + Sync>),
    /// The local certificate authority couldn't be loaded or made. Its error type is
    /// internal too.
    #[error("the certificate authority failed")]
    CertificateAuthority(#[source] Box<dyn Error + Send + Sync>),
    #[error("could not start the host")]
    Prepare(#[source] io::Error),
    #[error("could not listen on 127.0.0.1:{port} for the {what}")]
    Bind {
        what: &'static str,
        port: u16,
        #[source]
        source: io::Error,
    },
    #[error("could not start the async runtime")]
    Runtime(#[source] io::Error),
    #[error("could not wait for a stop signal")]
    Signal(#[source] io::Error),
}

impl From<StoreError> for HostError {
    fn from(error: StoreError) -> Self {
        Self::Store(Box::new(error))
    }
}
