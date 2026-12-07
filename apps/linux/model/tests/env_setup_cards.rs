//! The Environment tab's Env values and Setup cards against a fake core: the env values
//! Dailies wrote for the session beside the main checkout's, and its setup steps with what
//! each did, how long it took and how long setup took in all, worded as the macOS app's.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::rc::Rc;
use std::time::Duration;

use dailies_core::view_models::{
    EnvValueView, EnvValuesView, SessionStatus, SetupStepOutcome, SetupStepView,
};
use dailies_linux_model::{
    EnvValueRow, EnvValuesCard, HostModel, Selection, SetupCard, SetupStepRow, SetupStepState,
};

use crate::fake::{FakeCore, project, worktree_session};

/// Long enough for an event to reach the model and its refresh to read the core.
const SETTLE: Duration = Duration::from_millis(400);

/// A model running on a core with the project `shop` and its running worktree session
/// `feat-cart`, which `arrange` gives what the test needs, and the session selected.
async fn selected(arrange: impl FnOnce(&FakeCore)) -> HostModel {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    core.add_session(worktree_session(
        "shop",
        "feat-cart",
        SessionStatus::Running,
    ));
    arrange(&core);
    let model = HostModel::new();
    model
        .run(Rc::clone(&core) as _)
        .await
        .expect("the model reads the fake core");
    model.select(&Selection::Session("shop/feat-cart".to_owned()));
    glib::timeout_future(SETTLE).await;
    model
}

fn env_values(model: &HostModel) -> EnvValuesCard {
    model
        .environment_tab()
        .expect("a worktree session is selected")
        .env_values
}

fn setup(model: &HostModel) -> SetupCard {
    model
        .environment_tab()
        .expect("a worktree session is selected")
        .setup
}

/// The session's setup took `ready_in_ms` in all and ran `steps`.
fn with_setup(core: &FakeCore, steps: Vec<SetupStepView>, ready_in_ms: Option<u64>) {
    core.setups
        .borrow_mut()
        .insert("shop/feat-cart".to_owned(), (steps, ready_in_ms));
}

fn step(
    position: u32,
    label: &str,
    detail: &str,
    duration_ms: Option<u64>,
    outcome: SetupStepOutcome,
) -> SetupStepView {
    SetupStepView {
        position,
        label: label.to_owned(),
        detail: detail.to_owned(),
        duration_ms,
        outcome,
    }
}

fn value(key: &str, session: Option<&str>, main_checkout: Option<&str>) -> EnvValueView {
    EnvValueView {
        key: key.to_owned(),
        session: session.map(str::to_owned),
        main_checkout: main_checkout.map(str::to_owned),
    }
}

#[glib::async_test]
async fn each_env_value_shows_the_sessions_value_over_the_main_checkouts() {
    let model = selected(|core| {
        core.env_values.borrow_mut().insert(
            "shop/feat-cart".to_owned(),
            EnvValuesView {
                file: ".env".to_owned(),
                values: vec![
                    value(
                        "APP_URL",
                        Some("https://feat-cart.shop.localhost:7443"),
                        Some("http://shop.test"),
                    ),
                    value("DB_DATABASE", Some("shop_feat_cart"), Some("shop")),
                ],
            },
        );
    })
    .await;

    let card = env_values(&model);
    assert_eq!(card.title, ".env \u{2014} rewritten for this session");
    assert_eq!(card.notice, None);
    assert_eq!(
        card.rows,
        [
            EnvValueRow {
                key: "APP_URL".to_owned(),
                session: "https://feat-cart.shop.localhost:7443".to_owned(),
                main_checkout: "main checkout: http://shop.test".to_owned(),
            },
            EnvValueRow {
                key: "DB_DATABASE".to_owned(),
                session: "shop_feat_cart".to_owned(),
                main_checkout: "main checkout: shop".to_owned(),
            },
        ]
    );
}

#[glib::async_test]
async fn a_key_an_env_file_lacks_shows_as_a_dash() {
    let model = selected(|core| {
        core.env_values.borrow_mut().insert(
            "shop/feat-cart".to_owned(),
            EnvValuesView {
                file: ".env".to_owned(),
                values: vec![
                    value("SESSION_DOMAIN", Some("feat-cart.shop.localhost"), None),
                    value("DB_DATABASE", None, Some("shop")),
                ],
            },
        );
    })
    .await;

    let rows = env_values(&model).rows;
    assert_eq!(rows[0].session, "feat-cart.shop.localhost");
    assert_eq!(rows[0].main_checkout, "main checkout: \u{2014}");
    assert_eq!(rows[1].session, "\u{2014}");
    assert_eq!(rows[1].main_checkout, "main checkout: shop");
}

#[glib::async_test]
async fn a_session_dailies_wrote_no_env_values_for_says_so() {
    let model = selected(|_| {}).await;

    let card = env_values(&model);
    assert_eq!(card.rows, []);
    assert_eq!(
        card.notice.as_deref(),
        Some("Dailies wrote no env values for this session.")
    );
}

#[glib::async_test]
async fn an_env_file_with_no_values_written_says_so_too() {
    let model = selected(|core| {
        core.env_values.borrow_mut().insert(
            "shop/feat-cart".to_owned(),
            EnvValuesView {
                file: ".env".to_owned(),
                values: Vec::new(),
            },
        );
    })
    .await;

    assert_eq!(
        env_values(&model).notice.as_deref(),
        Some("Dailies wrote no env values for this session.")
    );
}

#[glib::async_test]
async fn a_finished_setup_shows_each_step_what_it_did_and_how_long_it_took() {
    let model = selected(|core| {
        with_setup(
            core,
            vec![
                step(
                    0,
                    "Created worktree and branch",
                    "~/.dailies/worktrees/shop/feat-cart from main",
                    Some(412),
                    SetupStepOutcome::Done,
                ),
                step(
                    1,
                    "Installed dependencies",
                    "",
                    Some(18_400),
                    SetupStepOutcome::Done,
                ),
            ],
            Some(21_000),
        );
    })
    .await;

    let card = setup(&model);
    assert_eq!(card.notice, None);
    assert_eq!(
        card.steps,
        [
            SetupStepRow {
                label: "Created worktree and branch".to_owned(),
                detail: Some("~/.dailies/worktrees/shop/feat-cart from main".to_owned()),
                duration: Some("412 ms".to_owned()),
                state: SetupStepState::Done,
                error: None,
            },
            SetupStepRow {
                label: "Installed dependencies".to_owned(),
                detail: None,
                duration: Some("18 s".to_owned()),
                state: SetupStepState::Done,
                error: None,
            },
        ]
    );
    assert_eq!(card.ready_in.as_deref(), Some("Ready in 21 s"));
}

#[glib::async_test]
async fn a_failed_step_shows_its_error_and_setup_is_not_ready() {
    let model = selected(|core| {
        with_setup(
            core,
            vec![step(
                0,
                "Cloning the database",
                "",
                Some(1_830),
                SetupStepOutcome::Failed {
                    error: "the main checkout's database shop isn't on the MySQL server".to_owned(),
                },
            )],
            None,
        );
    })
    .await;

    let card = setup(&model);
    let failed = &card.steps[0];
    assert_eq!(failed.state, SetupStepState::Failed);
    assert_eq!(
        failed.error.as_deref(),
        Some("the main checkout's database shop isn't on the MySQL server")
    );
    assert_eq!(failed.duration.as_deref(), Some("1.8 s"));
    assert_eq!(card.ready_in, None);
}

#[glib::async_test]
async fn a_running_step_shows_no_duration_yet() {
    let model = selected(|core| {
        with_setup(
            core,
            vec![step(
                0,
                "Installing dependencies",
                "composer install",
                None,
                SetupStepOutcome::Running,
            )],
            None,
        );
    })
    .await;

    let running = &setup(&model).steps[0];
    assert_eq!(running.state, SetupStepState::Running);
    assert_eq!(running.duration, None);
    assert_eq!(running.detail.as_deref(), Some("composer install"));
    assert_eq!(running.error, None);
}

#[glib::async_test]
async fn a_session_set_up_before_steps_were_recorded_says_so() {
    let model = selected(|core| with_setup(core, Vec::new(), None)).await;

    let card = setup(&model);
    assert_eq!(card.steps, []);
    assert_eq!(
        card.notice.as_deref(),
        Some("No recorded steps: this session was set up before Dailies recorded them.")
    );
    assert_eq!(card.ready_in, None);
}

#[glib::async_test]
async fn durations_read_in_milliseconds_tenths_seconds_or_minutes() {
    let took = [
        120, 999, 1_000, 2_449, 9_999, 10_000, 21_000, 59_999, 60_000, 185_400,
    ];
    let model = selected(|core| {
        let steps = took
            .iter()
            .zip(0..)
            .map(|(&ms, position)| step(position, "Step", "", Some(ms), SetupStepOutcome::Done))
            .collect();
        with_setup(core, steps, Some(185_400));
    })
    .await;

    let card = setup(&model);
    let durations: Vec<_> = card
        .steps
        .iter()
        .map(|step| step.duration.as_deref().expect("each step ended"))
        .collect();
    assert_eq!(
        durations,
        [
            "120 ms",
            "999 ms",
            "1.0 s",
            "2.4 s",
            "9.9 s",
            "10 s",
            "21 s",
            "59 s",
            "1 min 0 s",
            "3 min 5 s",
        ]
    );
    assert_eq!(card.ready_in.as_deref(), Some("Ready in 3 min 5 s"));
}
