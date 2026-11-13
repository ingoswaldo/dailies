//! The overview: everything the sidebar and Home show, read in one call.

mod support;

use dailies_core::api::{ProjectChoices, SessionChoices};
use dailies_core::view_models::{ColourFamily, RowStateView};
use support::{TestHost, commit_config, git, with_url};

const SLEEPER: &str = "[processes]\nworker = \"exec sleep 60\"\n";

#[tokio::test]
async fn projects_come_in_the_order_added_and_their_sessions_oldest_first() {
    let host = TestHost::start().await;
    let storefront = host.repo("storefront");
    commit_config(&storefront, SLEEPER);
    let shop = host.repo("shop");
    commit_config(&shop, SLEEPER);
    host.core()
        .add_project(&storefront, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .add_project(&shop, with_url("https://shop.test/admin"))
        .await
        .unwrap();
    host.core()
        .create_session("shop", "zeta", &SessionChoices::default())
        .await
        .unwrap();
    host.core()
        .create_session("shop", "alpha", &SessionChoices::default())
        .await
        .unwrap();

    let overview = host.core().overview().await.unwrap();

    let names: Vec<&str> = overview.projects.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["storefront", "shop"]);
    let shop = &overview.projects[1];
    assert_eq!(
        shop.main_checkout.path,
        host.dir.path().join("repos/shop").canonicalize().unwrap()
    );
    assert_eq!(shop.main_checkout.branch.as_deref(), Some("main"));
    assert_eq!(shop.main_checkout.label, "shop.test");
    assert_eq!(overview.projects[0].main_checkout.label, "main");
    let sessions: Vec<&str> = shop.sessions.iter().map(|s| s.session.as_str()).collect();
    assert_eq!(sessions, ["shop/zeta", "shop/alpha"]);
    let zeta = &shop.sessions[0];
    assert_eq!(zeta.name, "zeta");
    assert_eq!(zeta.mode, "worktree");
    assert_eq!(zeta.agent, "No agent");
    assert_eq!(
        zeta.state,
        RowStateView {
            label: "Running".to_owned(),
            colour: ColourFamily::Green,
            guess: false,
        }
    );
    assert_eq!(overview.projects[0].sessions, []);
    assert_eq!(overview.needing_input, []);
}

#[tokio::test]
async fn a_project_shows_its_stack_preset_or_none() {
    let host = TestHost::start().await;
    let laravel = host.repo("shop");
    commit_config(&laravel, "stack = \"laravel\"\n");
    host.core()
        .add_project(&laravel, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .add_project(&host.repo("plain"), ProjectChoices::default())
        .await
        .unwrap();

    let overview = host.core().overview().await.unwrap();

    assert_eq!(overview.projects[0].preset.as_deref(), Some("laravel"));
    assert_eq!(overview.projects[1].preset, None);
}

#[tokio::test]
async fn the_main_checkout_shows_its_branch_as_it_is_now_and_its_short_commit_when_detached() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    git(&repo, &["switch", "--quiet", "--create", "feature"]);
    let overview = host.core().overview().await.unwrap();
    assert_eq!(
        overview.projects[0].main_checkout.branch.as_deref(),
        Some("feature")
    );

    git(&repo, &["switch", "--quiet", "--detach"]);
    let short = git(&repo, &["rev-parse", "--short", "HEAD"]);
    let overview = host.core().overview().await.unwrap();
    assert_eq!(
        overview.projects[0].main_checkout.branch.as_deref(),
        Some(short.trim())
    );
    assert_eq!(overview.projects[0].main_checkout.problem, None);
}

#[tokio::test]
async fn a_project_whose_main_checkout_was_deleted_still_shows_with_a_problem() {
    let host = TestHost::start().await;
    let gone = host.repo("gone");
    host.core()
        .add_project(&gone, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .add_project(&host.repo("shop"), ProjectChoices::default())
        .await
        .unwrap();
    std::fs::remove_dir_all(&gone).unwrap();

    let overview = host.core().overview().await.unwrap();

    let gone = &overview.projects[0];
    assert_eq!(gone.name, "gone");
    assert_eq!(gone.main_checkout.branch, None);
    assert_eq!(
        gone.main_checkout.problem.as_deref(),
        Some("its folder is missing")
    );
    assert_eq!(gone.main_checkout.label, "its folder is missing");
    assert_eq!(gone.preset, None);
    assert_eq!(
        overview.projects[1].main_checkout.branch.as_deref(),
        Some("main")
    );
}

#[tokio::test]
async fn a_main_checkout_that_is_no_longer_a_git_repository_shows_a_problem() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    std::fs::remove_dir_all(repo.join(".git")).unwrap();

    let overview = host.core().overview().await.unwrap();

    assert_eq!(
        overview.projects[0].main_checkout.problem.as_deref(),
        Some("git can't read it")
    );
}

/// The `.env` of a Laravel app on Sail's MySQL container, forwarded to 33060.
const SAIL_ENV: &str =
    "DB_CONNECTION=mysql\nDB_HOST=mysql\nDB_PORT=3306\nDB_DATABASE=shop\nFORWARD_DB_PORT=33060\n";

/// The database and process source chips of the project at `repo`, added with `config`
/// committed and `env` as its `.env` (none for `None`).
async fn chips(config: &str, env: Option<&str>) -> (Option<String>, Option<String>) {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    commit_config(&repo, config);
    if let Some(env) = env {
        std::fs::write(repo.join(".env"), env).expect("write .env");
    }
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .expect("the project is added");

    let overview = host.core().overview().await.expect("an overview");
    let project = overview.projects.into_iter().next().expect("one project");
    (project.database, project.process_source)
}

#[tokio::test]
async fn a_laravel_project_on_sail_shows_its_database_and_process_source_chips() {
    let (database, process_source) = chips("stack = \"laravel\"\n", Some(SAIL_ENV)).await;

    assert_eq!(database.as_deref(), Some("MySQL on Sail"));
    assert_eq!(process_source.as_deref(), Some("php artisan dev"));
}

#[tokio::test]
async fn the_database_chip_names_the_engine_the_env_file_names() {
    for (env, expected) in [
        (
            "DB_CONNECTION=mysql\nDB_HOST=127.0.0.1\nDB_DATABASE=shop\n",
            Some("MySQL"),
        ),
        ("DB_CONNECTION=sqlite\n", Some("SQLite")),
        ("DB_CONNECTION=pgsql\nDB_DATABASE=shop\n", None),
    ] {
        let (database, _) = chips("stack = \"laravel\"\n", Some(env)).await;

        assert_eq!(database.as_deref(), expected, "{env}");
    }
}

#[tokio::test]
async fn without_an_env_file_there_is_no_database_chip_and_no_error() {
    let (database, process_source) = chips("stack = \"laravel\"\n", None).await;

    assert_eq!(database, None);
    assert_eq!(process_source.as_deref(), Some("php artisan dev"));
}

#[tokio::test]
async fn the_database_chip_shows_when_a_database_mode_is_set_too() {
    let config = "stack = \"laravel\"\n[database]\nmode = \"clone\"\n";

    let (database, _) = chips(config, Some(SAIL_ENV)).await;

    assert_eq!(database.as_deref(), Some("MySQL on Sail"));
}

#[tokio::test]
async fn processes_listed_in_the_config_show_as_their_process_source() {
    let (database, process_source) = chips(SLEEPER, Some(SAIL_ENV)).await;

    assert_eq!(
        process_source.as_deref(),
        Some("processes in .dailies.toml")
    );
    assert_eq!(
        database, None,
        "no [database.connection] keys without a preset"
    );
}

#[tokio::test]
async fn a_project_without_a_preset_or_processes_shows_no_chips() {
    let (database, process_source) = chips("", None).await;

    assert_eq!((database, process_source), (None, None));
}
