//! `dailies session list` and `dailies session show` print a session's agent state (AG-5),
//! with `(guess)` after a guessed one, which Codex's is until its hooks report.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

use support::{Sandbox, Serve, assert_success, commit_all, stdout, write};

/// An agent that prints nothing and waits until it is stopped, so its state stays what it
/// was at launch.
const SILENT_AGENT: &str = "#!/bin/sh\nexec sleep 600\n";

/// A stand-in Codex that, as Codex does once its first prompt is submitted, runs the
/// command of the hook its `-c` arguments gave it, unescaped from its TOML string, with a
/// `UserPromptSubmit` input, then waits silently until it is stopped.
///
/// The host takes its launch's hook token only once it recorded the launch, a moment after
/// the agent started; the real Codex takes far longer to start up than that. So the
/// stand-in first waits for its hook route to take its token, posting `{}`, which reports
/// nothing.
const HOOKED_CODEX: &str = r#"#!/bin/sh
hook=''
for arg in "$@"; do
  case "$arg" in
    hooks.UserPromptSubmit=*)
      hook=$(printf '%s' "$arg" | sed -n 's/.*command="\(.*\)",timeout=.*/\1/p' |
        sed 's/\\"/"/g; s/\\\\/\\/g')
      ;;
  esac
done
tries=0
until [ "$(curl -s -o /dev/null -w '%{http_code}' -X POST \
  -H "Authorization: Bearer $DAILIES_HOOK_TOKEN" -H 'Content-Type: application/json' \
  --data '{}' "$DAILIES_HOOK_URL")" = 200 ]; do
  tries=$((tries + 1))
  [ "$tries" -lt 200 ] || exit 1
  sleep 0.05
done
printf '{"hook_event_name":"UserPromptSubmit","turn_id":"t1","prompt":"go"}' | sh -c "$hook"
exec sleep 600
"#;

fn script(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A host that finds a silent stand-in `claude` and a hooked stand-in `codex` first on its
/// `PATH`, with the project
/// `shop` and the silent custom agent `fake`.
fn serve_shop(sandbox: &Sandbox) -> Serve {
    let bin = sandbox.path().join("bin");
    script(&bin.join("claude"), SILENT_AGENT);
    script(&bin.join("codex"), HOOKED_CODEX);
    script(&bin.join("fake-agent"), SILENT_AGENT);
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let serve = sandbox.serve_with(|command| {
        command.env("PATH", path);
    });
    let repo = sandbox.repo("shop");
    write(
        &repo,
        ".dailies.toml",
        "[processes]\nworker = \"exec sleep 60\"\n",
    );
    commit_all(&repo);
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    let fake = bin.join("fake-agent");
    assert_success(&sandbox.dailies(&[
        "agent",
        "add",
        "Fake",
        "--prompt-positional",
        "--",
        fake.to_str().unwrap(),
    ]));
    serve
}

/// The line `session list` prints for `session`.
fn listed(sandbox: &Sandbox, session: &str) -> String {
    let list = sandbox.dailies(&["session", "list"]);
    assert_success(&list);
    let text = stdout(&list);
    assert!(
        text.lines().next().unwrap().contains("AGENT STATE"),
        "{text}"
    );
    text.lines()
        .find(|line| line.starts_with(session))
        .unwrap_or_else(|| panic!("no {session} in:\n{text}"))
        .to_owned()
}

/// What `session show` prints for `session`.
fn shown(sandbox: &Sandbox, session: &str) -> String {
    let show = sandbox.dailies(&["session", "show", session]);
    assert_success(&show);
    stdout(&show)
}

#[test]
fn a_guessed_agent_state_is_printed_with_guess() {
    let sandbox = Sandbox::new();
    let _serve = serve_shop(&sandbox);

    assert_success(&sandbox.dailies(&["session", "create", "shop", "feat-x", "--agent", "fake"]));

    let row = listed(&sandbox, "shop/feat-x");
    assert!(row.contains("needs input (guess)"), "{row}");
    let show = shown(&sandbox, "shop/feat-x");
    assert!(show.starts_with("shop/feat-x\n"), "{show}");
    assert!(show.contains("  state     needs input (guess)\n"), "{show}");
}

#[test]
fn a_hooks_agent_state_is_printed_as_reported() {
    let sandbox = Sandbox::new();
    let _serve = serve_shop(&sandbox);

    assert_success(&sandbox.dailies(&[
        "session",
        "create",
        "shop",
        "feat-x",
        "--agent",
        "claude-code",
        "--prompt",
        "fix the cart",
    ]));

    let row = listed(&sandbox, "shop/feat-x");
    assert!(row.contains("working"), "{row}");
    assert!(!row.contains("(guess)"), "{row}");
    let show = shown(&sandbox, "shop/feat-x");
    assert!(show.contains("  state     working\n"), "{show}");
}

#[test]
fn codexs_agent_state_is_printed_as_reported_once_its_hooks_report() {
    let sandbox = Sandbox::new();
    let _serve = serve_shop(&sandbox);

    assert_success(&sandbox.dailies(&[
        "session",
        "create",
        "shop",
        "feat-x",
        "--agent",
        "codex",
        "--prompt",
        "fix the cart",
    ]));

    let deadline = Instant::now() + Duration::from_secs(10);
    let row = loop {
        let row = listed(&sandbox, "shop/feat-x");
        if !row.contains("(guess)") || Instant::now() > deadline {
            break row;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(row.contains("working"), "{row}");
    assert!(!row.contains("(guess)"), "{row}");
    let show = shown(&sandbox, "shop/feat-x");
    assert!(show.contains("  state     working\n"), "{show}");
}

#[test]
fn a_stopped_agent_has_no_agent_state() {
    let sandbox = Sandbox::new();
    let _serve = serve_shop(&sandbox);
    assert_success(&sandbox.dailies(&["session", "create", "shop", "feat-x", "--agent", "fake"]));

    assert_success(&sandbox.dailies(&["session", "agent", "stop", "shop/feat-x"]));

    let row = listed(&sandbox, "shop/feat-x");
    assert!(!row.contains("needs input"), "{row}");
    let show = shown(&sandbox, "shop/feat-x");
    assert!(!show.contains("  state "), "{show}");
}
