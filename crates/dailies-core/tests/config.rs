//! A project's effective config through the core's API (PR-2, PR-5): the stack preset,
//! then `.dailies.toml`, then `.dailies.local.toml`, read from the main checkout.

mod support;

use dailies_core::api::{ErrorKind, ProjectChoices};
use support::TestHost;

/// The line of `text` that sets `key`, which must be there once.
fn line_setting<'a>(text: &'a str, key: &str) -> &'a str {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with(&format!("{key} = ")))
        .collect();
    let [line] = lines.as_slice() else {
        panic!("expected one line setting {key}:\n{text}");
    };
    line
}

#[tokio::test]
async fn a_projects_config_is_its_stack_preset_under_its_own_files() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    support::commit_config(
        &repo,
        "stack = \"laravel\"\n\n[database]\nmode = \"clone\"\n",
    );
    std::fs::write(
        repo.join(".dailies.local.toml"),
        "[database.admin]\npassword_env = \"DB_ROOT_PASSWORD\"\n",
    )
    .unwrap();
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let config = host.core().config("shop").await.unwrap();

    assert_eq!(config.project, "shop");
    let text = &config.text;
    assert!(
        line_setting(text, "stack").ends_with("# .dailies.toml"),
        "{text}"
    );
    assert!(
        line_setting(text, "mode").ends_with("# .dailies.toml"),
        "{text}"
    );
    assert!(
        line_setting(text, "password_env").contains("\"DB_ROOT_PASSWORD\""),
        "{text}"
    );
    assert!(
        line_setting(text, "password_env").ends_with("# .dailies.local.toml"),
        "{text}"
    );
    assert!(
        line_setting(text, "user").ends_with("# laravel preset"),
        "{text}"
    );
}

#[tokio::test]
async fn the_laravel_preset_installs_with_the_package_manager_of_the_lockfile_in_the_checkout() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    std::fs::write(repo.join("pnpm-lock.yaml"), "lockfileVersion: '9.0'\n").unwrap();
    support::commit_config(&repo, "stack = \"laravel\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let config = host.core().config("shop").await.unwrap();

    assert!(
        config
            .text
            .contains("command = \"pnpm install --frozen-lockfile\""),
        "{}",
        config.text
    );
}

#[tokio::test]
async fn an_unknown_key_is_refused_with_the_path_and_line_of_its_file() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    support::commit_config(
        &repo,
        "stack = \"laravel\"\n\n[databse]\nmode = \"clone\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let error = host.core().config("shop").await.unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid);
    let path = repo.join(".dailies.toml");
    assert!(
        error.message.contains(&path.display().to_string()),
        "{error}"
    );
    assert!(error.message.contains("line 3"), "{error}");
    assert!(error.message.contains("unknown field `databse`"), "{error}");
}

#[tokio::test]
async fn an_unknown_placeholder_in_the_local_file_is_refused_naming_that_file() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    std::fs::write(
        repo.join(".dailies.local.toml"),
        "[env.set]\nAPP_URL = \"{{urll}}\"\n",
    )
    .unwrap();
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let error = host.core().config("shop").await.unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid);
    let path = repo.join(".dailies.local.toml");
    assert!(
        error.message.contains(&path.display().to_string()),
        "{error}"
    );
    assert!(error.message.contains("line 2"), "{error}");
    assert!(error.message.contains("{{urll}}"), "{error}");
}

#[tokio::test]
async fn an_uncommitted_dailies_toml_is_shown_with_a_note_that_new_sessions_wont_read_it() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    std::fs::write(repo.join(".dailies.toml"), "stack = \"laravel\"\n").unwrap();
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let config = host.core().config("shop").await.unwrap();

    assert!(
        line_setting(&config.text, "stack").ends_with("# .dailies.toml"),
        "{}",
        config.text
    );
    let note = config.note.unwrap_or_default();
    for expected in [
        ".dailies.toml",
        "isn't committed",
        "new worktree sessions",
        ".dailies.local.toml",
    ] {
        assert!(note.contains(expected), "no {expected} in: {note}");
    }
}

#[tokio::test]
async fn a_committed_dailies_toml_is_shown_without_a_note() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    support::commit_config(&repo, "stack = \"laravel\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let config = host.core().config("shop").await.unwrap();

    assert_eq!(config.note, None);
}

#[tokio::test]
async fn a_project_without_config_files_sets_nothing() {
    let host = TestHost::start().await;
    let repo = host.repo("bare");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let config = host.core().config("bare").await.unwrap();

    assert!(
        config.text.starts_with("# Nothing is set"),
        "{}",
        config.text
    );
}

#[tokio::test]
async fn the_config_of_an_unknown_project_is_not_found() {
    let host = TestHost::start().await;

    let error = host.core().config("nope").await.unwrap_err();

    assert_eq!(error.kind, ErrorKind::NotFound);
}
