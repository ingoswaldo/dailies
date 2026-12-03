//! [`CreatePullRequest`]: the Create pull request dialog (RV-5), as the macOS one. Its title
//! and body are seeded once from what the core proposed when it opened; what the user types
//! then is theirs, and a later read of the pull request doesn't replace it. The core pushes
//! the branch first when it needs to, then opens the pull request on the code host; what it
//! refuses keeps the dialog open with why, and what was typed.

use std::rc::Rc;

use dailies_core::api::NewPullRequest;
use dailies_core::view_models::PullRequestStatusView;
use glib::subclass::prelude::*;
use tracing::info;

use crate::core::CoreApi;

mod imp {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use glib::prelude::*;
    use glib::subclass::prelude::*;

    use crate::core::CoreApi;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::CreatePullRequest)]
    pub struct CreatePullRequest {
        /// `<project>/<slug>`.
        #[property(get)]
        pub(super) session: RefCell<String>,
        #[property(get, set = Self::edit_title)]
        pub(super) title: RefCell<String>,
        #[property(get, set)]
        pub(super) body: RefCell<String>,
        /// Reviewers see it isn't ready yet.
        #[property(get, set)]
        pub(super) is_draft: Cell<bool>,
        /// `On GitHub, into main. The branch is pushed first when it needs to be.`
        #[property(get)]
        pub(super) subtitle: RefCell<String>,
        /// The core is pushing the branch and creating the pull request: the dialog waits,
        /// and can't be closed.
        #[property(get)]
        pub(super) is_creating: Cell<bool>,
        /// Why the core or the code host refused the last create.
        #[property(get, nullable)]
        pub(super) problem: RefCell<Option<String>>,
        /// The title isn't blank, and nothing runs.
        #[property(get)]
        pub(super) can_create: Cell<bool>,
        pub(super) core: RefCell<Option<Rc<dyn CoreApi>>>,
    }

    impl std::fmt::Debug for CreatePullRequest {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("CreatePullRequest")
                .field("session", &self.session.borrow())
                .field("title", &self.title.borrow())
                .field("problem", &self.problem.borrow())
                .finish_non_exhaustive()
        }
    }

    impl CreatePullRequest {
        fn edit_title(&self, title: String) {
            if *self.title.borrow() != title {
                self.title.replace(title);
                self.obj().notify_title();
                self.obj().update();
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CreatePullRequest {
        const NAME: &'static str = "DailiesCreatePullRequest";
        type Type = super::CreatePullRequest;
    }

    #[glib::derived_properties]
    impl ObjectImpl for CreatePullRequest {}
}

glib::wrapper! {
    /// Create pull request, while it is open.
    pub struct CreatePullRequest(ObjectSubclass<imp::CreatePullRequest>);
}

impl CreatePullRequest {
    /// The dialog creating the pull request `status` proposes, through `core`; `None` when
    /// it proposes none.
    pub(crate) fn new(core: Rc<dyn CoreApi>, status: &PullRequestStatusView) -> Option<Self> {
        let proposal = status.proposal.as_ref()?;
        let code_host = status.code_host.as_deref().unwrap_or("the code host");
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        imp.core.replace(Some(core));
        imp.session.replace(status.session.clone());
        imp.title.replace(proposal.title.clone());
        imp.body.replace(proposal.body.clone());
        imp.subtitle.replace(format!(
            "On {code_host}, into {}. The branch is pushed first when it needs to be.",
            proposal.base_branch
        ));
        dialog.update();
        Some(dialog)
    }

    /// Has the core push the branch when it needs to and create the pull request as the
    /// dialog says, as Create pull request does. What the core then read of it; `None`
    /// when it can't create now, or the core refused, which the dialog then shows.
    pub(crate) async fn create(&self) -> Option<PullRequestStatusView> {
        if !self.can_create() {
            return None;
        }
        let core = self.imp().core.borrow().clone()?;
        let reference = self.session();
        let new = NewPullRequest {
            title: Some(self.title()),
            body: Some(self.body()),
            draft: self.is_draft(),
        };
        self.set_creating(true);
        self.set_problem(None);
        info!(session = %reference, draft = new.draft, "creating a pull request");
        let created = core.create_pull_request(&reference, new).await;
        self.set_creating(false);
        match created {
            Ok(status) => Some(status),
            Err(error) => {
                info!(%error, session = %reference, "the core refused to create the pull request");
                self.set_problem(Some(error.to_string()));
                None
            }
        }
    }

    fn set_creating(&self, is_creating: bool) {
        if self.imp().is_creating.replace(is_creating) != is_creating {
            self.notify_is_creating();
        }
        self.update();
    }

    fn set_problem(&self, problem: Option<String>) {
        if *self.imp().problem.borrow() != problem {
            self.imp().problem.replace(problem);
            self.notify_problem();
        }
    }

    /// Sets whether Create pull request can go ahead now.
    fn update(&self) {
        let imp = self.imp();
        let can_create = !imp.is_creating.get() && !imp.title.borrow().trim().is_empty();
        if imp.can_create.replace(can_create) != can_create {
            self.notify_can_create();
        }
    }
}
