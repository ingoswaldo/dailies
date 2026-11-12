//! Bringing the gitignored files that `[copy]` lists into a new worktree (EN-1): `files` are
//! copied from the main checkout, `link` entries become symlinks to it.

mod support;

use std::fs;
use std::path::Path;

use dailies_core::api::{BeforeDelete, ErrorKind, ProjectChoices, SessionChoices};
use dailies_core::view_models::SessionStatus;
use support::{TestHost, is_symlink, project, write};

#[tokio::test]
async fn a_copied_file_has_the_main_checkouts_content_and_editing_it_leaves_main_alone() {
    let host = TestHost::start().await;
    let repo = project(
        &host,
        "copy-file",
        &[".env"],
        "[copy]\nfiles = [\".env\"]\n",
    )
    .await;
    write(&repo.join(".env"), "APP_NAME=shop\n");

    let session = host
        .core()
        .create_session("copy-file", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let copy = session.worktree.as_deref().unwrap().join(".env");
    assert!(!is_symlink(&copy), "{} is a symlink", copy.display());
    assert_eq!(fs::read_to_string(&copy).unwrap(), "APP_NAME=shop\n");
    fs::write(&copy, "APP_NAME=feat-x\n").unwrap();
    assert_eq!(
        fs::read_to_string(repo.join(".env")).unwrap(),
        "APP_NAME=shop\n"
    );
}

#[tokio::test]
async fn a_linked_folder_is_a_symlink_to_the_main_checkouts_folder() {
    let host = TestHost::start().await;
    let repo = project(
        &host,
        "link-folder",
        &["/storage/app/public"],
        "[copy]\nlink = [\"storage/app/public\"]\n",
    )
    .await;
    write(&repo.join("storage/app/public/avatar.png"), "png\n");

    let session = host
        .core()
        .create_session("link-folder", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let link = session
        .worktree
        .as_deref()
        .unwrap()
        .join("storage/app/public");
    assert!(is_symlink(&link), "{} is not a symlink", link.display());
    assert_eq!(
        fs::read_link(&link).unwrap(),
        repo.join("storage/app/public")
    );
    write(
        &repo.join("storage/app/public/new.png"),
        "uploaded in main\n",
    );
    assert_eq!(
        fs::read_to_string(link.join("new.png")).unwrap(),
        "uploaded in main\n"
    );
}

#[tokio::test]
async fn a_copied_folder_brings_its_files_and_keeps_its_symlinks() {
    let host = TestHost::start().await;
    let repo = project(
        &host,
        "copy-folder",
        &["/certs"],
        "[copy]\nfiles = [\"certs\"]\n",
    )
    .await;
    write(&repo.join("certs/local.pem"), "local\n");
    write(&repo.join("certs/nested/key.pem"), "key\n");
    std::os::unix::fs::symlink("local.pem", repo.join("certs/current.pem")).unwrap();

    let session = host
        .core()
        .create_session("copy-folder", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let certs = session.worktree.as_deref().unwrap().join("certs");
    assert!(!is_symlink(&certs), "{} is a symlink", certs.display());
    assert_eq!(
        fs::read_to_string(certs.join("local.pem")).unwrap(),
        "local\n"
    );
    assert_eq!(
        fs::read_to_string(certs.join("nested/key.pem")).unwrap(),
        "key\n"
    );
    assert_eq!(
        fs::read_link(certs.join("current.pem")).unwrap(),
        Path::new("local.pem")
    );
    fs::write(certs.join("nested/key.pem"), "changed\n").unwrap();
    assert_eq!(
        fs::read_to_string(repo.join("certs/nested/key.pem")).unwrap(),
        "key\n"
    );
}

#[tokio::test]
async fn a_missing_source_is_left_out_and_the_session_is_still_set_up() {
    let host = TestHost::start().await;
    let repo = project(
        &host,
        "missing",
        &[".env", "/storage"],
        "[copy]\nfiles = [\"missing.key\", \".env\"]\nlink = [\"storage/gone\"]\n",
    )
    .await;
    write(&repo.join(".env"), "APP_NAME=shop\n");

    let session = host
        .core()
        .create_session("missing", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(session.status, Some(SessionStatus::NoProcesses));
    assert_eq!(session.problem, None);
    assert!(session.worktree.as_deref().unwrap().join(".env").exists());
    assert!(
        fs::symlink_metadata(session.worktree.as_deref().unwrap().join("missing.key")).is_err()
    );
    assert!(
        fs::symlink_metadata(session.worktree.as_deref().unwrap().join("storage/gone")).is_err()
    );
}

#[tokio::test]
async fn a_path_the_branch_already_has_is_left_as_the_branch_has_it() {
    let host = TestHost::start().await;
    let repo = host.repo("existing-target");
    // Laravel commits storage/app/public with a .gitignore that ignores everything else.
    write(
        &repo.join("storage/app/public/.gitignore"),
        "*\n!.gitignore\n",
    );
    write(&repo.join("config/app.key"), "committed\n");
    support::commit_config(
        &repo,
        "[copy]\nfiles = [\"config/app.key\"]\nlink = [\"storage/app/public\"]\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    write(&repo.join("config/app.key"), "changed in main\n");

    let session = host
        .core()
        .create_session("existing-target", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(session.status, Some(SessionStatus::NoProcesses));
    let public = session
        .worktree
        .as_deref()
        .unwrap()
        .join("storage/app/public");
    assert!(!is_symlink(&public), "{} is a symlink", public.display());
    assert!(public.join(".gitignore").is_file());
    assert_eq!(
        fs::read_to_string(session.worktree.as_deref().unwrap().join("config/app.key")).unwrap(),
        "committed\n"
    );
    assert_eq!(
        support::status(session.worktree.as_deref().unwrap()),
        "## feat-x\n"
    );
}

#[tokio::test]
async fn cutting_a_session_removes_its_link_and_leaves_the_main_checkouts_folder() {
    let host = TestHost::start().await;
    let repo = project(
        &host,
        "cut-link",
        &["/storage/app/public"],
        "[copy]\nlink = [\"storage/app/public\"]\n",
    )
    .await;
    write(&repo.join("storage/app/public/avatar.png"), "png\n");
    let session = host
        .core()
        .create_session("cut-link", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    host.core()
        .cut_session("cut-link/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert!(fs::symlink_metadata(session.worktree.as_deref().unwrap()).is_err());
    assert_eq!(
        fs::read_to_string(repo.join("storage/app/public/avatar.png")).unwrap(),
        "png\n"
    );
}

#[tokio::test]
async fn a_copied_read_only_folder_stays_private_and_its_session_can_still_be_cut() {
    use std::os::unix::fs::PermissionsExt;

    let host = TestHost::start().await;
    let repo = project(
        &host,
        "read-only",
        &["/secrets"],
        "[copy]\nfiles = [\"secrets\"]\n",
    )
    .await;
    let secrets = repo.join("secrets");
    write(&secrets.join("key.pem"), "key\n");
    fs::set_permissions(&secrets, fs::Permissions::from_mode(0o500)).unwrap();
    let session = host
        .core()
        .create_session("read-only", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    let copy = session.worktree.as_deref().unwrap().join("secrets");
    let mode = fs::metadata(&copy).unwrap().permissions().mode();

    let cut = host
        .core()
        .cut_session("read-only/feat-x", BeforeDelete::Run)
        .await;

    fs::set_permissions(&secrets, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(mode & 0o077, 0, "the copy is open to others: {mode:o}");
    cut.unwrap();
    assert!(fs::symlink_metadata(session.worktree.as_deref().unwrap()).is_err());
}

#[tokio::test]
async fn a_path_written_with_a_trailing_slash_is_brought_in_too() {
    let host = TestHost::start().await;
    let repo = project(
        &host,
        "trailing-slash",
        &["/storage/app/public", "/config/app.key"],
        "[copy]\nfiles = [\"./config/app.key/\"]\nlink = [\"storage/app/public/\"]\n",
    )
    .await;
    write(&repo.join("storage/app/public/avatar.png"), "png\n");
    write(&repo.join("config/app.key"), "key\n");

    let session = host
        .core()
        .create_session("trailing-slash", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    let link = session
        .worktree
        .as_deref()
        .unwrap()
        .join("storage/app/public");
    assert!(is_symlink(&link), "{} is not a symlink", link.display());
    assert_eq!(
        fs::read_to_string(session.worktree.as_deref().unwrap().join("config/app.key")).unwrap(),
        "key\n"
    );
}

#[tokio::test]
async fn a_path_whose_folder_the_branch_has_as_a_file_is_left_as_the_branch_has_it() {
    let host = TestHost::start().await;
    let repo = host.repo("file-in-the-way");
    write(&repo.join("config"), "a file on the branch\n");
    support::commit_config(&repo, "[copy]\nfiles = [\"config/app.key\"]\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    fs::remove_file(repo.join("config")).unwrap();
    write(&repo.join("config/app.key"), "key\n");

    let session = host
        .core()
        .create_session("file-in-the-way", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    assert_eq!(session.status, Some(SessionStatus::NoProcesses));
    assert_eq!(
        fs::read_to_string(session.worktree.as_deref().unwrap().join("config")).unwrap(),
        "a file on the branch\n"
    );
}

#[tokio::test]
async fn a_path_that_leads_out_of_the_worktree_through_a_symlink_on_the_branch_is_refused() {
    let host = TestHost::start().await;
    let outside = host.dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    let repo = host.repo("escape");
    std::os::unix::fs::symlink(&outside, repo.join("shared")).unwrap();
    support::commit_config(&repo, "[copy]\nfiles = [\"shared/x\"]\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    // The main checkout has a real folder there instead, so the source exists.
    fs::remove_file(repo.join("shared")).unwrap();
    write(&repo.join("shared/x"), "x\n");

    let error = host
        .core()
        .create_session("escape", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(error.message.contains("shared/x"), "{error}");
    assert!(error.message.contains("out of the worktree"), "{error}");
    assert!(fs::symlink_metadata(outside.join("x")).is_err());
}
