//! Projects through the real binary: `project add --url`, `project url` and `project list`.

mod support;

use support::{Sandbox, assert_success, git, stderr, stdout};

/// The line of `project list` that starts with `name`.
fn listed_row(sandbox: &Sandbox, name: &str) -> String {
    let listed = sandbox.dailies(&["project", "list"]);
    assert_success(&listed);
    stdout(&listed)
        .lines()
        .find(|line| line.starts_with(name))
        .map_or_else(
            || panic!("no {name} in:\n{}", stdout(&listed)),
            str::to_owned,
        )
}

#[test]
fn a_project_added_with_its_main_checkout_url_lists_it_with_its_branch() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("shop");
    let _serve = sandbox.serve();

    let added = sandbox.dailies(&[
        "project",
        "add",
        repo.to_str().unwrap(),
        "--url",
        "https://shop.test",
    ]);
    assert_success(&added);
    assert!(
        stdout(&added).contains("https://shop.test"),
        "{}",
        stdout(&added)
    );

    let listed = sandbox.dailies(&["project", "list"]);
    assert_success(&listed);
    let header = stdout(&listed)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned();
    for column in ["NAME", "PRESET", "PATH", "BRANCH", "URL"] {
        assert!(header.contains(column), "{header}");
    }
    let row = listed_row(&sandbox, "shop");
    assert!(row.contains("https://shop.test"), "{row}");
    assert!(row.contains(" main "), "{row}");
    assert!(row.contains(repo.to_str().unwrap()), "{row}");

    git(&repo, &["switch", "--quiet", "--create", "feature"]);
    let row = listed_row(&sandbox, "shop");
    assert!(row.contains(" feature "), "{row}");
}

#[test]
fn a_main_checkout_url_can_be_set_and_cleared() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("shop");
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));

    let set = sandbox.dailies(&["project", "url", "shop", "http://localhost:3000"]);
    assert_success(&set);
    assert!(
        listed_row(&sandbox, "shop").contains("http://localhost:3000"),
        "the URL wasn't set"
    );

    let cleared = sandbox.dailies(&["project", "url", "shop", "--clear"]);
    assert_success(&cleared);
    assert!(
        !listed_row(&sandbox, "shop").contains("http"),
        "the URL wasn't cleared"
    );
}

#[test]
fn a_bad_main_checkout_url_fails_with_a_clear_message() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("shop");
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));

    let refused = sandbox.dailies(&["project", "url", "shop", "shop.test"]);

    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("`shop.test` is not an absolute http or https URL"),
        "{}",
        stderr(&refused)
    );

    let refused = sandbox.dailies(&["project", "add", repo.to_str().unwrap(), "--url", "ftp://x"]);
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("is not an absolute http or https URL"),
        "{}",
        stderr(&refused)
    );
}

#[test]
fn project_list_says_when_there_are_no_projects() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();

    let listed = sandbox.dailies(&["project", "list"]);

    assert_success(&listed);
    assert_eq!(stdout(&listed).trim(), "No projects.");
}
