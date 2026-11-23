//! The events a shell keeps its project and session lists current with, without polling:
//! projects added, given a main checkout URL or removed, and sessions created, changing status and
//! cut.

mod support;

use std::time::Duration;

use dailies_core::api::{BeforeDelete, Events, ProjectChoices, SessionChoices};
use dailies_core::view_models::{EventView, SessionStatus};
use support::{TestHost, commit_config};

const SLEEPER: &str = "[processes]\nworker = \"exec sleep 60\"\n";

/// Reads `events` until one matches `wanted`, for up to `within`; panics with what came
/// instead.
async fn expect(events: &mut Events, within: Duration, wanted: impl Fn(&EventView) -> bool) {
    let mut seen = Vec::new();
    let found = tokio::time::timeout(within, async {
        while let Some(event) = events.next().await {
            if wanted(&event) {
                return true;
            }
            seen.push(event);
        }
        false
    })
    .await;
    assert!(
        matches!(found, Ok(true)),
        "the event never came; these did: {seen:#?}"
    );
}

const SOON: Duration = Duration::from_secs(5);

fn status_changed(session: &str, status: SessionStatus) -> impl Fn(&EventView) -> bool {
    move |event| {
        *event
            == EventView::SessionStatusChanged {
                session: session.to_owned(),
                status,
            }
    }
}

#[tokio::test]
async fn adding_a_project_setting_its_main_checkout_url_and_removing_it_publish_events() {
    let host = TestHost::start().await;
    let mut events = host.core().subscribe();

    host.core()
        .add_project(&host.repo("shop"), ProjectChoices::default())
        .await
        .unwrap();
    expect(&mut events, SOON, |event| {
        *event
            == EventView::ProjectAdded {
                project: "shop".to_owned(),
            }
    })
    .await;

    host.core()
        .set_main_checkout_url("shop", Some("https://shop.test"))
        .await
        .unwrap();
    expect(&mut events, SOON, |event| {
        *event
            == EventView::MainCheckoutUrlChanged {
                project: "shop".to_owned(),
                url: Some("https://shop.test".to_owned()),
            }
    })
    .await;

    host.core()
        .set_main_checkout_url("shop", None)
        .await
        .unwrap();
    expect(&mut events, SOON, |event| {
        *event
            == EventView::MainCheckoutUrlChanged {
                project: "shop".to_owned(),
                url: None,
            }
    })
    .await;

    host.core().remove_project("shop").await.unwrap();
    expect(&mut events, SOON, |event| {
        *event
            == EventView::ProjectRemoved {
                project: "shop".to_owned(),
            }
    })
    .await;
}

#[tokio::test]
async fn a_session_publishes_its_creation_status_changes_and_cut() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    commit_config(&repo, SLEEPER);
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let mut events = host.core().subscribe();

    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    expect(&mut events, SOON, |event| {
        *event
            == EventView::SessionCreated {
                session: "shop/feat-x".to_owned(),
            }
    })
    .await;
    expect(
        &mut events,
        SOON,
        status_changed("shop/feat-x", SessionStatus::Running),
    )
    .await;

    host.core().stop_session("shop/feat-x").await.unwrap();
    expect(
        &mut events,
        SOON,
        status_changed("shop/feat-x", SessionStatus::Stopped),
    )
    .await;

    host.core().start_session("shop/feat-x").await.unwrap();
    expect(
        &mut events,
        SOON,
        status_changed("shop/feat-x", SessionStatus::Running),
    )
    .await;

    host.core()
        .cut_session("shop/feat-x", BeforeDelete::Run)
        .await
        .unwrap();
    expect(&mut events, SOON, |event| {
        *event
            == EventView::SessionCut {
                session: "shop/feat-x".to_owned(),
            }
    })
    .await;
}

#[tokio::test]
async fn a_session_whose_setup_fails_publishes_that_it_failed() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    commit_config(&repo, "[hooks]\nafter_create = [\"exit 3\"]\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let mut events = host.core().subscribe();

    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap_err();

    expect(
        &mut events,
        SOON,
        status_changed("shop/feat-x", SessionStatus::Failed),
    )
    .await;
}

#[tokio::test]
async fn a_process_that_crashes_turns_its_session_crashing_and_publishes_it() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    commit_config(&repo, "[processes]\nworker = \"sleep 1; exit 1\"\n");
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let mut events = host.core().subscribe();

    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();

    expect(
        &mut events,
        SOON,
        status_changed("shop/feat-x", SessionStatus::Crashing),
    )
    .await;
}

#[tokio::test]
async fn a_session_whose_process_gets_over_its_crash_publishes_that_it_runs_again() {
    let host = TestHost::start().await;
    let repo = host.repo("shop");
    // Crashes on its first run only.
    commit_config(
        &repo,
        "[processes]\nworker = \"if [ -e crashed ]; then exec sleep 60; fi; touch crashed; exit 1\"\n",
    );
    host.core()
        .add_project(&repo, ProjectChoices::default())
        .await
        .unwrap();
    let mut events = host.core().subscribe();

    host.core()
        .create_session("shop", "feat-x", &SessionChoices::default())
        .await
        .unwrap();
    expect(
        &mut events,
        SOON,
        status_changed("shop/feat-x", SessionStatus::Crashing),
    )
    .await;

    expect(
        &mut events,
        Duration::from_secs(20),
        status_changed("shop/feat-x", SessionStatus::Running),
    )
    .await;
}
