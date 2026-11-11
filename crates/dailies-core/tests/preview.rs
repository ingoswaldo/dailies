//! Project previews: what adding a folder as a project would do, through the core's API.

mod support;

use std::fs;

use dailies_core::api::ProjectChoices;
use support::{TestHost, commit_all};

fn choices(name: Option<&str>, stack: Option<&str>, mode: Option<&str>) -> ProjectChoices {
    ProjectChoices {
        name: name.map(str::to_owned),
        stack: stack.map(str::to_owned),
        default_mode: mode.map(str::to_owned),
        url: None,
    }
}

#[tokio::test]
async fn a_folder_that_cannot_be_added_is_a_problem_not_an_error() {
    let host = TestHost::start().await;
    let plain = host.dir.path().join("plain");
    fs::create_dir(&plain).unwrap();
    let repo = host.repo("shop");
    let inner = repo.join("src");
    fs::create_dir(&inner).unwrap();
    let added = host.repo("added");
    host.core()
        .add_project(&added, ProjectChoices::default())
        .await
        .unwrap();

    for (folder, says) in [
        (&plain, "is not a git repository".to_owned()),
        (
            &inner,
            format!("inside the git repository {}", repo.display()),
        ),
        (&added, "already the project added".to_owned()),
    ] {
        let preview = host
            .core()
            .preview_project(folder, &ProjectChoices::default())
            .await
            .unwrap();

        let problem = preview.folder_problem.expect("a folder problem");
        assert!(problem.contains(&says), "{problem}");
        assert_eq!(preview.config_file, None);
    }
}

#[tokio::test]
async fn the_suggested_name_is_the_folder_name_with_a_suffix_when_taken() {
    let host = TestHost::start().await;
    let first = host.repo("shop");
    let second = host.repo("other/shop");

    let preview = host
        .core()
        .preview_project(&first, &ProjectChoices::default())
        .await
        .unwrap();
    assert_eq!(preview.suggested_name.as_deref(), Some("shop"));

    host.core()
        .add_project(&first, ProjectChoices::default())
        .await
        .unwrap();
    let preview = host
        .core()
        .preview_project(&second, &ProjectChoices::default())
        .await
        .unwrap();
    let name = preview.suggested_name.unwrap();
    assert!(name.starts_with("shop-"), "{name}");
}

#[tokio::test]
async fn a_taken_or_invalid_name_is_reported() {
    let host = TestHost::start().await;
    let first = host.repo("shop");
    host.core()
        .add_project(&first, ProjectChoices::default())
        .await
        .unwrap();
    let repo = host.repo("billing");

    for (name, says) in [
        ("shop", Some("already named shop")),
        ("My Shop", Some("not a valid project name")),
        ("billing", None),
    ] {
        let preview = host
            .core()
            .preview_project(&repo, &choices(Some(name), None, None))
            .await
            .unwrap();

        match (preview.name_problem, says) {
            (Some(problem), Some(says)) => assert!(problem.contains(says), "{problem}"),
            (None, None) => {}
            (problem, _) => panic!("{name}: {problem:?}"),
        }
    }
}

#[tokio::test]
async fn laravel_is_suggested_when_artisan_is_at_the_top() {
    let host = TestHost::start().await;
    let laravel = host.repo("shop");
    fs::write(laravel.join("artisan"), "").unwrap();
    let plain = host.repo("plain");

    for (repo, stack) in [(&laravel, Some("laravel")), (&plain, None)] {
        let preview = host
            .core()
            .preview_project(repo, &ProjectChoices::default())
            .await
            .unwrap();
        assert_eq!(preview.suggested_stack.as_deref(), stack);
    }
}

#[tokio::test]
async fn the_draft_follows_the_choices_when_the_repository_has_no_file() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");

    let file = host
        .core()
        .preview_project(&repo, &choices(None, Some("laravel"), Some("single")))
        .await
        .unwrap()
        .config_file
        .unwrap();
    assert_eq!(
        file.text,
        "stack = \"laravel\"\ndefault_mode = \"single\"\n"
    );
    assert!(!file.is_existing);
    assert!(file.is_written());

    let file = host
        .core()
        .preview_project(&repo, &ProjectChoices::default())
        .await
        .unwrap()
        .config_file
        .unwrap();
    assert_eq!(file.text, "");
    assert!(!file.is_written());
}

#[tokio::test]
async fn an_existing_dailies_toml_is_shown_as_is_and_the_choices_ignored() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    let mine = "# mine\nstack = \"laravel\"\n";
    fs::write(repo.join(".dailies.toml"), mine).unwrap();

    let preview = host
        .core()
        .preview_project(&repo, &choices(None, None, Some("single")))
        .await
        .unwrap();

    let file = preview.config_file.unwrap();
    assert_eq!(file.text, mine);
    assert!(file.is_existing);
    assert!(!file.is_written());
    let effective = preview.effective_config.unwrap();
    assert!(!effective.contains("default_mode"), "{effective}");
}

#[tokio::test]
async fn the_effective_config_of_a_laravel_draft_is_what_config_show_prints_after_adding() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    fs::write(repo.join("artisan"), "").unwrap();
    commit_all(&repo, "laravel");
    let chosen = choices(None, Some("laravel"), Some("single"));

    let preview = host.core().preview_project(&repo, &chosen).await.unwrap();
    host.core().add_project(&repo, chosen).await.unwrap();

    let shown = host.core().config("shop").await.unwrap();
    assert_eq!(preview.effective_config, Some(shown.text));
    assert_eq!(preview.config_problem, None);
}

#[tokio::test]
async fn an_invalid_local_file_is_a_config_problem() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    fs::write(repo.join(".dailies.local.toml"), "nonsense = 1\n").unwrap();

    let preview = host
        .core()
        .preview_project(&repo, &ProjectChoices::default())
        .await
        .unwrap();

    let problem = preview.config_problem.expect("a config problem");
    assert!(
        problem.contains(".dailies.local.toml is not valid"),
        "{problem}"
    );
    assert_eq!(preview.effective_config, None);
}

#[tokio::test]
async fn a_preview_leaves_the_folder_and_the_store_unchanged() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    let before = support::status(&repo);

    host.core()
        .preview_project(
            &repo,
            &choices(Some("shop"), Some("laravel"), Some("single")),
        )
        .await
        .unwrap();

    assert_eq!(support::status(&repo), before);
    assert!(!repo.join(".dailies.toml").exists());
    assert_eq!(host.core().overview().await.unwrap().projects, vec![]);
}
