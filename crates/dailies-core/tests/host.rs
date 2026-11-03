//! The host (ADR-0001, NF-7, NF-10): one at a time, listening on loopback only.

mod support;

use dailies_core::DailiesHome;
use dailies_core::host::{Host, HostError, HostOptions};
use support::TestHost;

#[tokio::test]
async fn a_second_host_on_the_same_home_refuses_to_start_and_names_the_first() {
    let first = TestHost::start().await;

    let second = Host::start(HostOptions {
        home: DailiesHome::new(first.home()),
        proxy_port: 0,
        control_port: 0,
    })
    .await;

    let Err(HostError::AlreadyRunning { pid }) = second else {
        panic!("the second host started: {second:?}");
    };
    assert_eq!(pid, Some(std::process::id()));
}

#[tokio::test]
async fn a_new_host_can_start_once_the_previous_one_stopped() {
    let first = TestHost::start().await;
    let home = first.home();
    first.host.shutdown().await;

    let second = Host::start(HostOptions {
        home: DailiesHome::new(home),
        proxy_port: 0,
        control_port: 0,
    })
    .await;

    assert!(second.is_ok(), "{second:?}");
}

#[tokio::test]
async fn the_proxy_and_the_control_endpoint_listen_on_loopback_only() {
    let host = TestHost::start().await;

    support::assert_loopback_only(host.host.proxy_addr()).await;
    support::assert_loopback_only(host.host.control_addr()).await;
}

#[tokio::test]
async fn stopping_the_host_stops_every_session_process() {
    let host = TestHost::start().await;
    let repo = host.repo("host-stops");
    support::commit_config(
        &repo,
        "[processes]\nworker = \"echo $$ > worker.pid; exec sleep 60\"\n",
    );
    host.core().add_project(&repo).await.unwrap();
    let session = host
        .core()
        .create_session("host-stops", "feat-x")
        .await
        .unwrap();
    let worker: i32 = support::wait_for_file(&session.worktree.join("worker.pid"))
        .await
        .trim()
        .parse()
        .unwrap();

    host.host.shutdown().await;

    assert!(
        !support::process_exists(worker),
        "the worker outlived the host"
    );
}
