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
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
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

    /// Starts `dailies serve` with the proxy on a free port, and waits until it answers.
    pub fn serve(&self) -> Serve {
        let started = SERVES_STARTED.fetch_add(1, Ordering::Relaxed);
        let log = self.dir.path().join(format!("serve-{started}.log"));
        let child = self
            .command(&["serve", "--proxy-port", "0"])
            .stdout(Stdio::null())
            .stderr(File::create(&log).unwrap())
            .spawn()
            .unwrap();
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

/// An HTTP response, its body decoded.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub body: String,
}

/// `GET /` to `addr` with the `Host` header `host`, as `curl -H 'Host: …'` sends it.
pub fn get(addr: SocketAddr, host: &str) -> Response {
    let mut stream = TcpStream::connect(addr).unwrap();
    write!(
        stream,
        "GET / HTTP/1.1\r\nhost: {host}\r\nconnection: close\r\n\r\n"
    )
    .unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("not an HTTP response: {raw:?}"));
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("no status in {head:?}"));
    let chunked = head
        .lines()
        .any(|line| line.eq_ignore_ascii_case("transfer-encoding: chunked"));
    let body = if chunked {
        dechunk(body)
    } else {
        body.to_owned()
    };
    Response { status, body }
}

/// Decodes a `transfer-encoding: chunked` body.
fn dechunk(mut body: &str) -> String {
    let mut decoded = String::new();
    loop {
        let (size, rest) = body.split_once("\r\n").unwrap();
        let size = usize::from_str_radix(size.trim(), 16).unwrap();
        if size == 0 {
            return decoded;
        }
        decoded.push_str(&rest[..size]);
        body = &rest[size + 2..];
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
    assert!(stderr(&sandbox.dailies(&["session", "list"])).contains("run `dailies serve` first"));
    let _restarted = sandbox.serve();
}
