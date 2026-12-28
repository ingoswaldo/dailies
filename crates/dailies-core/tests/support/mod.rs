//! Shared setup for the core's API tests: an in-process host on a temporary `DAILIES_HOME`,
//! and small git repositories to add as projects.

#![allow(
    dead_code,
    reason = "each test file uses a different part of the support module"
)]
#![allow(
    clippy::unwrap_used,
    clippy::print_stderr,
    reason = "test helpers panic and print like tests do; clippy counts only #[test] code"
)]

use dailies_core::api::{ProjectChoices, SessionChoices};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use std::io;
use std::net::{IpAddr, Ipv4Addr};

use dailies_core::DailiesHome;
use dailies_core::clean_urls::CleanUrlsOptions;
use dailies_core::host::{Host, HostOptions};
use tempfile::TempDir;

/// A running host whose `DAILIES_HOME` is a temporary directory, so no test touches
/// `~/.dailies`. Repositories made with [`TestHost::repo`] live next to it.
pub struct TestHost {
    pub host: Host,
    pub dir: TempDir,
}

/// How to run a host on `home` with every port picked free, so tests can run side by side,
/// and clean URLs kept away from the system ([`clean_urls_options`]).
pub fn options(home: &Path) -> HostOptions {
    HostOptions {
        home: Some(DailiesHome::new(home)),
        proxy_port: Some(0),
        http_port: 0,
        login_shell: None,
        clean_urls: clean_urls_options(home, free_port()),
    }
}

/// Clean URLs kept away from the system: "port 443" is `https_port`, the resolver listens
/// on a free port, the resolver file and the relay's home pointer are next to `home`, every
/// name resolves to 127.0.0.1 as macOS resolves `*.localhost` once the setup is done, and
/// there is no Valet or Herd.
pub fn clean_urls_options(home: &Path, https_port: u16) -> CleanUrlsOptions {
    let beside = home.parent().unwrap_or(home);
    CleanUrlsOptions {
        https_port,
        resolver_port: Some(0),
        resolver_file: beside.join("resolver/localhost"),
        lookup: resolves_to_loopback,
        web_server_configs: Vec::new(),
        home_pointer: beside.join("clean-urls-home"),
    }
}

/// A lookup that answers every name with 127.0.0.1. A `Lookup` returns a `Result`.
#[expect(clippy::unnecessary_wraps, reason = "it has a lookup's signature")]
pub fn resolves_to_loopback(_: &str) -> io::Result<Vec<IpAddr>> {
    Ok(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)])
}

/// A lookup that finds no name.
pub fn resolves_nothing(name: &str) -> io::Result<Vec<IpAddr>> {
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("{name} doesn't resolve"),
    ))
}

/// A port nothing listens on right now.
pub fn free_port() -> u16 {
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// The clean URLs relay on a free port, passing connections to the host running on `home`,
/// as Dailies' `LaunchAgent` does from port 443. Returns its port; it stops with the test's
/// runtime.
pub fn start_relay(home: &Path) -> u16 {
    let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let home = DailiesHome::new(home);
    tokio::spawn(async move { dailies_core::relay::run(vec![listener], home).await });
    port
}

impl TestHost {
    pub async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let host = Host::start(options(&dir.path().join("home")))
            .await
            .unwrap();
        Self { host, dir }
    }

    /// Shuts the host down and starts a new one on the same `DAILIES_HOME`, so it reopens
    /// the store.
    pub async fn restart(self) -> Self {
        let Self { host, dir } = self;
        host.shutdown().await;
        let host = Host::start(options(&dir.path().join("home")))
            .await
            .unwrap();
        Self { host, dir }
    }

    /// A host whose login shell sets `$BROWSER` to a script that writes the URL it gets to
    /// a file, so opening in the browser with System default opens nothing real. Returns
    /// the host and that file, which exists only once something opened.
    pub async fn with_recording_browser() -> (Self, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let opened = dir.path().join("opened.txt");
        let browser = dir.path().join("browser");
        fs::write(
            &browser,
            format!("#!/bin/sh\necho \"$1\" >> '{}'\n", opened.display()),
        )
        .unwrap();
        let shell = dir.path().join("login-shell");
        fs::write(
            &shell,
            format!(
                "#!/bin/sh\nexport BROWSER='{}'\nshift\nexec /bin/sh \"$@\"\n",
                browser.display()
            ),
        )
        .unwrap();
        for script in [&browser, &shell] {
            fs::set_permissions(script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let host = Host::start(HostOptions {
            login_shell: Some(dailies_core::host::LoginShell::new(shell)),
            ..options(&dir.path().join("home"))
        })
        .await
        .unwrap();
        (Self { host, dir }, opened)
    }

    pub fn core(&self) -> &dailies_core::api::Core {
        self.host.core()
    }

    /// The host's `DAILIES_HOME`, canonical.
    pub fn home(&self) -> PathBuf {
        self.dir.path().join("home").canonicalize().unwrap()
    }

    /// `GET /` through the proxy with the `Host` header `host`, over TLS that trusts only
    /// this host's certificate authority, as a browser that ran `dailies trust` would.
    pub async fn get(&self, host: &str) -> String {
        self.try_get(host)
            .await
            .unwrap_or_else(|error| panic!("GET https://{host}/ failed: {error}"))
    }

    /// `GET <path>` through the proxy, as [`get`](Self::get) does for `/`: the whole
    /// response, headers included.
    pub async fn get_path(&self, host: &str, path: &str) -> String {
        self.try_get_path(host, path)
            .await
            .unwrap_or_else(|error| panic!("GET https://{host}{path} failed: {error}"))
    }

    /// [`get`](Self::get), but a failed connection or TLS handshake is returned.
    pub async fn try_get(&self, host: &str) -> io::Result<String> {
        self.try_get_path(host, "/").await
    }

    async fn try_get_path(&self, host: &str, path: &str) -> io::Result<String> {
        self.try_get_at(self.host.proxy_addr(), host, path).await
    }

    /// `GET <path>` as [`get_path`](Self::get_path) does, but connecting to `addr`, such as
    /// a clean URLs relay, rather than to the proxy itself.
    pub async fn try_get_at(
        &self,
        addr: std::net::SocketAddr,
        host: &str,
        path: &str,
    ) -> io::Result<String> {
        use std::sync::Arc;

        use rustls::pki_types::pem::PemObject;
        use rustls::pki_types::{CertificateDer, ServerName};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let ca = CertificateDer::from_pem_file(self.home().join("ca/ca.crt")).unwrap();
        let mut roots = rustls::RootCertStore::empty();
        roots.add(ca).unwrap();
        #[expect(deprecated, reason = "the provider the host itself uses")]
        let provider = rustls::crypto::ring::default_provider();
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        // The name in the handshake has no port, as a browser sends it.
        let name = host.split(':').next().unwrap().to_owned();
        let tcp = tokio::net::TcpStream::connect(addr).await?;
        let mut stream = tokio_rustls::TlsConnector::from(Arc::new(config))
            .connect(ServerName::try_from(name).unwrap(), tcp)
            .await?;
        stream
            .write_all(
                format!("GET {path} HTTP/1.1\r\nhost: {host}\r\nconnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await?;
        let mut response = String::new();
        stream.read_to_string(&mut response).await?;
        Ok(response)
    }

    /// A new git repository in a folder named `folder`, on branch `main` with one commit.
    pub fn repo(&self, folder: &str) -> PathBuf {
        let path = self.dir.path().join("repos").join(folder);
        fs::create_dir_all(&path).unwrap();
        git(&path, &["init", "--quiet", "--initial-branch=main"]);
        fs::write(path.join("README.md"), "# fixture\n").unwrap();
        commit_all(&path, "initial commit");
        path.canonicalize().unwrap()
    }
}

/// Runs git in `repo` with the user's and system's git config left out, so a developer's
/// hooks or settings can't change what the fixtures look like.
/// Holds the store's write lock, as another writer or a slow disk would, so every store
/// write the host makes waits, for up to SQLite's busy timeout, until it is dropped.
pub struct HeldStore {
    /// Holds the lock in an open transaction, which dropping rolls back.
    _transaction: rusqlite::Connection,
}

impl HeldStore {
    pub fn hold(host: &TestHost) -> Self {
        let connection = rusqlite::Connection::open(host.home().join("dailies.db")).unwrap();
        connection.execute_batch("BEGIN IMMEDIATE").unwrap();
        Self {
            _transaction: connection,
        }
    }
}

pub fn git(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Dailies Tests",
            "-c",
            "user.email=tests@dailies.invalid",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

pub fn commit_all(repo: &Path, message: &str) {
    git(repo, &["add", "--all"]);
    git(repo, &["commit", "--quiet", "--message", message]);
}

/// Sends a raw HTTP/1.1 request to `addr` and returns the whole response, read until the
/// server closes the connection.
pub async fn send_raw(addr: std::net::SocketAddr, request: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response
}

/// This machine's address on its default route, if it has one that isn't loopback.
/// Connecting a UDP socket sends nothing; it only picks the address a packet would leave
/// from.
pub fn non_loopback_address() -> Option<IpAddr> {
    use std::net::{Ipv4Addr, UdpSocket};

    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // 192.0.2.1 is TEST-NET-1 (RFC 5737): routable in form, never used.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// Asserts that `addr` is a loopback address and that nothing accepts connections on its
/// port at this machine's non-loopback address. Machines without one (some sandboxes)
/// can't check the second part, so it is skipped there.
pub async fn assert_loopback_only(addr: std::net::SocketAddr) {
    use std::time::Duration;

    assert!(addr.ip().is_loopback(), "{addr} is not a loopback address");
    let Some(ip) = non_loopback_address() else {
        eprintln!("no non-loopback address; skipped the off-loopback check");
        return;
    };
    let target = std::net::SocketAddr::new(ip, addr.port());
    let attempt = tokio::time::timeout(
        Duration::from_secs(2),
        tokio::net::TcpStream::connect(target),
    )
    .await;
    assert!(
        !matches!(attempt, Ok(Ok(_))),
        "{target} accepted a connection; only loopback should"
    );
}

/// The branches of `repo`, sorted.
pub fn branches(repo: &Path) -> Vec<String> {
    let mut branches: Vec<String> = git(repo, &["branch", "--format=%(refname:short)"])
        .lines()
        .map(str::to_owned)
        .collect();
    branches.sort();
    branches
}

/// The worktree paths git knows for `repo`, the main checkout first.
pub fn worktrees(repo: &Path) -> Vec<PathBuf> {
    git(repo, &["worktree", "list", "--porcelain"])
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .map(PathBuf::from)
        .collect()
}

/// Commits a `.dailies.toml` holding `config` to `repo`.
pub fn commit_config(repo: &Path, config: &str) {
    fs::write(repo.join(".dailies.toml"), config).unwrap();
    commit_all(repo, "add .dailies.toml");
}

/// A project `name` whose `.gitignore` ignores `ignored` and whose `.dailies.toml` holds
/// `config`, both committed, added to `host`. Returns its main checkout.
pub async fn project(host: &TestHost, name: &str, ignored: &[&str], config: &str) -> PathBuf {
    let repo = host.repo(name);
    fs::write(repo.join(".gitignore"), ignored.join("\n") + "\n").unwrap();
    commit_config(&repo, config);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    repo
}

/// Whether `path` is a symlink, without following it.
pub fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
}

/// Writes `text` to `path`, creating its folder.
pub fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Writes `body` to `path` as an executable script, creating its folder.
///
/// A `cat` child process writes the file, so the test process never has it open for
/// writing. Otherwise a process that another test forks in that moment inherits the open
/// file until it starts its own program, and on Linux running the script then fails with
/// "Text file busy" (ETXTBSY, rust-lang/rust#114554).
pub fn write_script(path: &Path, body: &str) {
    use std::io::Write;
    use std::process::Stdio;

    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut cat = Command::new("sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    cat.stdin
        .take()
        .unwrap()
        .write_all(body.as_bytes())
        .unwrap();
    let status = cat.wait().unwrap();
    assert!(status.success(), "writing {} failed", path.display());
}

/// Waits up to ten seconds for `path` to exist with some content, and returns it.
pub async fn wait_for_file(path: &Path) -> String {
    wait_for_file_until(path, |text| !text.is_empty()).await
}

/// Waits up to ten seconds for `path` to exist with content that `is_done` accepts, such
/// as a line from each of several processes that append to it, and returns it.
pub async fn wait_for_file_until(path: &Path, is_done: impl Fn(&str) -> bool) -> String {
    let mut last = None;
    for _ in 0..200 {
        if let Ok(text) = fs::read_to_string(path) {
            if is_done(&text) {
                return text;
            }
            last = Some(text);
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    match last {
        Some(text) => panic!("{} never got there; it holds:\n{text}", path.display()),
        None => panic!("{} never appeared", path.display()),
    }
}

/// The owned resources of `session` as `(kind, name)` pairs.
pub fn owned(session: &dailies_core::view_models::SessionView) -> Vec<(String, String)> {
    session
        .owned
        .iter()
        .map(|resource| (resource.kind.clone(), resource.name.clone()))
        .collect()
}

/// Panics with a clear message when `php` isn't on `PATH`. The tests that serve a page use
/// PHP's built-in server, as the acceptance criteria do.
pub fn require_php() {
    let found = Command::new("php")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    assert!(
        found,
        "this test needs `php` on PATH (PHP's built-in server serves the fixture)"
    );
}

/// Adds `public/index.php`, which prints the folder it is served from, and a `web` process
/// that serves it with PHP's built-in server, then commits them.
pub fn add_php_app(repo: &Path, extra_processes: &str) {
    require_php();
    fs::create_dir_all(repo.join("public")).unwrap();
    fs::write(
        repo.join("public/index.php"),
        "<?php echo 'served from ', __DIR__, \"\\n\";\n",
    )
    .unwrap();
    commit_config(
        repo,
        &format!(
            "[processes]\nweb = \"php -S 127.0.0.1:{{{{ports.web}}}} -t public\"\n{extra_processes}"
        ),
    );
}

/// `git status` of `repo`, untracked files included.
pub fn status(repo: &Path) -> String {
    git(
        repo,
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=all",
            "--branch",
        ],
    )
}

/// Whether a process with this id exists.
pub fn process_exists(pid: i32) -> bool {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok()
}

/// Creates `project/feat-x` with one `worker` process while something else listens on the
/// worker's preferred port at `occupied`, and returns the port the worker got.
pub async fn worker_port_while_listening_on(project: &str, occupied: IpAddr) -> (u16, u16) {
    let host = TestHost::start().await;
    let repo = host.repo(project);
    commit_config(&repo, "[processes]\nworker = \"exec sleep 60\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let preferred = dailies_domain::environment::preferred_port(
        &project.parse().unwrap(),
        &"feat-x".parse().unwrap(),
        &"worker".parse().unwrap(),
    );
    let _listener = std::net::TcpListener::bind((occupied, preferred)).unwrap();

    let session = host
        .core()
        .create_session(project, "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    (preferred, session.processes[0].port)
}

/// The id of `session`'s process `process`, which must be running.
pub fn pid_of(session: &dailies_core::view_models::SessionView, process: &str) -> i32 {
    let pid = session
        .processes
        .iter()
        .find(|p| p.name == process)
        .and_then(|p| p.pid)
        .unwrap_or_else(|| panic!("{process} has no pid: {:?}", session.processes));
    i32::try_from(pid).unwrap()
}

/// Add-project choices with only the main checkout URL `url`.
pub fn with_url(url: &str) -> ProjectChoices {
    ProjectChoices {
        url: Some(url.to_owned()),
        ..Default::default()
    }
}

/// Makes the local branch `branch` with one commit of its own, leaving `main` checked out.
pub fn branch_with_commit(repo: &Path, branch: &str) {
    git(repo, &["switch", "--quiet", "--create", branch]);
    fs::write(repo.join(format!("{branch}.txt")), "work\n").unwrap();
    commit_all(repo, &format!("work on {branch}"));
    git(repo, &["switch", "--quiet", "main"]);
}

/// A bare repository added to `repo` as the remote `remote`, holding each of `pushed`,
/// which `repo` then knows as remote-tracking branches only: the local ones are deleted.
pub fn remote_with(host: &TestHost, repo: &Path, remote: &str, pushed: &[&str]) -> PathBuf {
    let bare = host
        .dir
        .path()
        .join("remotes")
        .join(format!("{remote}.git"));
    git(repo, &["init", "--quiet", "--bare", bare.to_str().unwrap()]);
    git(repo, &["remote", "add", remote, bare.to_str().unwrap()]);
    for branch in pushed {
        if !branches(repo).iter().any(|name| name == branch) {
            branch_with_commit(repo, branch);
        }
        git(repo, &["push", "--quiet", remote, branch]);
    }
    for branch in pushed {
        git(repo, &["branch", "--quiet", "-D", branch]);
    }
    bare
}
