//! A worktree session through the real binary: `project add`, `session create`, the page
//! through the proxy, `session list` and `session cut` (issue #3's acceptance criteria).

mod support;

use std::net::SocketAddr;

use support::{Sandbox, assert_success, git, stderr, stdout};

/// The fixture from the acceptance criteria: `public/index.php` and a `web` process that
/// serves it with PHP's built-in server.
fn php_fixture(sandbox: &Sandbox) -> std::path::PathBuf {
    support::require_php();
    let repo = sandbox.repo("fixture");
    support::write(
        &repo,
        "public/index.php",
        "<?php echo 'Hello from feat-x';\n",
    );
    support::write(
        &repo,
        ".dailies.toml",
        "[processes]\nweb = \"php -S 127.0.0.1:{{ports.web}} -t public\"\n",
    );
    support::commit_all(&repo);
    repo
}

/// The proxy's address, from the session URL `session create` printed.
fn proxy_from(created: &str) -> SocketAddr {
    let port: u16 = created
        .lines()
        .find_map(|line| line.trim().strip_prefix("url"))
        .and_then(|url| url.trim().strip_prefix("http://feat-x.fixture.localhost:"))
        .and_then(|port| port.parse().ok())
        .unwrap_or_else(|| panic!("no session URL with a port in:\n{created}"));
    SocketAddr::from(([127, 0, 0, 1], port))
}

#[test]
fn a_session_serves_its_page_through_the_proxy_until_it_is_cut() {
    let sandbox = Sandbox::new();
    let repo = php_fixture(&sandbox);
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
    let proxy = proxy_from(&stdout(&created));

    // `curl -H 'Host: feat-x.fixture.localhost' http://127.0.0.1:<proxy>/`
    let page = support::get(proxy, "feat-x.fixture.localhost");
    assert_eq!(page.status, 200, "{page:?}");
    assert_eq!(page.body, "Hello from feat-x");
    // What Chrome sends for http://feat-x.fixture.localhost:<proxy>.
    let page = support::get(proxy, &format!("feat-x.fixture.localhost:{}", proxy.port()));
    assert_eq!(page.body, "Hello from feat-x");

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
    assert!(
        row.contains(&format!("http://feat-x.fixture.localhost:{}", proxy.port())),
        "{row}"
    );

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
    let page = support::get(proxy, "feat-x.fixture.localhost");
    assert_eq!(page.status, 404, "the route is still there: {page:?}");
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
    assert!(listed.contains("halfway/feat-x  failed"), "{listed}");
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
