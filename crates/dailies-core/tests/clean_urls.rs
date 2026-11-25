//! The session URL port and clean URLs (EN-6, ADR-0014): the port the proxy binds, the one
//! rule every session URL follows, sessions following the mode when they next start, the
//! resolver, and the checks the setup makes. Port 443 is played by a free port, with the
//! core's own relay on it where Dailies' `LaunchAgent` would be.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use dailies_core::api::{ErrorKind, SessionChoices};
use dailies_core::clean_urls::CleanUrlsOptions;
use dailies_core::host::{Host, HostOptions, LoginShell};
use dailies_core::view_models::{Port443View, SessionView};
use support::{
    TestHost, add_php_app, clean_urls_options, free_port, project, resolves_nothing, start_relay,
    wait_for_file, write,
};
use tempfile::TempDir;

/// A host on a new home in `dir`, run with `clean_urls`.
async fn host_with(dir: TempDir, clean_urls: CleanUrlsOptions) -> TestHost {
    let host = Host::start(HostOptions {
        clean_urls,
        ..support::options(&dir.path().join("home"))
    })
    .await
    .unwrap();
    TestHost { host, dir }
}

/// A host whose "port 443" is a relay to it, as Dailies' `LaunchAgent` is.
async fn host_with_agent() -> (TestHost, CleanUrlsOptions) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let options = clean_urls_options(&home, start_relay(&home));
    (host_with(dir, options.clone()).await, options)
}

/// Stops `host`, then starts a new one on its home with `proxy_port` (`None` for the
/// setting) and `clean_urls`, and waits until it has restored the running sessions.
async fn restart(
    host: TestHost,
    proxy_port: Option<u16>,
    clean_urls: CleanUrlsOptions,
) -> TestHost {
    let TestHost { host, dir } = host;
    host.shutdown().await;
    let mut host = Host::start(HostOptions {
        proxy_port,
        clean_urls,
        ..support::options(&dir.path().join("home"))
    })
    .await
    .unwrap();
    host.restored().await;
    TestHost { host, dir }
}

/// Turns clean URLs on as the app does once its part succeeds.
async fn turn_on(host: &TestHost) {
    host.core().prepare_clean_urls().await.unwrap();
    host.core().finish_clean_urls().await.unwrap();
}

/// The project `name`, a PHP app whose `.env` gets values built from the session URL and
/// the proxy port, and others, and whose `urls` process writes its `DAILIES_URL` to
/// `urls.txt` each time it starts. Each test names its own, so their ports don't clash.
async fn shop(host: &TestHost, name: &str) -> PathBuf {
    let repo = project(
        host,
        name,
        &[".env", "urls.txt"],
        "[processes]\nweb = \"php -S 127.0.0.1:{{ports.web}} -t public\"\n",
    )
    .await;
    add_php_app(
        &repo,
        "urls = \"echo $DAILIES_URL >> urls.txt; exec sleep 60\"\n\n[copy]\nfiles = [\".env\"]\n\n\
         [env.set]\nAPP_URL = \"{{url}}\"\nASSET_URL = \"{{url}}/assets\"\n\
         SESSION_DOMAIN = \"{{domain}}\"\n\
         SANCTUM_STATEFUL_DOMAINS = \"{{domain}}:{{proxy_port}}\"\nAPP_NAME = \"{{session}}\"\n",
    );
    write(
        &repo.join(".env"),
        "APP_NAME=shop\nAPP_URL=http://localhost\nASSET_URL=\nSESSION_DOMAIN=null\n\
         SANCTUM_STATEFUL_DOMAINS=\nDB_DATABASE=shop\n",
    );
    repo
}

async fn create(host: &TestHost, project: &str) -> SessionView {
    host.core()
        .create_session(project, "feat-x", &SessionChoices::default())
        .await
        .unwrap()
}

/// The worktree session `<project>/feat-x`'s env file.
fn env_file(session: &SessionView) -> String {
    fs::read_to_string(session.worktree.as_deref().unwrap().join(".env")).unwrap()
}

/// The `DAILIES_URL` the `urls` process got the last time it started, once it has started
/// `starts` times.
async fn last_dailies_url(session: &SessionView, starts: usize) -> String {
    let file = session.worktree.as_deref().unwrap().join("urls.txt");
    for _ in 0..200 {
        let text = fs::read_to_string(&file).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        if lines.len() >= starts {
            return lines[starts - 1].to_owned();
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the urls process didn't start {starts} times");
}

/// The env file the session `feat-x` of `project` gets with its session URL `url`.
fn shop_env(project: &str, url: &str, sanctum_port: u16) -> String {
    format!(
        "APP_NAME=feat-x\nAPP_URL={url}\nASSET_URL={url}/assets\n\
         SESSION_DOMAIN=feat-x.{project}.localhost\n\
         SANCTUM_STATEFUL_DOMAINS=feat-x.{project}.localhost:{sanctum_port}\nDB_DATABASE=shop\n"
    )
}

#[tokio::test]
async fn the_session_url_port_defaults_to_7443_and_the_host_binds_the_stored_one_when_it_starts() {
    let host = TestHost::start().await;
    let bound = host.host.proxy_addr().port();
    let defaults = host.core().settings().await.unwrap();
    assert_eq!(defaults.session_url_port, 7443);
    assert!(!defaults.clean_urls);
    let port = free_port();

    let changed = host.core().set_session_url_port(port).await.unwrap();

    assert_eq!(changed.session_url_port, port);
    assert_eq!(
        changed.proxy_port, bound,
        "it applies when the host next starts"
    );
    let options = clean_urls_options(&host.home(), free_port());
    let host = restart(host, None, options).await;
    assert_eq!(host.host.proxy_addr().port(), port);
    let settings = host.core().settings().await.unwrap();
    assert_eq!(
        (settings.session_url_port, settings.proxy_port),
        (port, port)
    );
}

#[tokio::test]
async fn a_proxy_port_given_to_the_host_overrides_the_stored_one_for_that_run() {
    let host = TestHost::start().await;
    let (stored, given) = (free_port(), free_port());
    host.core().set_session_url_port(stored).await.unwrap();

    let options = clean_urls_options(&host.home(), free_port());
    let host = restart(host, Some(given), options).await;

    assert_eq!(host.host.proxy_addr().port(), given);
    let settings = host.core().settings().await.unwrap();
    assert_eq!(
        (settings.session_url_port, settings.proxy_port),
        (stored, given)
    );
}

#[tokio::test]
async fn a_session_url_port_only_an_admin_or_nobody_can_listen_on_is_refused() {
    let host = TestHost::start().await;
    let taken = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let taken = taken.local_addr().unwrap().port();

    let privileged = host.core().set_session_url_port(443).await.unwrap_err();
    let in_use = host.core().set_session_url_port(taken).await.unwrap_err();

    assert_eq!(privileged.kind, ErrorKind::Invalid);
    assert!(
        privileged.message.contains("1024"),
        "{}",
        privileged.message
    );
    assert_eq!(in_use.kind, ErrorKind::Conflict);
    assert!(
        in_use.message.contains(&taken.to_string()),
        "{}",
        in_use.message
    );
    assert_eq!(host.core().settings().await.unwrap().session_url_port, 7443);
}

#[tokio::test]
async fn with_clean_urls_on_session_urls_have_no_port_and_the_url_with_it_still_works() {
    let (host, options) = host_with_agent().await;
    shop(&host, "shop").await;
    let created = create(&host, "shop").await;
    let port = host.host.proxy_addr().port();
    assert_eq!(
        created.url.as_deref(),
        Some(format!("https://feat-x.shop.localhost:{port}").as_str())
    );

    turn_on(&host).await;

    let view = host.core().clean_urls().await.unwrap();
    assert!(view.on);
    assert_eq!(view.port_443, Port443View::Dailies);
    assert_eq!(view.problem, None);
    assert_eq!(view.url_pattern, "https://<session>.<project>.localhost");
    assert_eq!(view.example_url, "https://feature-x.shop.localhost");
    assert!(host.core().settings().await.unwrap().clean_urls);
    let shown = host.core().session("shop/feat-x").await.unwrap();
    assert_eq!(shown.url.as_deref(), Some("https://feat-x.shop.localhost"));
    let through_agent = SocketAddr::from((Ipv4Addr::LOCALHOST, options.https_port));
    let response = host
        .try_get_at(through_agent, "feat-x.shop.localhost", "/")
        .await
        .unwrap();
    assert!(response.contains("served from"), "{response}");
    let with_port = host.get(&format!("feat-x.shop.localhost:{port}")).await;
    assert!(with_port.contains("served from"), "{with_port}");

    let off = host.core().turn_off_clean_urls().await.unwrap();

    assert!(!off.on);
    assert_eq!(
        off.url_pattern,
        format!("https://<session>.<project>.localhost:{port}")
    );
    let shown = host.core().session("shop/feat-x").await.unwrap();
    assert_eq!(
        shown.url.as_deref(),
        Some(format!("https://feat-x.shop.localhost:{port}").as_str())
    );
}

#[tokio::test]
async fn opening_a_session_with_clean_urls_on_opens_its_url_without_the_port() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let opened = dir.path().join("opened.txt");
    let browser = dir.path().join("browser");
    fs::write(
        &browser,
        format!("#!/bin/sh\necho \"$1\" > '{}'\n", opened.display()),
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
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(script, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let options = clean_urls_options(&home, start_relay(&home));
    let host = Host::start(HostOptions {
        login_shell: Some(LoginShell::new(shell)),
        clean_urls: options,
        ..support::options(&home)
    })
    .await
    .unwrap();
    let host = TestHost { host, dir };
    shop(&host, "opened").await;
    create(&host, "opened").await;
    turn_on(&host).await;

    host.core().open_session("opened/feat-x").await.unwrap();

    assert_eq!(
        wait_for_file(&opened).await,
        "https://feat-x.opened.localhost\n"
    );
}

#[tokio::test]
async fn a_session_started_again_follows_clean_urls_in_its_env_file_and_variables() {
    let (host, _options) = host_with_agent().await;
    shop(&host, "follows").await;
    let created = create(&host, "follows").await;
    let port = host.host.proxy_addr().port();
    let with_port = format!("https://feat-x.follows.localhost:{port}");
    assert_eq!(env_file(&created), shop_env("follows", &with_port, port));
    assert_eq!(last_dailies_url(&created, 1).await, with_port);
    host.core().stop_session("follows/feat-x").await.unwrap();
    turn_on(&host).await;
    assert_eq!(
        env_file(&created),
        shop_env("follows", &with_port, port),
        "a session that isn't started keeps its values"
    );

    host.core().start_session("follows/feat-x").await.unwrap();

    let clean = "https://feat-x.follows.localhost";
    assert_eq!(env_file(&created), shop_env("follows", clean, 443));
    assert_eq!(last_dailies_url(&created, 2).await, clean);

    host.core().stop_session("follows/feat-x").await.unwrap();
    host.core().turn_off_clean_urls().await.unwrap();
    let edited = env_file(&created).replace("APP_NAME=feat-x", "APP_NAME=edited");
    fs::write(created.worktree.as_deref().unwrap().join(".env"), &edited).unwrap();
    host.core().start_session("follows/feat-x").await.unwrap();

    assert_eq!(
        env_file(&created),
        shop_env("follows", &with_port, port).replace("APP_NAME=feat-x", "APP_NAME=edited"),
        "only the values built from the URL or the proxy port are rewritten"
    );
    assert_eq!(last_dailies_url(&created, 3).await, with_port);
}

#[tokio::test]
async fn restoring_sessions_after_the_port_changed_rewrites_their_url_values() {
    let host = TestHost::start().await;
    shop(&host, "restore").await;
    let created = create(&host, "restore").await;
    last_dailies_url(&created, 1).await;
    let port = free_port();
    host.core().set_session_url_port(port).await.unwrap();

    let options = clean_urls_options(&host.home(), free_port());
    let host = restart(host, None, options).await;

    let url = format!("https://feat-x.restore.localhost:{port}");
    assert_eq!(env_file(&created), shop_env("restore", &url, port));
    assert_eq!(last_dailies_url(&created, 2).await, url);
    let restored = host.core().session("restore/feat-x").await.unwrap();
    assert_eq!(restored.url.as_deref(), Some(url.as_str()));
}

#[tokio::test]
async fn clean_urls_stay_on_when_the_host_starts_again_and_restored_sessions_follow() {
    let (host, options) = host_with_agent().await;
    shop(&host, "resume").await;
    let created = create(&host, "resume").await;
    last_dailies_url(&created, 1).await;
    turn_on(&host).await;

    let host = restart(host, Some(0), options).await;

    let view = host.core().clean_urls().await.unwrap();
    assert!(view.on);
    assert_eq!(view.port_443, Port443View::Dailies);
    assert!(view.resolver_port.is_some(), "the resolver runs again");
    let clean = "https://feat-x.resume.localhost";
    assert_eq!(env_file(&created), shop_env("resume", clean, 443));
    assert_eq!(last_dailies_url(&created, 2).await, clean);
}

/// Safari is listed only on macOS.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn while_clean_urls_are_on_safari_no_longer_needs_them() {
    let (host, _options) = host_with_agent().await;
    let safari_needs = |browsers: Vec<dailies_core::view_models::BrowserView>| {
        browsers
            .into_iter()
            .find(|browser| browser.key == "safari")
            .unwrap()
            .needs_clean_urls
    };
    assert!(safari_needs(host.core().browsers().await.unwrap()));

    turn_on(&host).await;

    assert!(!safari_needs(host.core().browsers().await.unwrap()));
}

/// Asks the resolver at `port` for the A record of `name`; returns the response's rcode and
/// the address in its answer, if any.
async fn query(port: u16, name: &str) -> (u8, Option<Ipv4Addr>) {
    let mut message = vec![0xab, 0xcd, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in name.split('.') {
        message.push(u8::try_from(label.len()).unwrap());
        message.extend_from_slice(label.as_bytes());
    }
    message.extend_from_slice(&[0, 0, 1, 0, 1]);
    let socket = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    socket
        .send_to(&message, (Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let mut buffer = [0_u8; 512];
    let (length, _) = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        socket.recv_from(&mut buffer),
    )
    .await
    .unwrap()
    .unwrap();
    let response = &buffer[..length];
    assert_eq!(&response[..2], [0xab, 0xcd]);
    let answers = u16::from_be_bytes([response[6], response[7]]);
    let address = (answers == 1).then(|| {
        let ip = &response[length - 4..];
        Ipv4Addr::new(ip[0], ip[1], ip[2], ip[3])
    });
    (response[3] & 0x0f, address)
}

#[tokio::test]
async fn the_resolver_answers_names_under_localhost_on_loopback_and_nothing_else() {
    let (host, _options) = host_with_agent().await;
    assert_eq!(host.core().clean_urls().await.unwrap().resolver_port, None);

    turn_on(&host).await;

    let port = host
        .core()
        .clean_urls()
        .await
        .unwrap()
        .resolver_port
        .unwrap();
    assert_eq!(
        query(port, "feat-x.shop.localhost").await,
        (0, Some(Ipv4Addr::LOCALHOST))
    );
    assert_eq!(query(port, "example.com").await, (5, None));
    host.core().turn_off_clean_urls().await.unwrap();
    assert_eq!(host.core().clean_urls().await.unwrap().resolver_port, None);
}

#[tokio::test]
async fn while_another_program_answers_on_port_443_names_still_resolve_and_urls_keep_the_port() {
    let other = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let https_port = other.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            if let Ok((mut stream, _)) = other.accept().await {
                use tokio::io::AsyncWriteExt;
                let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
            }
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let options = clean_urls_options(&dir.path().join("home"), https_port);
    let host = host_with(dir, options).await;

    let prepared = host.core().prepare_clean_urls().await.unwrap();
    let finished = host.core().finish_clean_urls().await.unwrap();

    assert_eq!(prepared.port_443, Port443View::Other);
    assert!(!prepared.take_port_443, "the app leaves port 443 alone");
    assert!(
        prepared.resolver_port.is_some(),
        "resolution is set up anyway"
    );
    assert!(finished.on);
    assert!(finished.resolves);
    let port = host.host.proxy_addr().port();
    assert_eq!(
        finished.url_pattern,
        format!("https://<session>.<project>.localhost:{port}")
    );
    let problem = finished.problem.unwrap();
    assert!(
        problem.starts_with("Another program answers on port 443"),
        "{problem}"
    );
    assert!(problem.contains(&port.to_string()), "{problem}");
}

#[tokio::test]
async fn while_valets_config_claims_port_443_dailies_leaves_it_and_names_still_resolve() {
    let dir = tempfile::tempdir().unwrap();
    let valet = dir.path().join("valet/Nginx");
    write(
        &valet.join("shop.test"),
        "server {\n    listen 127.0.0.1:443 ssl http2;\n}\n",
    );
    let options = CleanUrlsOptions {
        web_server_configs: vec![("Valet".to_owned(), valet.clone())],
        ..clean_urls_options(&dir.path().join("home"), free_port())
    };
    let host = host_with(dir, options).await;

    let prepared = host.core().prepare_clean_urls().await.unwrap();
    let finished = host.core().finish_clean_urls().await.unwrap();

    assert_eq!(prepared.port_443, Port443View::Nothing);
    assert!(
        !prepared.take_port_443,
        "Valet's stopped nginx keeps port 443"
    );
    assert!(finished.on);
    let problem = finished.problem.unwrap();
    assert!(
        problem.starts_with("Valet's nginx serves port 443"),
        "{problem}"
    );
    assert!(
        problem.contains(&valet.join("shop.test").display().to_string()),
        "{problem}"
    );
}

#[tokio::test]
async fn where_nothing_holds_port_443_dailies_may_take_it() {
    let (host, _options) = host_with_agent().await;

    let prepared = host.core().prepare_clean_urls().await.unwrap();

    assert_eq!(
        prepared.port_443,
        Port443View::Dailies,
        "the relay answers already"
    );
    assert!(prepared.take_port_443);
    let dir = tempfile::tempdir().unwrap();
    let options = clean_urls_options(&dir.path().join("home"), free_port());
    let free = host_with(dir, options).await;
    let prepared = free.core().prepare_clean_urls().await.unwrap();
    assert_eq!(prepared.port_443, Port443View::Nothing);
    assert!(prepared.take_port_443);
}

#[tokio::test]
async fn finishing_is_refused_while_names_dont_resolve_and_clean_urls_stay_off() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let options = CleanUrlsOptions {
        lookup: resolves_nothing,
        ..clean_urls_options(&home, start_relay(&home))
    };
    let resolver_file = options.resolver_file.clone();
    let host = host_with(dir, options).await;

    let prepared = host.core().prepare_clean_urls().await.unwrap();
    let refused = host.core().finish_clean_urls().await.unwrap_err();

    let resolver_port = prepared.resolver_port.unwrap();
    assert_eq!(
        prepared.install_command,
        Some(format!(
            "mkdir -p '{}' && printf 'nameserver 127.0.0.1\\nport {resolver_port}\\ntimeout 1\\n' \
             > '{}' && dscacheutil -flushcache && killall -HUP mDNSResponder",
            resolver_file.parent().unwrap().display(),
            resolver_file.display()
        )),
        "the admin command points the system at the resolver"
    );
    assert_eq!(refused.kind, ErrorKind::Failed);
    assert!(
        refused.message.contains("*.localhost"),
        "{}",
        refused.message
    );
    let view = host.core().clean_urls().await.unwrap();
    assert!(!view.on);
    assert_eq!(view.resolver_port, None, "the resolver stopped");
    assert!(!host.core().settings().await.unwrap().clean_urls);
}

#[tokio::test]
async fn cancelling_the_setup_stops_the_resolver_and_leaves_clean_urls_off() {
    let (host, _options) = host_with_agent().await;
    let prepared = host.core().prepare_clean_urls().await.unwrap();
    assert!(prepared.resolver_port.is_some());
    assert_eq!(
        prepared.install_command, None,
        "names already resolve, as on macOS 26"
    );

    let cancelled = host.core().cancel_clean_urls().await.unwrap();

    assert!(!cancelled.on);
    assert_eq!(cancelled.resolver_port, None);
}

#[tokio::test]
async fn turning_off_is_refused_while_the_resolver_file_is_still_there() {
    let (host, options) = host_with_agent().await;
    turn_on(&host).await;
    write(&options.resolver_file, "nameserver 127.0.0.1\nport 7053\n");
    let view = host.core().clean_urls().await.unwrap();
    let remove = view.remove_command.unwrap();
    assert!(
        remove.starts_with(&format!("rm -f '{}'", options.resolver_file.display())),
        "{remove}"
    );

    let refused = host.core().turn_off_clean_urls().await.unwrap_err();

    assert_eq!(refused.kind, ErrorKind::Conflict);
    assert!(host.core().settings().await.unwrap().clean_urls);
    fs::remove_file(&options.resolver_file).unwrap();
    let off = host.core().turn_off_clean_urls().await.unwrap();
    assert!(!off.on);
    assert!(!host.core().settings().await.unwrap().clean_urls);
}

#[tokio::test]
async fn while_nothing_answers_on_port_443_session_urls_keep_the_port_and_the_view_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let options = clean_urls_options(&dir.path().join("home"), free_port());
    let host = host_with(dir, options).await;
    shop(&host, "noagent").await;
    create(&host, "noagent").await;

    turn_on(&host).await;

    let port = host.host.proxy_addr().port();
    let view = host.core().clean_urls().await.unwrap();
    assert!(view.on, "names resolve, so clean URLs are on");
    assert_eq!(view.port_443, Port443View::Nothing);
    let problem = view.problem.unwrap();
    assert!(problem.contains("Login Items"), "{problem}");
    assert!(problem.contains(&port.to_string()), "{problem}");
    let shown = host.core().session("noagent/feat-x").await.unwrap();
    assert_eq!(
        shown.url.as_deref(),
        Some(format!("https://feat-x.noagent.localhost:{port}").as_str())
    );
}

#[tokio::test]
async fn the_proxy_also_serves_on_ipv6_loopback_which_macos_26_resolves_localhost_to() {
    if std::net::TcpListener::bind((std::net::Ipv6Addr::LOCALHOST, 0)).is_err() {
        eprintln!("skipped: this machine has no IPv6 loopback");
        return;
    }
    let host = TestHost::start().await;
    shop(&host, "ipv6").await;
    create(&host, "ipv6").await;
    let port = host.host.proxy_addr().port();

    let response = host
        .try_get_at(
            SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, port)),
            "feat-x.ipv6.localhost",
            "/",
        )
        .await
        .unwrap();

    assert!(response.contains("served from"), "{response}");
}

#[tokio::test]
async fn restarting_a_running_session_follows_clean_urls_in_its_env_file_and_variables() {
    let (host, _options) = host_with_agent().await;
    shop(&host, "restart").await;
    let created = create(&host, "restart").await;
    let port = host.host.proxy_addr().port();
    last_dailies_url(&created, 1).await;
    turn_on(&host).await;

    host.core().restart("restart/feat-x", None).await.unwrap();

    let clean = "https://feat-x.restart.localhost";
    assert_eq!(env_file(&created), shop_env("restart", clean, 443));
    assert_eq!(last_dailies_url(&created, 2).await, clean);

    host.core().turn_off_clean_urls().await.unwrap();
    host.core()
        .restart("restart/feat-x", Some("urls"))
        .await
        .unwrap();

    let with_port = format!("https://feat-x.restart.localhost:{port}");
    assert_eq!(env_file(&created), shop_env("restart", &with_port, port));
    assert_eq!(last_dailies_url(&created, 3).await, with_port);
}

#[tokio::test]
async fn while_clean_urls_are_on_the_relay_finds_the_hosts_home_however_it_was_set() {
    let (host, options) = host_with_agent().await;
    assert!(!options.home_pointer.exists());

    turn_on(&host).await;

    let home = dailies_core::relay::home(&options.home_pointer).unwrap();
    assert_eq!(home.root(), host.home());
    host.core().turn_off_clean_urls().await.unwrap();
    assert!(
        !options.home_pointer.exists(),
        "the pointer goes with clean URLs"
    );
}

/// A UDP port nothing listens on right now.
fn free_udp_port() -> u16 {
    std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[tokio::test]
async fn the_resolver_port_defaults_to_7053_and_changes_while_clean_urls_are_off() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let options = CleanUrlsOptions {
        lookup: resolves_nothing,
        ..clean_urls_options(&home, start_relay(&home))
    };
    let host = host_with(dir, options).await;
    assert_eq!(host.core().settings().await.unwrap().resolver_port, 7053);
    let port = free_udp_port();

    let changed = host.core().set_resolver_port(port).await.unwrap();
    let prepared = host.core().prepare_clean_urls().await.unwrap();

    assert_eq!(changed.resolver_port, port);
    assert_eq!(
        prepared.resolver_port,
        Some(port),
        "the resolver answers there"
    );
    assert!(
        prepared
            .install_command
            .unwrap()
            .contains(&format!("port {port}")),
        "the resolver file names it"
    );
    host.core().cancel_clean_urls().await.unwrap();
    let privileged = host.core().set_resolver_port(53).await.unwrap_err();
    assert_eq!(privileged.kind, ErrorKind::Invalid);
}

#[tokio::test]
async fn the_resolver_port_cant_change_while_clean_urls_are_on() {
    let (host, _options) = host_with_agent().await;
    turn_on(&host).await;

    let refused = host
        .core()
        .set_resolver_port(free_udp_port())
        .await
        .unwrap_err();

    assert_eq!(refused.kind, ErrorKind::Conflict);
    assert!(
        refused.message.contains("turn clean URLs off"),
        "{}",
        refused.message
    );
    assert_eq!(host.core().settings().await.unwrap().resolver_port, 7053);
}
