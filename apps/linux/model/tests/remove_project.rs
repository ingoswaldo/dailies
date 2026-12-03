//! Remove project… against a fake core, with projects built by hand: what it asks before
//! removing a project, what it says while the project has sessions, what it shows when the
//! core refuses, and what the sidebar, Home and the selection show after.

#[allow(
    dead_code,
    reason = "the fake is shared with the other test files, which use what this file doesn't"
)]
mod fake;

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use dailies_linux_model::{HostModel, RemoveProjectAlert, Selection};

use crate::fake::{FakeCore, invalid, project};

/// A model running on `core`.
async fn running(core: &Rc<FakeCore>) -> HostModel {
    let model = HostModel::new();
    model
        .run(Rc::clone(core) as _)
        .await
        .expect("the model reads the fake core");
    model
}

/// The projects Home lists.
fn home_projects(model: &HostModel) -> Vec<String> {
    model
        .home()
        .expect("the core was read")
        .projects
        .iter()
        .map(|project| project.name.clone())
        .collect()
}

/// An alert that asks whether to remove the project.
fn confirmation(heading: &str, body: &str) -> RemoveProjectAlert {
    RemoveProjectAlert {
        heading: heading.to_owned(),
        body: body.to_owned(),
        confirm: Some("Remove".to_owned()),
    }
}

#[glib::async_test]
async fn a_project_without_sessions_is_removed_once_the_user_confirms() {
    let core = FakeCore::new(vec![
        project("shop", "main", &[]),
        project("blog", "develop", &[]),
    ]);
    let model = running(&core).await;
    let asked = RefCell::new(Vec::new());

    let is_removed = model
        .remove_project("shop", |alert| {
            asked.borrow_mut().push(alert);
            ready(true)
        })
        .await;

    assert!(is_removed);
    assert_eq!(
        *asked.borrow(),
        [confirmation(
            "Remove \u{201c}shop\u{201d} from Dailies?",
            "Dailies forgets the project. Its folder stays on disk as it is:\n/code/shop",
        )]
    );
    assert_eq!(*core.calls.borrow(), ["remove-project shop"]);
    assert_eq!(home_projects(&model), ["blog"]);
}

#[glib::async_test]
async fn a_project_with_sessions_names_them_and_removes_nothing() {
    let core = FakeCore::new(vec![project("shop", "main", &["feat-x", "fix-y"])]);
    let model = running(&core).await;
    let asked = RefCell::new(Vec::new());

    let is_removed = model
        .remove_project("shop", |alert| {
            asked.borrow_mut().push(alert);
            ready(true)
        })
        .await;

    assert!(!is_removed);
    assert_eq!(
        *asked.borrow(),
        [RemoveProjectAlert {
            heading: "\u{201c}shop\u{201d} still has sessions".to_owned(),
            body: "Keep, cut or end them before removing the project: feat-x and fix-y.".to_owned(),
            confirm: None,
        }]
    );
    assert!(core.calls.borrow().is_empty());
    assert_eq!(home_projects(&model), ["shop"]);
}

#[glib::async_test]
async fn the_sessions_to_keep_cut_or_end_first_read_as_a_list() {
    let body = |sessions: &[&str]| {
        let core = FakeCore::new(vec![project("shop", "main", sessions)]);
        async move {
            let model = running(&core).await;
            let asked = RefCell::new(None);
            model
                .remove_project("shop", |alert| {
                    asked.replace(Some(alert.body));
                    ready(true)
                })
                .await;
            asked
                .take()
                .expect("it says why it can't remove the project")
        }
    };

    assert_eq!(
        body(&["feat-x"]).await,
        "Keep, cut or end it before removing the project: feat-x."
    );
    assert_eq!(
        body(&["feat-x", "fix-y", "spike"]).await,
        "Keep, cut or end them before removing the project: feat-x, fix-y, and spike."
    );
}

#[glib::async_test]
async fn a_removal_the_user_cancels_removes_nothing() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    let model = running(&core).await;

    let is_removed = model.remove_project("shop", |_| ready(false)).await;

    assert!(!is_removed);
    assert!(core.calls.borrow().is_empty());
    assert_eq!(home_projects(&model), ["shop"]);
}

#[glib::async_test]
async fn a_removal_the_core_refuses_says_why() {
    let core = FakeCore::new(vec![project("shop", "main", &[])]);
    core.remove_refusal
        .replace(Some(invalid("the Dailies host is busy keeping a session")));
    let model = running(&core).await;
    let asked = RefCell::new(Vec::new());

    let is_removed = model
        .remove_project("shop", |alert| {
            asked.borrow_mut().push(alert);
            ready(true)
        })
        .await;

    assert!(!is_removed);
    assert_eq!(
        asked.borrow().last(),
        Some(&RemoveProjectAlert {
            heading: "Couldn't remove the project".to_owned(),
            body: "the Dailies host is busy keeping a session".to_owned(),
            confirm: None,
        })
    );
    assert_eq!(home_projects(&model), ["shop"]);
}

#[glib::async_test]
async fn a_selection_in_the_removed_project_goes_back_to_home() {
    let core = FakeCore::new(vec![
        project("shop", "main", &[]),
        project("blog", "develop", &[]),
    ]);
    let model = running(&core).await;
    // Newer than the model's last read, as a session just created is.
    model.select(&Selection::Session("shop/feat-x".to_owned()));

    model.remove_project("shop", |_| ready(true)).await;

    assert_eq!(model.selection(), Selection::Home);
}

#[glib::async_test]
async fn a_selection_in_another_project_stays() {
    let core = FakeCore::new(vec![
        project("shop", "main", &[]),
        project("blog", "develop", &["drafts"]),
    ]);
    let model = running(&core).await;
    model.select(&Selection::Session("blog/drafts".to_owned()));

    model.remove_project("shop", |_| ready(true)).await;

    assert_eq!(
        model.selection(),
        Selection::Session("blog/drafts".to_owned())
    );
}
