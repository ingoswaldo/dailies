//! Clean URLs (EN-6, ADR-0014): session URLs without a port, which macOS itself resolves.
//!
//! The app does what needs the user: it registers the `LaunchAgent` whose launchd socket on
//! `127.0.0.1:443` relays to the proxy, and on macOS 14 and 15 runs the admin command that
//! writes `/etc/resolver/localhost`. The core checks what the system does, runs the
//! [resolver](crate::proxy::resolver) while clean URLs are on, and keeps the one port every
//! session URL is built with: 443 while clean URLs are on and Dailies answers there,
//! otherwise the proxy's own.
//!
//! Resolution and port 443 succeed or fail apart: while another program holds port 443,
//! session URLs keep the proxy's port, and names still resolve.

use std::fmt;
use std::fs;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use dailies_domain::settings::CLEAN_URL_PORT;
use rustls::pki_types::ServerName;
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tokio_rustls::TlsConnector;
use tracing::{debug, info, warn};

use crate::proxy::ca::{Certificates, PROBE_HOST};
use crate::proxy::resolver::Resolver;

/// The file macOS 14 and 15 read to send `*.localhost` lookups to the resolver.
pub const RESOLVER_FILE: &str = "/etc/resolver/localhost";

/// How long a lookup, or a probe of port 443, may take before it counts as failed. A lookup
/// while `/etc/resolver/localhost` points at nothing takes 30 seconds to fail.
const CHECK_TIMEOUT: Duration = Duration::from_secs(3);

/// How long a probe right after the setup waits for launchd to start answering on port 443.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(3);

/// The name the checks look up: any name under `localhost` resolves the same.
const CHECK_NAME: &str = "clean-urls-check.dailies.localhost";

/// Looks `name` up as the system does, `getaddrinfo(3)`.
pub type Lookup = fn(&str) -> io::Result<Vec<IpAddr>>;

/// Where clean URLs meet the system, so tests can point each part elsewhere.
#[derive(Clone)]
pub struct CleanUrlsOptions {
    /// Where the `LaunchAgent`'s socket listens on `127.0.0.1`: 443.
    pub https_port: u16,
    /// The resolver's UDP port on `127.0.0.1`, for this run; 0 picks a free one. `None` for
    /// the resolver port setting.
    pub resolver_port: Option<u16>,
    /// `/etc/resolver/localhost`.
    pub resolver_file: PathBuf,
    pub lookup: Lookup,
    /// The folders whose nginx config other tools serve port 443 from, by tool: Valet's and
    /// Herd's. A stopped nginx doesn't answer, so its config is read instead.
    pub web_server_configs: Vec<(String, PathBuf)>,
    /// Where the host writes its Dailies home while clean URLs are on, for the relay, which
    /// launchd starts without the user's `DAILIES_HOME`: [`default_home_pointer`].
    pub home_pointer: PathBuf,
}

/// `~/Library/Application Support/Dailies/clean-urls-home`: a place the relay finds without
/// knowing the Dailies home.
pub fn default_home_pointer() -> PathBuf {
    std::env::home_dir()
        .unwrap_or_default()
        .join("Library/Application Support/Dailies/clean-urls-home")
}

impl CleanUrlsOptions {
    /// The system's: port 443, the resolver on 7053, `/etc/resolver/localhost`, the system
    /// resolver, and Valet's and Herd's config in the user's home.
    pub fn system() -> Self {
        let home = std::env::home_dir().unwrap_or_default();
        Self {
            https_port: CLEAN_URL_PORT,
            resolver_port: None,
            resolver_file: PathBuf::from(RESOLVER_FILE),
            lookup: system_lookup,
            web_server_configs: vec![
                ("Valet".to_owned(), home.join(".config/valet/Nginx")),
                (
                    "Herd".to_owned(),
                    home.join("Library/Application Support/Herd/config/valet/Nginx"),
                ),
            ],
            home_pointer: default_home_pointer(),
        }
    }
}

impl Default for CleanUrlsOptions {
    fn default() -> Self {
        Self::system()
    }
}

impl fmt::Debug for CleanUrlsOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CleanUrlsOptions")
            .field("https_port", &self.https_port)
            .field("resolver_port", &self.resolver_port)
            .field("resolver_file", &self.resolver_file)
            .field("web_server_configs", &self.web_server_configs)
            .field("home_pointer", &self.home_pointer)
            .finish_non_exhaustive()
    }
}

fn system_lookup(name: &str) -> io::Result<Vec<IpAddr>> {
    Ok((name, 0).to_socket_addrs()?.map(|addr| addr.ip()).collect())
}

/// The port every session URL is built with right now, shared by the core and the HTTP
/// redirect.
#[derive(Debug, Clone)]
pub(crate) struct UrlPort(Arc<AtomicU16>);

impl UrlPort {
    pub(crate) fn new(port: u16) -> Self {
        Self(Arc::new(AtomicU16::new(port)))
    }

    pub(crate) fn get(&self) -> u16 {
        self.0.load(Ordering::Relaxed)
    }

    fn set(&self, port: u16) {
        self.0.store(port, Ordering::Relaxed);
    }
}

/// Who answers on port 443, as the last probe found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Port443 {
    /// Not probed since clean URLs were last turned on or off.
    Unchecked,
    /// Dailies' proxy, through the `LaunchAgent`.
    Dailies,
    /// Nothing: the `LaunchAgent` isn't registered, or is turned off.
    Nothing,
    /// Another program, such as Valet's or Herd's nginx.
    Other,
}

/// Clean URLs while the host runs: whether they are on, who answers on port 443, and the
/// resolver.
#[derive(Debug)]
pub(crate) struct CleanUrls {
    options: CleanUrlsOptions,
    /// The port the proxy listens on: the URLs' port while clean URLs don't apply.
    proxy_port: u16,
    /// The UDP port the resolver answers on, the next time it starts.
    resolver_port: AtomicU16,
    url_port: UrlPort,
    state: Mutex<State>,
    resolver: Mutex<Option<Running>>,
}

#[derive(Debug, Clone, Copy)]
struct State {
    on: bool,
    port_443: Port443,
}

/// The resolver while it runs.
#[derive(Debug)]
struct Running {
    addr: SocketAddr,
    task: JoinHandle<()>,
}

impl CleanUrls {
    /// Clean URLs off, with session URLs on `proxy_port`, and the resolver to answer on the
    /// port `options` gives, else on `resolver_port`, the setting, when it starts.
    pub(crate) fn new(options: CleanUrlsOptions, proxy_port: u16, resolver_port: u16) -> Self {
        Self {
            resolver_port: AtomicU16::new(options.resolver_port.unwrap_or(resolver_port)),
            options,
            proxy_port,
            url_port: UrlPort::new(proxy_port),
            state: Mutex::new(State {
                on: false,
                port_443: Port443::Unchecked,
            }),
            resolver: Mutex::new(None),
        }
    }

    /// The UDP port the resolver answers on, or will when it next starts.
    pub(crate) fn resolver_port(&self) -> u16 {
        self.resolver_port.load(Ordering::Relaxed)
    }

    /// Changes the port the resolver answers on the next time it starts.
    pub(crate) fn set_resolver_port(&self, port: u16) {
        self.resolver_port.store(port, Ordering::Relaxed);
    }

    pub(crate) fn options(&self) -> &CleanUrlsOptions {
        &self.options
    }

    pub(crate) fn proxy_port(&self) -> u16 {
        self.proxy_port
    }

    /// The port every session URL is built with now.
    pub(crate) fn url_port(&self) -> u16 {
        self.url_port.get()
    }

    /// The shared port, for the HTTP redirect.
    pub(crate) fn shared_url_port(&self) -> UrlPort {
        self.url_port.clone()
    }

    pub(crate) fn is_on(&self) -> bool {
        self.state().on
    }

    pub(crate) fn port_443(&self) -> Port443 {
        self.state().port_443
    }

    fn state(&self) -> State {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records whether clean URLs are on and who answers on port 443, and builds session
    /// URLs on port 443 only if both say so.
    fn record(&self, on: bool, port_443: Port443) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = State { on, port_443 };
        let port = if on && port_443 == Port443::Dailies {
            CLEAN_URL_PORT
        } else {
            self.proxy_port
        };
        self.url_port.set(port);
    }

    /// Turns clean URLs on or off, before anything is probed: session URLs keep the
    /// proxy's port until [`probe`](Self::probe) finds Dailies on port 443.
    pub(crate) fn set_on(&self, on: bool) {
        self.record(on, Port443::Unchecked);
    }

    /// Probes port 443 and records who answers. With `settle`, waits a moment for launchd
    /// to answer there, as right after the `LaunchAgent` is registered.
    pub(crate) async fn probe(&self, certificates: &Certificates, settle: bool) -> Port443 {
        let deadline = tokio::time::Instant::now() + SETTLE_TIMEOUT;
        let found = loop {
            let found = probe(self.options.https_port, certificates).await;
            if !settle || found != Port443::Nothing || tokio::time::Instant::now() >= deadline {
                break found;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };
        let on = self.is_on();
        self.record(on, found);
        found
    }

    /// Starts the resolver, unless it runs. Fails when its port is taken.
    pub(crate) async fn start_resolver(&self) -> io::Result<SocketAddr> {
        if let Some(addr) = self.resolver_addr() {
            return Ok(addr);
        }
        let resolver = Resolver::bind(self.resolver_port()).await?;
        let addr = resolver.local_addr();
        let mut running = self.resolver.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(running) = running.as_ref() {
            // Another call started it meanwhile; this one's socket closes as it drops.
            return Ok(running.addr);
        }
        *running = Some(Running {
            addr,
            task: tokio::spawn(resolver.run()),
        });
        info!(%addr, "the clean URLs resolver is running");
        Ok(addr)
    }

    /// Stops the resolver, if it runs.
    pub(crate) fn stop_resolver(&self) {
        let running = self
            .resolver
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(running) = running {
            running.task.abort();
            info!("stopped the clean URLs resolver");
        }
    }

    /// Where the resolver answers, while it runs.
    pub(crate) fn resolver_addr(&self) -> Option<SocketAddr> {
        self.resolver
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|running| running.addr)
    }

    /// Whether the system resolves names under `localhost` to loopback, as clean URLs need.
    pub(crate) async fn resolves(&self) -> bool {
        let lookup = self.options.lookup;
        let looked_up = tokio::time::timeout(
            CHECK_TIMEOUT,
            tokio::task::spawn_blocking(move || lookup(CHECK_NAME)),
        )
        .await;
        match looked_up {
            Ok(Ok(Ok(addresses))) => {
                !addresses.is_empty() && addresses.iter().all(IpAddr::is_loopback)
            }
            Ok(Ok(Err(error))) => {
                debug!(%error, name = CHECK_NAME, "the system doesn't resolve *.localhost");
                false
            }
            Ok(Err(_)) | Err(_) => false,
        }
    }

    /// The tool whose nginx config claims port 443, and the file that does, if any.
    pub(crate) async fn claimed_443(&self) -> Option<(String, PathBuf)> {
        let configs = self.options.web_server_configs.clone();
        tokio::task::spawn_blocking(move || {
            configs
                .iter()
                .find_map(|(tool, dir)| claiming_443(dir).map(|file| (tool.clone(), file)))
        })
        .await
        .ok()
        .flatten()
    }

    /// Writes `home` to the home pointer, so the relay serves this host.
    pub(crate) async fn point_relay_at(&self, home: &Path) -> io::Result<()> {
        let pointer = &self.options.home_pointer;
        if let Some(folder) = pointer.parent() {
            tokio::fs::create_dir_all(folder).await?;
        }
        tokio::fs::write(pointer, format!("{}\n", home.display())).await
    }

    /// Removes the home pointer, if it is there.
    pub(crate) async fn forget_relay_home(&self) -> io::Result<()> {
        match tokio::fs::remove_file(&self.options.home_pointer).await {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Whether the resolver file is there.
    pub(crate) async fn resolver_file_installed(&self) -> bool {
        tokio::fs::try_exists(&self.options.resolver_file)
            .await
            .unwrap_or(false)
    }

    /// The admin command that writes the resolver file, pointing at the resolver's port,
    /// and flushes the DNS cache.
    pub(crate) fn install_command(&self, resolver_port: u16) -> String {
        let file = &self.options.resolver_file;
        let folder = file.parent().unwrap_or(Path::new("/"));
        format!(
            "mkdir -p {folder} && printf 'nameserver {ip}\\nport {resolver_port}\\ntimeout 1\\n' \
             > {file} && {FLUSH}",
            folder = quoted(folder),
            ip = Ipv4Addr::LOCALHOST,
            file = quoted(file),
        )
    }

    /// The admin command that removes the resolver file and flushes the DNS cache.
    pub(crate) fn remove_command(&self) -> String {
        format!(
            "rm -f {file} && {FLUSH}",
            file = quoted(&self.options.resolver_file)
        )
    }
}

/// Flushes macOS's DNS cache, so a lookup that failed before doesn't stay failed.
const FLUSH: &str = "dscacheutil -flushcache && killall -HUP mDNSResponder";

/// `path` quoted for `sh`.
fn quoted(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', r"'\''"))
}

/// Who answers on `127.0.0.1:<port>`: Dailies when a TLS handshake for [`PROBE_HOST`]
/// trusting only Dailies' certificate authority succeeds.
async fn probe(port: u16, certificates: &Certificates) -> Port443 {
    let config = match certificates.probe_config() {
        Ok(config) => config,
        Err(error) => {
            warn!(error = %crate::api::Chain(&error), "could not probe port 443");
            return Port443::Unchecked;
        }
    };
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let handshake = async {
        let Ok(stream) = TcpStream::connect(address).await else {
            return Port443::Nothing;
        };
        let name = ServerName::try_from(PROBE_HOST).expect("the probe host is a valid name");
        match TlsConnector::from(config).connect(name, stream).await {
            Ok(_) => Port443::Dailies,
            Err(error) => {
                debug!(%error, port, "another program answers on the clean URLs port");
                Port443::Other
            }
        }
    };
    tokio::time::timeout(CHECK_TIMEOUT, handshake)
        .await
        .unwrap_or(Port443::Other)
}

/// The first file under `dir` whose nginx config listens on port 443, if any.
fn claiming_443(dir: &Path) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    files.into_iter().find(|file| {
        fs::read_to_string(file).is_ok_and(|config| config.lines().any(listens_on_443))
    })
}

/// Whether the nginx config line is a `listen` on port 443: `listen 443 ssl;`,
/// `listen 127.0.0.1:443 ssl http2;`, `listen [::1]:443;`.
fn listens_on_443(line: &str) -> bool {
    let mut words = line.split_whitespace();
    if words.next() != Some("listen") {
        return false;
    }
    words.next().is_some_and(|address| {
        let address = address.trim_end_matches(';');
        let port = address.rsplit_once(':').map_or(address, |(_, port)| port);
        port == "443"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listen_on_port_443_claims_it() {
        for line in [
            "listen 443 ssl;",
            "    listen 127.0.0.1:443 ssl http2;",
            "listen [::1]:443;",
        ] {
            assert!(listens_on_443(line), "{line}");
        }
        for line in [
            "listen 127.0.0.1:80;",
            "listen 4430;",
            "# listen 443 ssl;",
            "server_name shop.test;",
        ] {
            assert!(!listens_on_443(line), "{line}");
        }
    }

    #[test]
    fn a_config_folder_claims_443_by_its_first_file_that_listens_there() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("a.test"),
            "server {\n  listen 127.0.0.1:80;\n}\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("b.test"),
            "server {\n  listen 127.0.0.1:443 ssl http2;\n}\n",
        )
        .unwrap();

        assert_eq!(claiming_443(dir.path()), Some(dir.path().join("b.test")));
        assert_eq!(claiming_443(&dir.path().join("missing")), None);
    }

    #[test]
    fn the_admin_commands_write_and_remove_the_resolver_file_and_flush_the_cache() {
        let options = CleanUrlsOptions {
            resolver_file: PathBuf::from("/etc/resolver/localhost"),
            ..CleanUrlsOptions::system()
        };
        let clean_urls = CleanUrls::new(options, 7443, 7053);

        assert_eq!(
            clean_urls.install_command(7053),
            "mkdir -p '/etc/resolver' && printf 'nameserver 127.0.0.1\\nport 7053\\ntimeout 1\\n' \
             > '/etc/resolver/localhost' && dscacheutil -flushcache && killall -HUP mDNSResponder"
        );
        assert_eq!(
            clean_urls.remove_command(),
            "rm -f '/etc/resolver/localhost' && dscacheutil -flushcache && killall -HUP \
             mDNSResponder"
        );
    }

    #[test]
    fn session_urls_drop_the_port_only_while_clean_urls_are_on_and_dailies_has_port_443() {
        let clean_urls = CleanUrls::new(CleanUrlsOptions::system(), 7443, 7053);
        assert_eq!(clean_urls.url_port(), 7443);

        clean_urls.set_on(true);
        assert_eq!(clean_urls.url_port(), 7443, "not probed yet");
        for (found, port) in [
            (Port443::Dailies, 443),
            (Port443::Nothing, 7443),
            (Port443::Other, 7443),
        ] {
            clean_urls.record(true, found);
            assert_eq!(clean_urls.url_port(), port, "{found:?}");
        }

        clean_urls.record(true, Port443::Dailies);
        clean_urls.set_on(false);
        assert_eq!(clean_urls.url_port(), 7443);
    }
}
