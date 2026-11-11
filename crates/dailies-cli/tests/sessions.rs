//! A worktree session through the real binary: `project add`, `session create`, the page
//! through the proxy over HTTPS, `session list` and `session cut` (the acceptance criteria
//! of issues #3, #5 and #52).

mod support;

use support::{Sandbox, assert_success, git, stderr, stdout};

/// The value of the `field` line `session create` printed, such as `url` or `status`.
fn field_from<'a>(created: &'a str, field: &str) -> &'a str {
    created
        .lines()
        .find_map(|line| line.trim().strip_prefix(field))
        .unwrap_or_else(|| panic!("no {field} in:\n{created}"))
        .trim()
}

/// The session URL `session create` printed, which names the proxy's port.
fn url_from(created: &str) -> String {
    let url = field_from(created, "url");
    assert!(
        url.strip_prefix("https://feat-x.fixture.localhost:")
            .is_some_and(|port| port.parse::<u16>().is_ok()),
        "not an HTTPS session URL with a port: {url}"
    );
    url.to_owned()
}

#[test]
fn a_session_serves_its_page_through_the_proxy_until_it_is_cut() {
    let sandbox = Sandbox::new();
    let repo = support::php_fixture(&sandbox);
    support::write(
        &repo,
        "notes.txt",
        "uncommitted work in the main checkout\n",
    );
    let status_before = support::status(&repo);
    let _serve = sandbox.serve();

    let added = sandbox.dailies(&["project", "add", repo.to_str().unwrap()]);
    assert_success(&added);
    assert!(
        stdout(&added).contains("Added the project fixture"),
        "{}",
        stdout(&added)
    );

    let created = sandbox.dailies(&["session", "create", "fixture", "feat-x"]);
    assert_success(&created);
    let url = url_from(&stdout(&created));

    // `curl --cacert <ca.crt> --resolve feat-x.fixture.localhost:<port>:127.0.0.1 <url>/`
    let page = sandbox.curl(&format!("{url}/"));
    assert_success(&page);
    assert_eq!(stdout(&page), "Hello from feat-x");

    let listed = sandbox.dailies(&["session", "list"]);
    assert_success(&listed);
    let row = stdout(&listed)
        .lines()
        .find(|line| line.starts_with("fixture/feat-x"))
        .map_or_else(
            || panic!("no fixture/feat-x in:\n{}", stdout(&listed)),
            str::to_owned,
        );
    assert!(row.contains("running"), "{row}");
    assert!(row.contains(&url), "{row}");

    let worktree = sandbox
        .home()
        .canonicalize()
        .unwrap()
        .join("worktrees/fixture/feat-x");
    assert!(worktree.exists());
    let cut = sandbox.dailies(&["session", "cut", "fixture/feat-x", "--yes"]);
    assert_success(&cut);

    // No worktree, branch, route or process remains, and the main checkout is as it was.
    assert!(!worktree.exists(), "the worktree is still there");
    assert_eq!(
        git(&repo, &["branch", "--format=%(refname:short)"]),
        "main\n"
    );
    assert_eq!(
        git(&repo, &["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        1
    );
    let page = sandbox.curl(&format!("{url}/"));
    assert!(
        !page.status.success(),
        "the session URL still answers: {}",
        stdout(&page)
    );
    let web_port: u16 = stdout(&created)
        .lines()
        .find_map(|line| line.trim().strip_prefix("web"))
        .and_then(|rest| rest.trim().strip_prefix("port "))
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        std::net::TcpStream::connect(("127.0.0.1", web_port)).is_err(),
        "php still runs"
    );
    assert_eq!(support::status(&repo), status_before);
    assert_eq!(
        stdout(&sandbox.dailies(&["session", "list"])),
        "No sessions.\n"
    );
}

#[test]
fn a_session_whose_config_has_no_processes_shows_no_processes_not_running() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("empty");
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));

    let created = sandbox.dailies(&["session", "create", "empty", "feat-x"]);
    assert_success(&created);
    assert_eq!(field_from(&stdout(&created), "status"), "no processes");

    let listed = sandbox.dailies(&["session", "list"]);
    assert_success(&listed);
    let row = stdout(&listed)
        .lines()
        .find(|line| line.starts_with("empty/feat-x"))
        .map_or_else(
            || panic!("no empty/feat-x in:\n{}", stdout(&listed)),
            str::to_owned,
        );
    assert!(row.contains("no processes"), "{row}");
    assert!(!row.contains("running"), "{row}");
}

#[test]
fn a_process_whose_command_is_missing_is_warned_about_at_create_and_shown_as_crashing() {
    let sandbox = Sandbox::new();
    let repo = support::php_fixture(&sandbox);
    support::write(
        &repo,
        ".dailies.toml",
        "[processes]\nweb = \"php -S 127.0.0.1:{{ports.web}} -t public\"\n\
         vite = \"not-a-command-dailies-knows\"\n",
    );
    support::commit_all(&repo);
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));

    let created = sandbox.dailies(&["session", "create", "fixture", "feat-x"]);

    assert_success(&created);
    assert_eq!(field_from(&stdout(&created), "status"), "crashing");
    let warning = stderr(&created);
    assert!(
        warning.contains("warning: a process crashed as it started:\n  vite crashed (exit status: 127); its command wasn't found"),
        "{warning}"
    );
    assert!(warning.contains("not-a-command-dailies-knows"), "{warning}");
    let listed = stdout(&sandbox.dailies(&["session", "list"]));
    let row = listed
        .lines()
        .find(|line| line.starts_with("fixture/feat-x"))
        .unwrap_or_else(|| panic!("no fixture/feat-x in:\n{listed}"));
    assert!(row.contains("crashing"), "{row}");
    assert!(
        listed.contains("\n    vite crashed (exit status: 127)"),
        "{listed}"
    );
}

#[test]
fn a_session_on_a_branch_that_already_exists_is_refused_and_nothing_is_adopted() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("existing");
    git(&repo, &["branch", "feat-x"]);
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));

    let created = sandbox.dailies(&["session", "create", "existing", "feat-x"]);

    assert!(!created.status.success());
    assert!(
        stderr(&created).contains("the branch feat-x already exists"),
        "{}",
        stderr(&created)
    );
    assert_eq!(
        stdout(&sandbox.dailies(&["session", "list"])),
        "No sessions.\n"
    );
    assert_eq!(
        git(&repo, &["branch", "--format=%(refname:short)"]),
        "feat-x\nmain\n"
    );
}

#[test]
fn a_failed_setup_is_listed_and_cutting_it_removes_what_was_created_and_nothing_else() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("halfway");
    support::write(
        &repo,
        ".dailies.toml",
        "[processes]\nweb = \"echo boom >&2; exit 3\"\n",
    );
    support::commit_all(&repo);
    git(&repo, &["branch", "keep-me"]);
    let status_before = support::status(&repo);
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));

    let created = sandbox.dailies(&["session", "create", "halfway", "feat-x"]);
    assert!(!created.status.success());
    assert!(stderr(&created).contains("boom"), "{}", stderr(&created));
    let listed = stdout(&sandbox.dailies(&["session", "list"]));
    assert!(
        listed.contains("halfway/feat-x  worktree  failed"),
        "{listed}"
    );
    assert!(listed.contains("boom"), "{listed}");

    assert_success(&sandbox.dailies(&["session", "cut", "halfway/feat-x", "--yes"]));

    assert_eq!(
        git(&repo, &["branch", "--format=%(refname:short)"]),
        "keep-me\nmain\n"
    );
    assert_eq!(support::status(&repo), status_before);
    assert!(!sandbox.home().join("worktrees/halfway/feat-x").exists());
}

#[test]
fn cut_lists_what_it_removes_and_does_nothing_unless_told_yes() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("confirm");
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "confirm", "feat-x"]));
    let worktree = sandbox
        .home()
        .canonicalize()
        .unwrap()
        .join("worktrees/confirm/feat-x");

    let declined = sandbox.dailies_with_input(&["session", "cut", "confirm/feat-x"], "n\n");

    assert!(!declined.status.success());
    let asked = stderr(&declined);
    assert!(
        asked.contains(&format!("worktree  {}", worktree.display())),
        "{asked}"
    );
    assert!(asked.contains("branch    feat-x"), "{asked}");
    assert!(asked.contains("nothing was removed"), "{asked}");
    assert!(worktree.exists());

    let accepted = sandbox.dailies_with_input(&["session", "cut", "confirm/feat-x"], "y\n");

    assert_success(&accepted);
    assert!(!worktree.exists());
}

#[test]
fn cut_asks_with_the_unmerged_commit_subjects_and_the_uncommitted_file_paths() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("losses");
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "losses", "feat-x"]));
    let worktree = sandbox.home().join("worktrees/losses/feat-x");
    support::write(&worktree, "cart.txt", "a cart\n");
    git(&worktree, &["add", "cart.txt"]);
    git(
        &worktree,
        &["commit", "--quiet", "--message", "add the cart"],
    );
    support::write(&worktree, "README.md", "# changed\n");
    support::write(&worktree, "notes/todo.txt", "untracked\n");

    let declined = sandbox.dailies_with_input(&["session", "cut", "losses/feat-x"], "n\n");

    assert!(!declined.status.success());
    let asked = stderr(&declined);
    assert!(asked.contains("1 commit main doesn't have"), "{asked}");
    assert!(asked.contains(" add the cart\n"), "{asked}");
    assert!(asked.contains("uncommitted changes to 2 files"), "{asked}");
    assert!(asked.contains("    README.md\n"), "{asked}");
    assert!(asked.contains("    notes/todo.txt\n"), "{asked}");
    assert!(worktree.join("notes/todo.txt").exists());
}

#[test]
fn a_cut_that_leaves_something_fails_naming_it_and_cutting_again_retries() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("locked");
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "locked", "feat-x"]));
    let worktree = sandbox.home().join("worktrees/locked/feat-x");
    // A locked worktree survives `git worktree remove --force`, and its branch then can't
    // be deleted either.
    git(&repo, &["worktree", "lock", worktree.to_str().unwrap()]);

    let cut = sandbox.dailies(&["session", "cut", "locked/feat-x", "--yes"]);

    assert!(!cut.status.success());
    let said = stderr(&cut);
    assert!(said.contains("cutting it again retries"), "{said}");
    assert!(said.contains("  worktree "), "{said}");
    assert!(said.contains("  branch    feat-x: "), "{said}");
    assert!(
        stdout(&cut).contains("Partly cut locked/feat-x"),
        "{}",
        stdout(&cut)
    );
    let listed = stdout(&sandbox.dailies(&["session", "list"]));
    assert!(listed.contains("locked/feat-x"), "{listed}");

    git(&repo, &["worktree", "unlock", worktree.to_str().unwrap()]);
    assert_success(&sandbox.dailies(&["session", "cut", "locked/feat-x", "--yes"]));

    assert!(!worktree.exists());
    assert_eq!(
        git(&repo, &["branch", "--format=%(refname:short)"]),
        "main\n"
    );
}

#[test]
fn a_relative_project_path_is_taken_from_where_the_command_runs() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("relative");
    let _serve = sandbox.serve();

    let added = sandbox
        .command(&["project", "add", "."])
        .current_dir(&repo)
        .output()
        .unwrap();

    assert_success(&added);
    assert!(
        stdout(&added).contains(&repo.display().to_string()),
        "{}",
        stdout(&added)
    );
}

/// A project `hooked` whose `before_delete` hook fails, with a session `hooked/feat-x`, on a
/// running host. Returns the host and the session's worktree.
#[expect(
    clippy::unwrap_used,
    reason = "a test helper panics like a test does; clippy counts only #[test] code"
)]
fn failing_before_delete(sandbox: &Sandbox) -> (support::Serve, std::path::PathBuf) {
    let repo = sandbox.repo("hooked");
    support::write(
        &repo,
        ".dailies.toml",
        "[processes]\nworker = \"exec sleep 60\"\n\n\
         [hooks]\nbefore_delete = [\"echo queue is busy; exit 2\"]\n",
    );
    support::commit_all(&repo);
    let serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "hooked", "feat-x"]));
    let worktree = sandbox
        .home()
        .canonicalize()
        .unwrap()
        .join("worktrees/hooked/feat-x");
    (serve, worktree)
}

#[test]
fn a_failing_before_delete_hook_asks_whether_to_cut_anyway() {
    let sandbox = Sandbox::new();
    let (_serve, worktree) = failing_before_delete(&sandbox);

    let declined = sandbox.dailies_with_input(&["session", "cut", "hooked/feat-x"], "y\nn\n");

    assert!(!declined.status.success());
    let asked = stderr(&declined);
    assert!(
        asked.contains("the before_delete hook `echo queue is busy; exit 2` failed"),
        "{asked}"
    );
    assert!(asked.contains("queue is busy"), "{asked}");
    assert!(asked.contains("Cut hooked/feat-x anyway?"), "{asked}");
    assert!(asked.contains("nothing was removed"), "{asked}");
    assert!(worktree.exists());

    let accepted = sandbox.dailies_with_input(&["session", "cut", "hooked/feat-x"], "y\ny\n");

    assert_success(&accepted);
    assert!(!worktree.exists());
}

#[test]
fn cut_yes_goes_on_past_a_failing_before_delete_hook_and_shows_its_output() {
    let sandbox = Sandbox::new();
    let (_serve, worktree) = failing_before_delete(&sandbox);

    let cut = sandbox.dailies(&["session", "cut", "hooked/feat-x", "--yes"]);

    assert_success(&cut);
    assert!(stderr(&cut).contains("queue is busy"), "{}", stderr(&cut));
    assert!(!stderr(&cut).contains("anyway?"), "{}", stderr(&cut));
    assert!(!worktree.exists());
}

#[test]
fn a_host_that_stops_during_a_before_delete_hook_fails_the_cut_without_asking_to_go_on() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("stopping");
    let started = sandbox.path().join("hook-started");
    support::write(
        &repo,
        ".dailies.toml",
        &format!(
            "[processes]\nworker = \"exec sleep 60\"\n\n\
             [hooks]\nbefore_delete = [\"echo started > {}; sleep 30\"]\n",
            started.display()
        ),
    );
    support::commit_all(&repo);
    let mut serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));
    assert_success(&sandbox.dailies(&["session", "create", "stopping", "feat-x"]));
    let mut cut = sandbox
        .command(&["session", "cut", "stopping/feat-x"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut cut.stdin.take().unwrap(), b"y\ny\n").unwrap();
    support::wait_for_file(&started);

    serve.stop();
    let cut = cut.wait_with_output().unwrap();

    assert!(!cut.status.success());
    let said = stderr(&cut);
    assert!(said.contains("the Dailies host started to stop"), "{said}");
    assert!(!said.contains("anyway?"), "{said}");
}
