//! Runs the real `dailies` binary against a temporary `DAILIES_HOME`, so no test touches
//! `~/.dailies`, with small git repositories as projects.

#![allow(
    dead_code,
    reason = "each test file uses a different part of the support module"
)]
#![allow(
    clippy::unwrap_used,
    clippy::print_stderr,
    reason = "test helpers panic and print like tests do; clippy counts only #[test] code"
)]

use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

pub use nix::sys::signal::Signal;
use nix::sys::signal::kill;
use nix::unistd::Pid;
use tempfile::TempDir;

/// A temporary directory holding a `DAILIES_HOME` and the test's repositories.
pub struct Sandbox {
    dir: TempDir,
}

impl Sandbox {
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    /// The sandbox's own folder, for test files outside `DAILIES_HOME`.
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// The `DAILIES_HOME` every command of this sandbox uses.
    pub fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    /// `dailies <args>`, run to completion.
    pub fn dailies(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// `dailies <args>` with `input` on stdin, run to completion.
    pub fn dailies_with_input(&self, args: &[&str], input: &str) -> Output {
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    /// `dailies <args>`, not started yet. Git's user and system config are left out, so a
    /// developer's settings and hooks can't change what Dailies' git commands do.
    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_dailies"));
        command
            .args(args)
            .env("DAILIES_HOME", self.home())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("RUST_LOG");
        command
    }

    /// Starts `dailies serve` with its ports picked free, and waits until it answers.
    pub fn serve(&self) -> Serve {
        self.serve_with(|_| {})
    }

    /// [`serve`](Self::serve), with `configure` adding to the command first, such as
    /// environment variables for the host.
    pub fn serve_with(&self, configure: impl FnOnce(&mut Command)) -> Serve {
        let started = SERVES_STARTED.fetch_add(1, Ordering::Relaxed);
        let log = self.dir.path().join(format!("serve-{started}.log"));
        let mut command = self.command(&["serve", "--proxy-port", "0", "--http-port", "0"]);
        command
            .stdout(Stdio::null())
            .stderr(File::create(&log).unwrap());
        configure(&mut command);
        let child = command.spawn().unwrap();
        let serve = Serve { child, log };
        let deadline = Instant::now() + Duration::from_secs(10);
        while !self.dailies(&["session", "list"]).status.success() {
            assert!(
                Instant::now() < deadline,
                "dailies serve never answered:\n{}",
                serve.log()
            );
            thread::sleep(Duration::from_millis(50));
        }
        serve
    }

    /// A new git repository in a folder named `folder`, on branch `main` with one commit.
    pub fn repo(&self, folder: &str) -> PathBuf {
        let path = self.dir.path().join("repos").join(folder);
        fs::create_dir_all(&path).unwrap();
        git(&path, &["init", "--quiet", "--initial-branch=main"]);
        fs::write(path.join("README.md"), "# fixture\n").unwrap();
        commit_all(&path);
        path.canonicalize().unwrap()
    }
}

/// Numbers each `serve` log, so a test that restarts the host keeps both.
static SERVES_STARTED: AtomicUsize = AtomicUsize::new(0);

/// A running `dailies serve`. Dropping it stops it as Ctrl-C would, so its session
/// processes stop too.
pub struct Serve {
    child: Child,
    log: PathBuf,
}

impl Serve {
    pub fn pid(&self) -> i32 {
        i32::try_from(self.child.id()).unwrap()
    }

    /// What `serve` has logged so far.
    pub fn log(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }

    /// Sends SIGTERM and waits for `serve` to exit.
    pub fn stop(&mut self) -> std::process::ExitStatus {
        self.stop_with(Signal::SIGTERM)
    }

    /// Sends `signal` and waits for `serve` to exit.
    pub fn stop_with(&mut self, signal: Signal) -> std::process::ExitStatus {
        if let Ok(Some(status)) = self.child.try_wait() {
            return status;
        }
        kill(Pid::from_raw(self.pid()), signal).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            if Instant::now() > deadline {
                self.child.kill().unwrap();
                panic!("dailies serve ignored {signal}:\n{}", self.log());
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        if !thread::panicking() {
            self.stop();
        } else if self.child.try_wait().ok().flatten().is_none() {
            let _ = kill(Pid::from_raw(self.pid()), Signal::SIGTERM);
            eprintln!("dailies serve log:\n{}", self.log());
        }
    }
}

/// Runs git in `repo` with the user's and system's config left out.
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

/// Writes `contents` to `relative` inside `repo`, creating folders as needed.
pub fn write(repo: &Path, relative: &str, contents: &str) {
    let path = repo.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

pub fn commit_all(repo: &Path) {
    git(repo, &["add", "--all"]);
    git(repo, &["commit", "--quiet", "--message", "fixture"]);
}

/// `git status` of `repo`, untracked files and the branch included.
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

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Asserts that `output` is a success, showing its output when it isn't.
pub fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "{}\nstdout: {}\nstderr: {}",
        output.status,
        stdout(output),
        stderr(output)
    );
}

impl Sandbox {
    /// The certificate authority's certificate, which `dailies trust` gets the OS to trust,
    /// at the canonical path the host reports. The host has to have started once.
    pub fn ca_certificate(&self) -> PathBuf {
        self.home().canonicalize().unwrap().join("ca/ca.crt")
    }

    /// `curl --cacert <ca.crt> --resolve <host>:<port>:127.0.0.1 <url>`, as the acceptance
    /// criteria run it: trusting only this sandbox's CA, with the session host resolved to
    /// loopback, since macOS doesn't resolve `*.localhost` itself (ADR-0003).
    pub fn curl(&self, url: &str) -> Output {
        let authority = url
            .strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .unwrap_or_else(|| panic!("not an https URL: {url}"));
        let (host, port) = authority.split_once(':').unwrap_or((authority, "443"));
        Command::new("curl")
            .args(["--silent", "--show-error", "--max-time", "10"])
            .arg("--cacert")
            .arg(self.ca_certificate())
            .arg("--resolve")
            .arg(format!("{host}:{port}:127.0.0.1"))
            .arg(url)
            .output()
            .unwrap()
    }
}

/// Panics with a clear message when `php` isn't on `PATH`.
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

/// The fixture from the acceptance criteria: a repository in a folder named `fixture` with
/// `public/index.php` and a `web` process that serves it with PHP's built-in server.
pub fn php_fixture(sandbox: &Sandbox) -> PathBuf {
    require_php();
    let repo = sandbox.repo("fixture");
    write(
        &repo,
        "public/index.php",
        "<?php echo 'Hello from feat-x';\n",
    );
    write(
        &repo,
        ".dailies.toml",
        "[processes]\nweb = \"php -S 127.0.0.1:{{ports.web}} -t public\"\n",
    );
    commit_all(&repo);
    repo
}

/// A stand-in browser for the host's `$BROWSER`, as `(script, opened)`: the script writes
/// the URL it is given to `opened`.
pub fn recording_browser(sandbox: &Sandbox) -> (PathBuf, PathBuf) {
    let script = sandbox.path().join("browser");
    let opened = sandbox.path().join("opened.txt");
    fs::write(
        &script,
        format!("#!/bin/sh\nprintf '%s' \"$1\" > '{}'\n", opened.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    (script, opened)
}

/// Stand-ins for macOS's `osascript` and `open`, put first on the host's `PATH` with
/// [`FakeApps::serve`], so no test opens a real app or depends on which are installed. Only
/// the macOS host asks them; Linux's are [`FakeDesktop`]. `osascript` reports as installed
/// the bundle identifiers in a file the test writes; `open` records its arguments, one per
/// line.
pub struct FakeApps {
    bin: PathBuf,
    installed: PathBuf,
    opened: PathBuf,
}

impl FakeApps {
    /// Apps installed with `bundle_ids`.
    pub fn new(sandbox: &Sandbox, bundle_ids: &[&str]) -> Self {
        let dir = sandbox.path().join("fake-apps");
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let fake = Self {
            installed: dir.join("installed.txt"),
            opened: dir.join("opened.txt"),
            bin,
        };
        fake.install(bundle_ids);
        // Called as `osascript -l JavaScript -e <script> <bundle id>…`.
        let osascript = format!(
            "#!/bin/sh\nshift 4\nfor id; do grep -qxF \"$id\" '{}' && echo \"$id\"; done\nexit 0\n",
            fake.installed.display()
        );
        let open = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n",
            fake.opened.display()
        );
        for (name, script) in [("osascript", osascript), ("open", open)] {
            let path = fake.bin.join(name);
            fs::write(&path, script).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        fake
    }

    /// From now on, exactly the apps with `bundle_ids` are installed.
    pub fn install(&self, bundle_ids: &[&str]) {
        let mut text = bundle_ids.join("\n");
        text.push('\n');
        fs::write(&self.installed, text).unwrap();
    }

    /// From now on, asking which apps are installed fails, as when `osascript` errors or
    /// `LaunchServices` doesn't answer.
    pub fn break_detection(&self) {
        let path = self.bin.join("osascript");
        fs::write(&path, "#!/bin/sh\necho 'execution error' >&2\nexit 1\n").unwrap();
    }

    /// `dailies serve` with these apps first on its `PATH`, and `configure` adding to it.
    pub fn serve(&self, sandbox: &Sandbox, configure: impl FnOnce(&mut Command)) -> Serve {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![self.bin.clone()];
        paths.extend(std::env::split_paths(&path));
        let path = std::env::join_paths(paths).unwrap();
        sandbox.serve_with(|command| {
            command.env("PATH", path).env_remove("BROWSER");
            configure(command);
        })
    }

    /// The arguments `open` was last called with; `None` when it never was.
    pub fn opened(&self) -> Option<Vec<String>> {
        read_lines(&self.opened)
    }
}

/// A stand-in for the Linux desktop's installed applications, used with
/// [`FakeDesktop::serve`] so no test opens a real app or depends on which are installed.
/// The host's XDG data directories are the sandbox's own: one for the user, two for the
/// system, each with an `applications` folder the test puts desktop files in. `gio`, which
/// launches a desktop file, and `xdg-open`, the system's default browser, are first on the
/// host's `PATH` and record their arguments, one per line.
pub struct FakeDesktop {
    bin: PathBuf,
    user: PathBuf,
    usr_local_share: PathBuf,
    usr_share: PathBuf,
    launched: PathBuf,
    xdg_opened: PathBuf,
}

impl FakeDesktop {
    pub fn new(sandbox: &Sandbox) -> Self {
        let dir = sandbox.path().join("fake-desktop");
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let fake = Self {
            user: dir.join("user/share"),
            usr_local_share: dir.join("usr/local/share"),
            usr_share: dir.join("usr/share"),
            launched: dir.join("launched.txt"),
            xdg_opened: dir.join("xdg-opened.txt"),
            bin,
        };
        for (name, record) in [("gio", &fake.launched), ("xdg-open", &fake.xdg_opened)] {
            let path = fake.bin.join(name);
            fs::write(
                &path,
                format!(
                    "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n",
                    record.display()
                ),
            )
            .unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        fake
    }

    /// Installs the app `id` names for the whole system, in `/usr/share`'s stand-in, and
    /// returns its desktop file.
    pub fn install(&self, id: &str) -> PathBuf {
        write_desktop_file(&self.usr_share, id, "")
    }

    /// Writes the desktop file `id` in the user's data directory, with `extra` lines in its
    /// `[Desktop Entry]` group, and returns it.
    pub fn install_for_user(&self, id: &str, extra: &str) -> PathBuf {
        write_desktop_file(&self.user, id, extra)
    }

    /// `dailies serve` with this desktop's data directories and programs, and `configure`
    /// adding to it.
    pub fn serve(&self, sandbox: &Sandbox, configure: impl FnOnce(&mut Command)) -> Serve {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![self.bin.clone()];
        paths.extend(std::env::split_paths(&path));
        let path = std::env::join_paths(paths).unwrap();
        let data_dirs = std::env::join_paths([&self.usr_local_share, &self.usr_share]).unwrap();
        sandbox.serve_with(|command| {
            command
                .env("PATH", path)
                .env("XDG_DATA_HOME", &self.user)
                .env("XDG_DATA_DIRS", data_dirs)
                .env_remove("BROWSER");
            configure(command);
        })
    }

    /// The arguments `gio` was last called with; `None` when it never was.
    pub fn launched(&self) -> Option<Vec<String>> {
        read_lines(&self.launched)
    }

    /// The arguments `xdg-open` was last called with; `None` when it never was.
    pub fn xdg_opened(&self) -> Option<Vec<String>> {
        read_lines(&self.xdg_opened)
    }
}

/// Writes the desktop file `id` in `data_dir`'s `applications` folder.
fn write_desktop_file(data_dir: &Path, id: &str, extra: &str) -> PathBuf {
    let applications = data_dir.join("applications");
    fs::create_dir_all(&applications).unwrap();
    let path = applications.join(id);
    fs::write(
        &path,
        format!("[Desktop Entry]\nType=Application\nName={id}\nExec=true %U\n{extra}"),
    )
    .unwrap();
    path
}

fn read_lines(path: &Path) -> Option<Vec<String>> {
    fs::read_to_string(path)
        .ok()
        .map(|text| text.lines().map(str::to_owned).collect())
}

/// Waits up to ten seconds for `path` to exist with some content, and returns it.
pub fn wait_for_file(path: &Path) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(text) = fs::read_to_string(path)
            && !text.is_empty()
        {
            return text;
        }
        assert!(
            Instant::now() < deadline,
            "{} never appeared",
            path.display()
        );
        thread::sleep(Duration::from_millis(50));
    }
}

/// Whether a process with this id exists.
pub fn process_exists(pid: i32) -> bool {
    kill(Pid::from_raw(pid), None).is_ok()
}

/// Starts `serve` with one session whose process writes its pid, sends `signal` to `serve`,
/// and asserts that `serve` exits cleanly, the process is gone and the host lock is free.
pub fn assert_signal_stops_serve_and_its_sessions(signal: Signal) {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("signal");
    write(
        &repo,
        ".dailies.toml",
        "[processes]\nworker = \"echo $$ > worker.pid; exec sleep 60\"\n",
    );
    commit_all(&repo);
    let mut serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "signal", "feat-x"]));
    let worktree = sandbox
        .home()
        .canonicalize()
        .unwrap()
        .join("worktrees/signal/feat-x");
    let worker: i32 = wait_for_file(&worktree.join("worker.pid"))
        .trim()
        .parse()
        .unwrap();

    let status = serve.stop_with(signal);

    assert!(status.success(), "{signal}: {status}\n{}", serve.log());
    let deadline = Instant::now() + Duration::from_secs(5);
    while process_exists(worker) {
        assert!(
            Instant::now() < deadline,
            "the worker outlived serve after {signal}"
        );
        thread::sleep(Duration::from_millis(50));
    }
    assert!(
        stderr(&sandbox.dailies(&["session", "list"]))
            .contains("open the Dailies app or run `dailies serve`")
    );
    let _restarted = sandbox.serve();
}
