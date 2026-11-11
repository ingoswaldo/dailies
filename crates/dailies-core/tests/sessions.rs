//! Creating worktree sessions (SE-2, SE-11, EN-5, EN-6) and cutting them (SE-8, NF-6)
//! through the core's API.

mod support;

use dailies_core::api::{BeforeDelete, ErrorKind, ProjectChoices};
use dailies_core::view_models::SessionStatus;
use support::{TestHost, branches, git, worktrees};

#[tokio::test]
async fn a_session_gets_a_new_branch_from_the_main_checkouts_branch_in_its_own_worktree() {
    let host = TestHost::start().await;
    let repo = host.repo("new-branch");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("new-branch", "feat-x", None, None)
        .await
        .unwrap();

    let worktree = host.home().join("worktrees/new-branch/feat-x");
    assert_eq!(session.slug, "feat-x");
    assert_eq!(session.branch, "feat-x");
    assert_eq!(session.base_branch.as_deref(), Some("main"));
    assert_eq!(session.worktree.as_deref(), Some(worktree.as_path()));
    assert_eq!(
        git(&worktree, &["branch", "--show-current"]).trim(),
        "feat-x"
    );
    assert_eq!(
        git(&repo, &["rev-parse", "feat-x"]),
        git(&repo, &["rev-parse", "main"])
    );
}

#[tokio::test]
async fn the_base_branch_is_whatever_the_main_checkout_has_checked_out() {
    let host = TestHost::start().await;
    let repo = host.repo("base-branch");
    git(&repo, &["switch", "--quiet", "--create", "develop"]);
    std::fs::write(repo.join("CHANGELOG.md"), "develop only\n").unwrap();
    support::commit_all(&repo, "a commit on develop");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("base-branch", "feat-x", None, None)
        .await
        .unwrap();

    assert_eq!(session.base_branch.as_deref(), Some("develop"));
    assert!(
        session
            .worktree
            .as_deref()
            .unwrap()
            .join("CHANGELOG.md")
            .exists()
    );
}

#[tokio::test]
async fn what_a_session_creates_is_recorded_as_owned() {
    let host = TestHost::start().await;
    let repo = host.repo("owned");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("owned", "feat-x", None, None)
        .await
        .unwrap();

    let owned: Vec<(&str, &str)> = session
        .owned
        .iter()
        .map(|resource| (resource.kind.as_str(), resource.name.as_str()))
        .collect();
    let worktree = session.worktree.as_deref().unwrap().to_string_lossy();
    assert_eq!(
        owned,
        [("branch", "feat-x"), ("worktree", worktree.as_ref())]
    );
}

#[tokio::test]
async fn a_branch_that_already_exists_is_refused_and_nothing_is_adopted() {
    let host = TestHost::start().await;
    let repo = host.repo("existing");
    git(&repo, &["branch", "feat-x"]);
    let tip = git(&repo, &["rev-parse", "feat-x"]);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let error = host
        .core()
        .create_session("existing", "feat-x", None, None)
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Conflict);
    assert!(error.message.contains("already exists"), "{error}");
    assert_eq!(host.core().sessions().await.unwrap(), Vec::new());
    assert_eq!(worktrees(&repo), std::slice::from_ref(&repo));
    assert_eq!(git(&repo, &["rev-parse", "feat-x"]), tip);
    assert!(!host.home().join("worktrees/existing/feat-x").exists());
}

#[tokio::test]
async fn an_invalid_branch_name_is_refused() {
    let host = TestHost::start().await;
    let repo = host.repo("invalid-branch");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    for branch in ["feat..x", "-x", "HEAD", "feat x", ""] {
        let error = host
            .core()
            .create_session("invalid-branch", branch, None, None)
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Invalid, "{branch:?}: {error}");
    }
    assert_eq!(branches(&repo), ["main"]);
}

#[tokio::test]
async fn a_session_of_an_unknown_project_is_refused() {
    let host = TestHost::start().await;

    let error = host
        .core()
        .create_session("nope", "feat-x", None, None)
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::NotFound);
}

#[tokio::test]
async fn a_worktree_folder_dailies_did_not_create_is_left_alone() {
    let host = TestHost::start().await;
    let repo = host.repo("stray");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let stray = host.home().join("worktrees/stray/feat-x");
    std::fs::create_dir_all(&stray).unwrap();
    std::fs::write(stray.join("notes.txt"), "mine\n").unwrap();

    let session = host
        .core()
        .create_session("stray", "feat-x", None, None)
        .await
        .unwrap();

    assert_ne!(session.slug, "feat-x");
    assert!(session.slug.starts_with("feat-x-"), "{}", session.slug);
    assert_eq!(
        std::fs::read_to_string(stray.join("notes.txt")).unwrap(),
        "mine\n"
    );
}

#[tokio::test]
async fn branches_whose_slugs_collide_get_different_slugs() {
    let host = TestHost::start().await;
    let repo = host.repo("collide");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let first = host
        .core()
        .create_session("collide", "feat/x", None, None)
        .await
        .unwrap();
    let second = host
        .core()
        .create_session("collide", "feat-x", None, None)
        .await
        .unwrap();

    assert_eq!(first.slug, "feat-x");
    assert_ne!(second.slug, first.slug);
    assert_eq!(second.branch, "feat-x");
}

#[tokio::test]
async fn processes_run_in_the_worktree_with_their_ports_filled_in() {
    let host = TestHost::start().await;
    let repo = host.repo("processes");
    support::commit_config(
        &repo,
        r#"
        [processes]
        worker = "echo \"$(pwd -P) {{ports.worker}}\" > started.txt; exec sleep 60"
        "#,
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("processes", "feat-x", None, None)
        .await
        .unwrap();

    let started =
        support::wait_for_file(&session.worktree.as_deref().unwrap().join("started.txt")).await;
    let [worker] = session.processes.as_slice() else {
        panic!("expected one process: {:?}", session.processes);
    };
    assert_eq!(worker.name, "worker");
    assert!(worker.running);
    assert!((20_000..=29_999).contains(&worker.port), "{}", worker.port);
    assert_eq!(
        started.trim(),
        format!(
            "{} {}",
            session.worktree.as_deref().unwrap().display(),
            worker.port
        )
    );
    assert_eq!(session.status, Some(SessionStatus::Running));
}

#[tokio::test]
async fn a_set_up_session_whose_config_has_no_processes_has_no_processes_not_running() {
    let host = TestHost::start().await;
    let repo = host.repo("empty");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let created = host
        .core()
        .create_session("empty", "feat-x", None, None)
        .await
        .unwrap();

    assert!(created.processes.is_empty(), "{:?}", created.processes);
    assert_eq!(created.status, Some(SessionStatus::NoProcesses));
    let [listed] = host.core().sessions().await.unwrap().try_into().unwrap();
    assert_eq!(listed.status, Some(SessionStatus::NoProcesses));
    assert_eq!(serde_json::to_value(listed.status).unwrap(), "no_processes");
}

#[tokio::test]
async fn a_web_process_that_exits_during_setup_fails_it_and_keeps_what_was_created() {
    let host = TestHost::start().await;
    let repo = host.repo("web-exits");
    support::commit_config(
        &repo,
        r#"
        [processes]
        web = "for n in $(seq 1 50); do echo line $n; done; echo boom >&2; exit 3"
        "#,
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let error = host
        .core()
        .create_session("web-exits", "feat-x", None, None)
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(error.message.contains("web exited"), "{error}");
    assert!(error.message.contains("exit status: 3"), "{error}");
    assert!(error.message.contains("boom"), "{error}");
    assert!(error.message.contains("line 50"), "{error}");
    assert!(
        !error.message.contains("line 1\n"),
        "only the last lines: {error}"
    );
    let [session] = host.core().sessions().await.unwrap().try_into().unwrap();
    assert_eq!(session.status, Some(SessionStatus::Failed));
    assert!(
        session
            .problem
            .as_deref()
            .unwrap_or_default()
            .contains("boom")
    );
    let kinds: Vec<String> = support::owned(&session)
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(kinds, ["branch", "worktree", "route"]);
}

#[tokio::test]
async fn an_invalid_config_fails_setup_after_the_branch_and_worktree() {
    let host = TestHost::start().await;
    let repo = host.repo("bad-config");
    support::commit_config(&repo, "[processes\nweb = 1\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let error = host
        .core()
        .create_session("bad-config", "feat-x", None, None)
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(error.message.contains(".dailies.toml"), "{error}");
    let [session] = host.core().sessions().await.unwrap().try_into().unwrap();
    let kinds: Vec<String> = support::owned(&session)
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(kinds, ["branch", "worktree"]);
}

#[tokio::test]
async fn a_dailies_toml_the_base_branch_does_not_have_fails_setup_saying_how_to_fix_it() {
    let host = TestHost::start().await;
    let repo = host.repo("uncommitted");
    std::fs::write(
        repo.join(".dailies.toml"),
        "[processes]\nworker = \"exec sleep 60\"\n",
    )
    .unwrap();
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let error = host
        .core()
        .create_session("uncommitted", "feat-x", None, None)
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Failed);
    let [session] = host.core().sessions().await.unwrap().try_into().unwrap();
    assert_eq!(session.status, Some(SessionStatus::Failed));
    let problem = session.problem.as_deref().unwrap_or_default();
    for expected in [".dailies.toml", "commit it to main", ".dailies.local.toml"] {
        assert!(problem.contains(expected), "no {expected} in: {problem}");
        assert!(
            error.message.contains(expected),
            "no {expected} in: {error}"
        );
    }
    assert!(session.processes.is_empty(), "{:?}", session.processes);
}

#[tokio::test]
async fn cutting_a_session_whose_branch_lacks_the_dailies_toml_removes_what_was_created() {
    let host = TestHost::start().await;
    let repo = host.repo("uncommitted");
    std::fs::write(repo.join(".dailies.toml"), "stack = \"laravel\"\n").unwrap();
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .create_session("uncommitted", "feat-x", None, None)
        .await
        .unwrap_err();

    host.core()
        .cut_session("uncommitted/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert_eq!(worktrees(&repo), std::slice::from_ref(&repo));
    assert_eq!(branches(&repo), ["main"]);
    assert!(repo.join(".dailies.toml").exists());
    assert_eq!(host.core().sessions().await.unwrap(), Vec::new());
}

#[tokio::test]
async fn a_worktree_with_its_own_dailies_toml_reads_it_even_when_the_main_checkouts_differs() {
    let host = TestHost::start().await;
    let repo = host.repo("changed");
    support::commit_config(&repo, "[processes]\nworker = \"exec sleep 60\"\n");
    std::fs::write(
        repo.join(".dailies.toml"),
        "[processes]\nother = \"exec sleep 60\"\n",
    )
    .unwrap();
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("changed", "feat-x", None, None)
        .await
        .unwrap();

    let names: Vec<&str> = session.processes.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["worker"]);
    assert_eq!(session.status, Some(SessionStatus::Running));
}

#[tokio::test]
async fn a_project_with_only_a_local_file_sets_up_from_it() {
    let host = TestHost::start().await;
    let repo = host.repo("local-only");
    std::fs::write(
        repo.join(".dailies.local.toml"),
        "[processes]\nmine = \"exec sleep 60\"\n",
    )
    .unwrap();
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("local-only", "feat-x", None, None)
        .await
        .unwrap();

    let names: Vec<&str> = session.processes.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["mine"]);
    assert_eq!(session.status, Some(SessionStatus::Running));
}

#[tokio::test]
async fn the_session_url_serves_the_web_process_of_the_worktree_through_the_proxy() {
    let host = TestHost::start().await;
    let repo = host.repo("routed");
    support::add_php_app(&repo, "");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("routed", "feat-x", None, None)
        .await
        .unwrap();

    let proxy = host.host.proxy_addr();
    assert_eq!(
        session.url.as_deref(),
        Some(format!("https://feat-x.routed.localhost:{}", proxy.port()).as_str())
    );
    let served_from = format!(
        "served from {}",
        session
            .worktree
            .as_deref()
            .unwrap()
            .join("public")
            .display()
    );
    for host_header in [
        "feat-x.routed.localhost",
        &format!("feat-x.routed.localhost:{}", proxy.port()),
    ] {
        let response = host.get(host_header).await;
        assert!(
            response.starts_with("HTTP/1.1 200"),
            "{host_header}: {response}"
        );
        assert!(response.contains(&served_from), "{host_header}: {response}");
    }
}

#[tokio::test]
async fn the_local_file_of_the_main_checkout_adds_to_the_processes_of_a_session() {
    let host = TestHost::start().await;
    let repo = host.repo("local-file");
    support::commit_config(&repo, "[processes]\nworker = \"exec sleep 60\"\n");
    std::fs::write(
        repo.join(".dailies.local.toml"),
        "[processes]\nmine = \"exec sleep 60\"\n",
    )
    .unwrap();
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("local-file", "feat-x", None, None)
        .await
        .unwrap();

    let names: Vec<&str> = session.processes.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["mine", "worker"]);
    assert!(
        !session
            .worktree
            .as_deref()
            .unwrap()
            .join(".dailies.local.toml")
            .exists(),
        "the local file stays in the main checkout"
    );
}

#[tokio::test]
async fn the_process_the_proxy_table_names_receives_the_session_url() {
    let host = TestHost::start().await;
    let repo = host.repo("proxy-process");
    support::require_php();
    std::fs::create_dir_all(repo.join("public")).unwrap();
    std::fs::write(
        repo.join("public/index.php"),
        "<?php echo 'served by app';\n",
    )
    .unwrap();
    support::commit_config(
        &repo,
        r#"
        [processes]
        app = "php -S 127.0.0.1:{{ports.app}} -t public"
        web = "exec sleep 60"

        [proxy]
        process = "app"
        "#,
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    host.core()
        .create_session("proxy-process", "feat-x", None, None)
        .await
        .unwrap();

    let response = host.get("feat-x.proxy-process.localhost").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.contains("served by app"), "{response}");
}

#[tokio::test]
async fn process_commands_can_use_the_session_placeholders() {
    let host = TestHost::start().await;
    let repo = host.repo("placeholders");
    support::commit_config(
        &repo,
        r#"
        [processes]
        worker = "echo '{{session}} {{domain}} {{url}} {{proxy_port}}' > values.txt; exec sleep 60"
        "#,
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("placeholders", "Feat/X", None, None)
        .await
        .unwrap();

    let values =
        support::wait_for_file(&session.worktree.as_deref().unwrap().join("values.txt")).await;
    let port = host.host.proxy_addr().port();
    assert_eq!(
        values.trim(),
        format!(
            "feat-x feat-x.placeholders.localhost https://feat-x.placeholders.localhost:{port} {port}"
        )
    );
}

#[tokio::test]
async fn cutting_a_session_removes_its_route_worktree_branch_and_processes_and_nothing_else() {
    let host = TestHost::start().await;
    let repo = host.repo("cut");
    support::add_php_app(&repo, "worker = \"echo $$ > worker.pid; exec sleep 60\"\n");
    git(&repo, &["branch", "keep-me"]);
    std::fs::write(repo.join("scratch.txt"), "the main checkout's own work\n").unwrap();
    let status_before = support::status(&repo);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("cut", "feat-x", None, None)
        .await
        .unwrap();
    let worker: i32 =
        support::wait_for_file(&session.worktree.as_deref().unwrap().join("worker.pid"))
            .await
            .trim()
            .parse()
            .unwrap();
    let web_port = session
        .processes
        .iter()
        .find(|p| p.name == "web")
        .unwrap()
        .port;

    let cut = host
        .core()
        .cut_session("cut/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    let removed: Vec<&str> = cut.removed.iter().map(|r| r.kind.as_str()).collect();
    assert_eq!(removed, ["route", "worktree", "branch"]);
    assert!(!session.worktree.as_deref().unwrap().exists());
    assert_eq!(worktrees(&repo), std::slice::from_ref(&repo));
    assert_eq!(branches(&repo), ["keep-me", "main"]);
    assert_eq!(support::status(&repo), status_before);
    assert!(
        host.try_get("feat-x.cut.localhost").await.is_err(),
        "the session URL still answers"
    );
    assert!(
        !support::process_exists(worker),
        "the worker is still running"
    );
    assert!(
        std::net::TcpStream::connect(("127.0.0.1", web_port)).is_err(),
        "web still listens"
    );
    assert_eq!(host.core().sessions().await.unwrap(), Vec::new());
}

#[tokio::test]
async fn cutting_a_session_whose_setup_failed_removes_what_was_created_and_nothing_else() {
    let host = TestHost::start().await;
    let repo = host.repo("cut-failed");
    support::commit_config(&repo, "[processes]\nweb = \"exit 3\"\n");
    git(&repo, &["branch", "keep-me"]);
    let status_before = support::status(&repo);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .create_session("cut-failed", "feat-x", None, None)
        .await
        .unwrap_err();

    host.core()
        .cut_session("cut-failed/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert!(!host.home().join("worktrees/cut-failed/feat-x").exists());
    assert_eq!(worktrees(&repo), std::slice::from_ref(&repo));
    assert_eq!(branches(&repo), ["keep-me", "main"]);
    assert_eq!(support::status(&repo), status_before);
    assert_eq!(host.core().sessions().await.unwrap(), Vec::new());
}

#[tokio::test]
async fn a_cut_session_can_be_created_again_with_the_same_slug() {
    let host = TestHost::start().await;
    let repo = host.repo("again");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    host.core()
        .create_session("again", "feat-x", None, None)
        .await
        .unwrap();
    host.core()
        .cut_session("again/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    let session = host
        .core()
        .create_session("again", "feat-x", None, None)
        .await
        .unwrap();

    assert_eq!(session.slug, "feat-x");
}

#[tokio::test]
async fn cutting_a_session_that_does_not_exist_is_refused() {
    let host = TestHost::start().await;

    let error = host
        .core()
        .cut_session("nope/feat-x", BeforeDelete::Run)
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::NotFound);
}

#[tokio::test]
async fn cutting_a_session_whose_worktree_folder_is_gone_leaves_other_worktrees_registered() {
    let host = TestHost::start().await;
    let repo = host.repo("gone");
    let theirs = repo.parent().unwrap().join("theirs");
    git(
        &repo,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "theirs",
            theirs.to_str().unwrap(),
        ],
    );
    std::fs::remove_dir_all(&theirs).unwrap();
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let session = host
        .core()
        .create_session("gone", "feat-x", None, None)
        .await
        .unwrap();
    std::fs::remove_dir_all(session.worktree.as_deref().unwrap()).unwrap();

    host.core()
        .cut_session("gone/feat-x", BeforeDelete::Run)
        .await
        .unwrap();

    assert_eq!(worktrees(&repo), [repo.clone(), theirs]);
    assert_eq!(branches(&repo), ["main", "theirs"]);
}

#[tokio::test]
async fn a_port_something_listens_on_at_every_ipv4_address_is_skipped() {
    let (preferred, port) =
        support::worker_port_while_listening_on("ports-v4", std::net::Ipv4Addr::UNSPECIFIED.into())
            .await;

    assert_ne!(port, preferred);
}

#[tokio::test]
async fn a_port_something_listens_on_at_ipv6_loopback_is_skipped() {
    if std::net::TcpListener::bind((std::net::Ipv6Addr::LOCALHOST, 0)).is_err() {
        eprintln!("no IPv6 loopback here; skipped");
        return;
    }
    let (preferred, port) =
        support::worker_port_while_listening_on("ports-v6", std::net::Ipv6Addr::LOCALHOST.into())
            .await;

    assert_ne!(port, preferred);
}
