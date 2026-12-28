//! SQLite session databases (EN-3, NF-6): a worktree session gets its own copy of the main
//! checkout's database file, or an empty one, or shares the main checkout's; `[database]
//! after` runs against the session's file; and cutting removes only the session's file.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use dailies_core::api::{BeforeDelete, ErrorKind, SessionChoices};
use dailies_core::view_models::{OwnedView, SessionView};
use rusqlite::{Connection, OpenFlags};
use support::{TestHost, project, write};

/// The `.dailies.toml` of a SQLite project in `mode`, plus `extra` lines in `[database]`.
fn config(mode: &str, extra: &str) -> String {
    config_with("", "DB_DATABASE = \"{{database}}\"\n", mode, extra)
}

/// [`config`], with `copy` lines added to `[copy]` and `env_set` as the `[env.set]` lines.
fn config_with(copy: &str, env_set: &str, mode: &str, extra: &str) -> String {
    format!(
        "[copy]\nfiles = [\".env\"]\n{copy}\n[env.set]\n{env_set}\n\
         [database]\nmode = \"{mode}\"\n{extra}\n[database.connection]\nkeys = \"DB_*\"\n"
    )
}

/// Whether `resources` include the session database `file`.
fn has_database(resources: &[OwnedView], file: &Path) -> bool {
    resources
        .iter()
        .any(|resource| resource.kind == "database" && Path::new(&resource.name) == file)
}

/// The kinds of what `session` owns, oldest first.
fn owned_kinds(session: &SessionView) -> Vec<String> {
    session
        .owned
        .iter()
        .map(|resource| resource.kind.clone())
        .collect()
}

/// A project `name` on SQLite in `mode`, whose main checkout has a `.env` naming no database
/// file and Laravel's default `database/database.sqlite` holding one product, `main's`.
async fn sqlite_project(host: &TestHost, name: &str, mode: &str, extra: &str) -> PathBuf {
    let repo = project(
        host,
        name,
        &[".env", "/database/*.sqlite"],
        &config(mode, extra),
    )
    .await;
    write(&repo.join(".env"), "APP_NAME=shop\nDB_CONNECTION=sqlite\n");
    fs::create_dir_all(repo.join("database")).expect("make the database folder");
    Connection::open(repo.join("database/database.sqlite"))
        .and_then(|db| {
            db.execute_batch(
                "CREATE TABLE products (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
                 INSERT INTO products (name) VALUES ('main''s');",
            )
        })
        .expect("make the main checkout's database");
    repo
}

/// What `query` returns from the SQLite database at `path`, which has to exist: it is
/// opened read-only, so a test never makes a database file by looking for one.
fn query(path: &Path, query: &str) -> Vec<String> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap_or_else(|error| panic!("open {}: {error}", path.display()));
    db.prepare(query)
        .and_then(|mut statement| {
            statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, _>>()
        })
        .unwrap_or_else(|error| panic!("{query} in {}: {error}", path.display()))
}

/// The product names in the SQLite database at `path`, in order.
fn products(path: &Path) -> Vec<String> {
    query(path, "SELECT name FROM products ORDER BY id")
}

/// The tables in the SQLite database at `path`, sorted.
fn tables(path: &Path) -> Vec<String> {
    query(
        path,
        "SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name",
    )
}

#[tokio::test]
async fn a_cloned_session_database_has_the_main_checkouts_data_and_keeps_its_writes_to_itself() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "clone", "clone", "").await;

    let session = host
        .core()
        .create_session("clone", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let file = session
        .worktree
        .as_deref()
        .unwrap()
        .join("database/database.sqlite");
    assert_eq!(
        fs::read_to_string(session.worktree.as_deref().unwrap().join(".env")).unwrap(),
        format!(
            "APP_NAME=shop\nDB_CONNECTION=sqlite\nDB_DATABASE={}\n",
            file.display()
        )
    );
    assert_eq!(products(&file), ["main's"]);
    Connection::open(&file)
        .unwrap()
        .execute("INSERT INTO products (name) VALUES ('feat-x''s')", [])
        .unwrap();
    assert_eq!(products(&file), ["main's", "feat-x's"]);
    assert_eq!(products(&repo.join("database/database.sqlite")), ["main's"]);
    assert!(has_database(&session.owned, &file), "{:?}", session.owned);
}

/// Panics with a clear message when the `sqlite3` command isn't on `PATH`. The `after`
/// commands in these tests stand in for `php artisan migrate` with it.
fn require_sqlite3() {
    let found = std::process::Command::new("sqlite3")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    assert!(found, "this test needs `sqlite3` on PATH");
}

/// An `after` command that adds the table `migrations` to the database the worktree's
/// `.env` names, as `php artisan migrate` would. A TOML literal string, so it can hold `'`.
const MIGRATE: &str = "after = '''sqlite3 \"$(sed -n 's/^DB_DATABASE=//p' .env)\" \
                       'CREATE TABLE migrations (id INTEGER PRIMARY KEY)' '''\n";

#[tokio::test]
async fn after_runs_against_the_session_database_once_the_env_file_names_it() {
    require_sqlite3();
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "after", "clone", MIGRATE).await;

    let session = host
        .core()
        .create_session("after", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(
        tables(
            &session
                .worktree
                .as_deref()
                .unwrap()
                .join("database/database.sqlite")
        ),
        ["migrations", "products"]
    );
    assert_eq!(tables(&repo.join("database/database.sqlite")), ["products"]);
}

#[tokio::test]
async fn an_empty_session_database_starts_with_no_tables_and_after_migrates_it() {
    require_sqlite3();
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "empty", "empty", MIGRATE).await;

    let session = host
        .core()
        .create_session("empty", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let file = session
        .worktree
        .as_deref()
        .unwrap()
        .join("database/database.sqlite");
    assert_eq!(tables(&file), ["migrations"]);
    assert_eq!(tables(&repo.join("database/database.sqlite")), ["products"]);
    assert!(has_database(&session.owned, &file), "{:?}", session.owned);
}

#[tokio::test]
async fn a_database_mode_chosen_for_the_session_replaces_the_configs() {
    require_sqlite3();
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "chosen", "clone", MIGRATE).await;

    let session = host
        .core()
        .create_session(
            "chosen",
            "feat-x",
            &SessionChoices {
                database: Some("empty".to_owned()),
                ..SessionChoices::default()
            },
        )
        .await
        .unwrap();

    let file = session
        .worktree
        .as_deref()
        .unwrap()
        .join("database/database.sqlite");
    assert_eq!(tables(&file), ["migrations"]);
    assert_eq!(tables(&repo.join("database/database.sqlite")), ["products"]);
}

#[tokio::test]
async fn a_database_mode_for_a_project_whose_sessions_get_no_database_is_refused() {
    let host = TestHost::start().await;
    let repo = project(&host, "no-database", &[], "").await;

    let error = host
        .core()
        .create_session(
            "no-database",
            "feat-x",
            &SessionChoices {
                database: Some("clone".to_owned()),
                ..SessionChoices::default()
            },
        )
        .await
        .unwrap_err();
    let unknown = host
        .core()
        .create_session(
            "no-database",
            "feat-x",
            &SessionChoices {
                database: Some("copy".to_owned()),
                ..SessionChoices::default()
            },
        )
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid);
    assert!(error.message.contains("no database"), "{error}");
    assert_eq!(unknown.kind, ErrorKind::Invalid);
    assert_eq!(host.core().sessions().await.unwrap(), Vec::new());
    assert_eq!(support::branches(&repo), ["main"]);
}

#[tokio::test]
async fn a_database_mode_for_a_branch_whose_own_config_gives_no_database_fails_setup() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "branch-config", "clone", "").await;
    support::git(&repo, &["switch", "--quiet", "--create", "teammate"]);
    support::commit_config(&repo, "");
    support::git(&repo, &["switch", "--quiet", "main"]);

    let error = host
        .core()
        .create_session(
            "branch-config",
            "teammate",
            &SessionChoices {
                database: Some("empty".to_owned()),
                accepts_branch_config: true,
                ..SessionChoices::default()
            },
        )
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(
        error.message.contains("gives the session no database"),
        "{error}"
    );
    let session = host.core().session("branch-config/teammate").await.unwrap();
    assert!(!owned_kinds(&session).contains(&"database".to_owned()));
}

#[tokio::test]
async fn a_shared_session_uses_the_main_checkouts_file_owns_no_database_and_skips_after() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "shared", "shared", MIGRATE).await;

    let session = host
        .core()
        .create_session("shared", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let main = repo.join("database/database.sqlite");
    assert_eq!(
        fs::read_to_string(session.worktree.as_deref().unwrap().join(".env")).unwrap(),
        format!(
            "APP_NAME=shop\nDB_CONNECTION=sqlite\nDB_DATABASE={}\n",
            main.display()
        )
    );
    assert!(
        !session
            .worktree
            .as_deref()
            .unwrap()
            .join("database/database.sqlite")
            .exists()
    );
    assert_eq!(
        tables(&main),
        ["products"],
        "after ran against main's database"
    );
    assert_eq!(owned_kinds(&session), ["branch", "worktree"]);

    host.core()
        .cut_session("shared/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert_eq!(products(&main), ["main's"]);
}

#[tokio::test]
async fn cutting_removes_the_session_database_and_leaves_the_main_checkouts() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "cut", "clone", "").await;
    let session = host
        .core()
        .create_session("cut", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let file = session
        .worktree
        .as_deref()
        .unwrap()
        .join("database/database.sqlite");

    let cut = host
        .core()
        .cut_session("cut/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert!(has_database(&cut.removed, &file), "{:?}", cut.removed);
    assert!(!file.exists());
    assert_eq!(products(&repo.join("database/database.sqlite")), ["main's"]);
}

#[tokio::test]
async fn cutting_never_deletes_the_main_checkouts_file_when_the_sessions_path_now_leads_there() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "relinked", "clone", "").await;
    let session = host
        .core()
        .create_session("relinked", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    // Something in the session swaps its database folder for a link to the main checkout's.
    fs::remove_dir_all(session.worktree.as_deref().unwrap().join("database")).unwrap();
    std::os::unix::fs::symlink(
        repo.join("database"),
        session.worktree.as_deref().unwrap().join("database"),
    )
    .unwrap();

    host.core()
        .cut_session("relinked/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert_eq!(products(&repo.join("database/database.sqlite")), ["main's"]);
}

#[tokio::test]
async fn a_worktree_that_already_has_the_database_file_fails_setup_and_main_stays_as_it_was() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "linked", "clone", "").await;
    support::commit_config(
        &repo,
        &config_with(
            "link = [\"database/database.sqlite\"]\n",
            "DB_DATABASE = \"{{database}}\"\n",
            "clone",
            MIGRATE,
        ),
    );

    let error = host
        .core()
        .create_session("linked", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(
        error
            .message
            .contains("the worktree already has database/database.sqlite"),
        "{error}"
    );
    assert_eq!(tables(&repo.join("database/database.sqlite")), ["products"]);
    let [session] = host.core().sessions().await.unwrap().try_into().unwrap();
    assert_eq!(owned_kinds(&session), ["branch", "worktree"]);
}

#[tokio::test]
async fn a_session_database_no_env_value_names_fails_setup_before_after_could_reach_main() {
    require_sqlite3();
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "unnamed", "clone", MIGRATE).await;
    // The env file names the main checkout's file, and nothing rewrites it.
    let main = repo.join("database/database.sqlite");
    write(
        &repo.join(".env"),
        &format!("DB_CONNECTION=sqlite\nDB_DATABASE={}\n", main.display()),
    );
    support::commit_config(
        &repo,
        &config_with("", "APP_URL = \"{{url}}\"\n", "clone", MIGRATE),
    );

    let error = host
        .core()
        .create_session("unnamed", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(error.message.contains("{{database}}"), "{error}");
    assert_eq!(tables(&main), ["products"]);
}

#[tokio::test]
async fn a_database_that_cannot_be_removed_is_reported_and_the_rest_of_the_cut_still_runs() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "stuck", "clone", "").await;
    let session = host
        .core()
        .create_session("stuck", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let file = session
        .worktree
        .as_deref()
        .unwrap()
        .join("database/database.sqlite");
    // Something in the session swaps its database file for a folder, which a file
    // deletion can't remove.
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();

    let cut = host
        .core()
        .cut_session("stuck/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    let left: Vec<(&str, &Path)> = cut
        .left
        .iter()
        .map(|left| (left.resource.kind.as_str(), Path::new(&left.resource.name)))
        .collect();
    assert_eq!(left, [("database", file.as_path())]);
    assert!(
        cut.left[0]
            .problem
            .starts_with("could not delete the session database"),
        "{}",
        cut.left[0].problem
    );
    let removed: Vec<&str> = cut.removed.iter().map(|r| r.kind.as_str()).collect();
    assert_eq!(removed, ["worktree", "branch"]);
    assert!(!session.worktree.as_deref().unwrap().exists());
    assert_eq!(support::branches(&repo), ["main"]);
    let kept = host.core().session("stuck/feat-x").await.unwrap();
    assert_eq!(owned_kinds(&kept), ["database"]);
    assert_eq!(products(&repo.join("database/database.sqlite")), ["main's"]);

    let again = host
        .core()
        .cut_session("stuck/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert!(again.left.is_empty(), "{:?}", again.left);
    assert_eq!(host.core().sessions().await.unwrap(), Vec::new());
}

#[tokio::test]
async fn cutting_leaves_the_main_checkouts_files_branch_and_database_as_they_were() {
    let host = TestHost::start().await;
    let repo = sqlite_project(&host, "untouched", "clone", "").await;
    support::git(&repo, &["switch", "--quiet", "--create", "develop"]);
    support::git(&repo, &["branch", "keep-me"]);
    write(&repo.join("scratch.txt"), "the main checkout's own work\n");
    write(&repo.join("README.md"), "# changed in main\n");
    let session = host
        .core()
        .create_session("untouched", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    write(
        &session.worktree.as_deref().unwrap().join("README.md"),
        "# changed in the session\n",
    );
    let main_db = repo.join("database/database.sqlite");
    let (status, head, db) = (
        support::status(&repo),
        support::git(&repo, &["rev-parse", "HEAD"]),
        fs::read(&main_db).unwrap(),
    );

    let cut = host
        .core()
        .cut_session("untouched/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert!(cut.left.is_empty(), "{:?}", cut.left);
    assert_eq!(support::status(&repo), status);
    assert_eq!(support::git(&repo, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        support::git(&repo, &["branch", "--show-current"]),
        "develop\n"
    );
    assert_eq!(support::branches(&repo), ["develop", "keep-me", "main"]);
    assert_eq!(fs::read(&main_db).unwrap(), db);
    assert_eq!(
        fs::read_to_string(repo.join("scratch.txt")).unwrap(),
        "the main checkout's own work\n"
    );
}
