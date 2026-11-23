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

#[test]
fn project_add_without_the_new_flags_writes_nothing() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("shop");
    let _serve = sandbox.serve();

    let added = sandbox.dailies(&["project", "add", repo.to_str().unwrap()]);

    assert_success(&added);
    assert!(
        stdout(&added).contains("Added the project shop"),
        "{}",
        stdout(&added)
    );
    assert!(!repo.join(".dailies.toml").exists());
    assert!(
        !stderr(&added).contains("isn't committed"),
        "{}",
        stderr(&added)
    );
}

#[test]
fn project_add_with_a_name_stores_that_name() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("shop");
    let _serve = sandbox.serve();

    let added = sandbox.dailies(&["project", "add", repo.to_str().unwrap(), "--name", "store"]);

    assert_success(&added);
    listed_row(&sandbox, "store");
}

#[test]
fn project_add_with_a_preset_and_mode_writes_the_file_and_says_it_isnt_committed() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("shop");
    let _serve = sandbox.serve();

    let added = sandbox.dailies(&[
        "project",
        "add",
        repo.to_str().unwrap(),
        "--stack",
        "laravel",
        "--default-mode",
        "single",
    ]);

    assert_success(&added);
    let file = repo.join(".dailies.toml");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "stack = \"laravel\"\ndefault_mode = \"single\"\n"
    );
    let printed = stdout(&added);
    assert!(
        printed.contains(file.canonicalize().unwrap().to_str().unwrap()),
        "{printed}"
    );
    assert!(
        stderr(&added).contains("isn't committed"),
        "{}",
        stderr(&added)
    );
}

#[test]
fn project_add_with_a_taken_name_fails_with_a_clear_message() {
    let sandbox = Sandbox::new();
    let first = sandbox.repo("shop");
    let repo = sandbox.repo("billing");
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", first.to_str().unwrap()]));

    let added = sandbox.dailies(&["project", "add", repo.to_str().unwrap(), "--name", "shop"]);

    assert!(!added.status.success());
    assert!(
        stderr(&added).contains("already named shop"),
        "{}",
        stderr(&added)
    );
}

#[test]
fn project_remove_forgets_the_project_and_leaves_its_folder() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("shop");
    let _serve = sandbox.serve();
    assert_success(&sandbox.dailies(&["project", "add", repo.to_str().unwrap()]));

    let removed = sandbox.dailies(&["project", "remove", "shop"]);

    assert_success(&removed);
    assert!(
        stdout(&removed).contains("Removed the project shop"),
        "{}",
        stdout(&removed)
    );
    assert!(repo.join(".git").exists());
    let listed = sandbox.dailies(&["project", "list"]);
    assert_eq!(stdout(&listed).trim(), "No projects.");
}

#[test]
fn project_remove_of_an_unknown_project_fails_with_a_clear_message() {
    let sandbox = Sandbox::new();
    let _serve = sandbox.serve();

    let refused = sandbox.dailies(&["project", "remove", "shop"]);

    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("there is no project shop"),
        "{}",
        stderr(&refused)
    );
}
