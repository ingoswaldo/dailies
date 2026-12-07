//! [`Cut`]: the Cut dialog, as the macOS one. It reads the exact list of what cutting a
//! worktree session loses (NF-6) from the core and shows it, then cuts only when the user
//! asks; a failing `before_delete` hook changes nothing and offers to cut without the hooks,
//! and a cut that can't remove everything says what is left. The core decides what is lost;
//! the dialog words what it returns.

use std::path::Path;
use std::rc::Rc;

use dailies_core::api::{BeforeDelete, ErrorKind};
use dailies_core::view_models::{
    CommitView, CutView, DatabaseEngine, ListingView, LossView, LossesView,
};
use glib::subclass::prelude::*;
use tracing::info;

use crate::changes_tab::counted;
use crate::core::{CoreApi, CoreError};
use crate::home::tilde;
use crate::keep::described;

/// How many uncommitted files or lost commits a loss lists before `and N more`: a branch's
/// commits or a worktree's files can run to thousands.
const SHOWN_ITEMS: usize = 50;

/// What the Cut dialog lists of what cutting loses.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesCutLosses", nullable)]
pub struct CutLosses {
    /// `Cut feat-cart?`
    pub title: String,
    /// What cutting does, before the losses.
    pub intro: String,
    /// What it loses, in the order the cut removes it.
    pub losses: Vec<Loss>,
    /// When it loses nothing else: that Dailies created nothing else for it.
    pub nothing: Option<String>,
    /// The session's branch stays, as it existed before the session.
    pub kept_branch: Option<String>,
    /// What cutting never touches.
    pub footnote: String,
}

/// One thing cutting loses, as the core lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loss {
    /// `Worktree`.
    pub kind: String,
    /// What happens to it: `~/.dailies/worktrees/shop/feat-cart is removed`.
    pub headline: String,
    /// What goes with it, that nothing does, or that git couldn't say.
    pub detail: Option<LossDetail>,
    /// The uncommitted files or lost commits that go with it, the first
    /// [`SHOWN_ITEMS`] of them.
    pub items: Vec<String>,
    /// `and 3 more`, past those.
    pub more: Option<String>,
    /// What stays on the remote.
    pub stays: Vec<String>,
}

/// What a loss says under its headline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LossDetail {
    pub text: String,
    /// Git couldn't list it: the cut loses whatever is there all the same.
    pub is_warning: bool,
}

impl LossDetail {
    fn note(text: String) -> Self {
        Self {
            text,
            is_warning: false,
        }
    }

    fn warning(text: String) -> Self {
        Self {
            text,
            is_warning: true,
        }
    }
}

/// What a cut that couldn't remove everything did. The session stays, broken, and cutting
/// it again retries what is left.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "DailiesPartlyCut", nullable)]
pub struct PartlyCut {
    /// `Partly cut feat-cart`.
    pub title: String,
    /// What it removed: `the branch feat-cart`.
    pub removed: Vec<String>,
    /// What it couldn't remove, with why.
    pub left: Vec<String>,
    /// The session's branch stays, as it existed before the session.
    pub kept_branch: Option<String>,
    /// That the session stays, and how to retry.
    pub note: String,
}

impl PartlyCut {
    fn of(name: &str, cut: &CutView) -> Self {
        Self {
            title: format!("Partly cut {name}"),
            removed: cut.removed.iter().map(described).collect(),
            left: cut
                .left
                .iter()
                .map(|left| format!("{}: {}", described(&left.resource), left.problem))
                .collect(),
            kept_branch: cut.kept_branch.as_deref().map(kept_branch),
            note: "The session stays, broken. Cut it again to retry what is left.".to_owned(),
        }
    }
}

impl CutLosses {
    /// What cutting the session `name` loses, as the core listed it.
    fn of(name: &str, view: &LossesView) -> Self {
        let home = glib::home_dir();
        Self {
            title: format!("Cut {name}?"),
            intro: "Cutting stops its agent and processes, then removes everything Dailies \
                    created for it, without merging:"
                .to_owned(),
            losses: view
                .losses
                .iter()
                .map(|loss| Loss::of(loss, &home))
                .collect(),
            nothing: view
                .losses
                .is_empty()
                .then(|| "Dailies created nothing else for it.".to_owned()),
            kept_branch: view.kept_branch.as_deref().map(kept_branch),
            footnote: "Only resources Dailies created are removed. The main checkout's files, \
                       branch and database are never touched."
                .to_owned(),
        }
    }
}

/// That the branch `branch` stays.
fn kept_branch(branch: &str) -> String {
    format!("The branch {branch} stays: Dailies didn't create it.")
}

impl Loss {
    /// `kind`, whose headline is `headline`, and nothing more yet.
    fn new(kind: &str, headline: String) -> Self {
        Self {
            kind: kind.to_owned(),
            headline,
            detail: None,
            items: Vec::new(),
            more: None,
            stays: Vec::new(),
        }
    }

    fn of(loss: &LossView, home: &Path) -> Self {
        match loss {
            LossView::SessionUrl { url } => {
                Self::new("Session URL", format!("{url} stops answering"))
            }
            LossView::Database {
                engine,
                name,
                server,
            } => {
                let headline = match (engine, server) {
                    (DatabaseEngine::Mysql, Some(server)) => {
                        format!("MySQL database {name} on {server} is dropped")
                    }
                    (DatabaseEngine::Mysql, None) => format!("MySQL database {name} is dropped"),
                    (DatabaseEngine::Sqlite, _) => {
                        format!("SQLite file {} is deleted", tilde(Path::new(name), home))
                    }
                };
                Self::new("Session database", headline)
            }
            LossView::Worktree { path, uncommitted } => {
                let mut shown = Self::new("Worktree", format!("{} is removed", tilde(path, home)));
                shown.uncommitted(uncommitted);
                shown
            }
            LossView::Branch {
                name,
                base_branch,
                lost,
                pushed,
            } => {
                let mut shown = Self::new("Branch", format!("{name} is deleted"));
                shown.lost_commits(lost, base_branch);
                shown.stays = pushed
                    .iter()
                    .map(|remote| {
                        format!(
                            "{remote} stays on the remote, with its pull request if it has one."
                        )
                    })
                    .collect();
                shown
            }
            LossView::Unreadable { resource } => {
                let mut shown = Self::new(
                    "Unreadable record",
                    format!("{} {}", resource.kind, resource.name),
                );
                shown.detail = Some(LossDetail::note(
                    "A record Dailies can't read; the cut tries to remove it.".to_owned(),
                ));
                shown
            }
        }
    }

    /// The worktree's files whose changes aren't committed.
    fn uncommitted(&mut self, uncommitted: &ListingView<String>) {
        match uncommitted {
            ListingView::Listed { items } if items.is_empty() => {
                self.detail = Some(LossDetail::note(
                    "It has no uncommitted changes.".to_owned(),
                ));
            }
            ListingView::Listed { items } => {
                self.detail = Some(LossDetail::note("with uncommitted changes in:".to_owned()));
                self.list(items.iter().cloned());
            }
            ListingView::Unknown { problem } => {
                self.detail = Some(LossDetail::warning(format!(
                    "Dailies can't list its uncommitted changes: {problem}"
                )));
            }
        }
    }

    /// The commits the branch takes with it: those neither its base branch nor any remote
    /// branch has.
    fn lost_commits(&mut self, lost: &ListingView<CommitView>, base: &str) {
        match lost {
            ListingView::Listed { items } if items.is_empty() => {
                self.detail = Some(LossDetail::note(format!(
                    "It has no commits that aren't in {base} or on a remote branch."
                )));
            }
            ListingView::Listed { items } => {
                self.detail = Some(LossDetail::note(format!(
                    "with {} that neither {base} nor any remote branch has:",
                    counted(u64::try_from(items.len()).unwrap_or(u64::MAX), "commit")
                )));
                self.list(
                    items
                        .iter()
                        .map(|commit| format!("{} {}", commit.id, commit.subject)),
                );
            }
            ListingView::Unknown { problem } => {
                self.detail = Some(LossDetail::warning(format!(
                    "Dailies can't list the commits that neither {base} nor a remote branch \
                     has: {problem}"
                )));
            }
        }
    }

    /// Lists the first [`SHOWN_ITEMS`] of `items`, then how many more there are.
    fn list(&mut self, items: impl ExactSizeIterator<Item = String>) {
        let count = items.len();
        self.items = items.take(SHOWN_ITEMS).collect();
        self.more = (count > SHOWN_ITEMS).then(|| format!("and {} more", count - SHOWN_ITEMS));
    }
}

mod imp {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use glib::prelude::*;
    use glib::subclass::prelude::*;

    use super::{CutLosses, PartlyCut};
    use crate::core::CoreApi;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::Cut)]
    pub struct Cut {
        /// `<project>/<slug>`.
        #[property(get)]
        pub(super) session: RefCell<String>,
        /// Its name: its branch.
        #[property(get)]
        pub(super) name: RefCell<String>,
        /// What cutting loses; `None` until it was read.
        #[property(get, nullable)]
        pub(super) losses: RefCell<Option<CutLosses>>,
        /// Why the losses couldn't be read.
        #[property(get, nullable)]
        pub(super) losses_problem: RefCell<Option<String>>,
        /// The core is cutting the session.
        #[property(get)]
        pub(super) is_cutting: Cell<bool>,
        /// A `before_delete` hook failed, so nothing was removed: its output.
        #[property(get, nullable)]
        pub(super) hook_failure: RefCell<Option<String>>,
        /// Why cutting failed otherwise.
        #[property(get, nullable)]
        pub(super) problem: RefCell<Option<String>>,
        /// What a cut that couldn't remove everything did; the dialog shows it in place of
        /// the losses.
        #[property(name = "partly-cut", get, nullable)]
        pub(super) partial: RefCell<Option<PartlyCut>>,
        /// The losses were read, and nothing runs.
        #[property(name = "can-cut", get)]
        pub(super) is_cuttable: Cell<bool>,
        pub(super) core: RefCell<Option<Rc<dyn CoreApi>>>,
    }

    impl std::fmt::Debug for Cut {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Cut")
                .field("session", &self.session.borrow())
                .field("losses", &self.losses.borrow())
                .finish_non_exhaustive()
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Cut {
        const NAME: &'static str = "DailiesCut";
        type Type = super::Cut;
    }

    #[glib::derived_properties]
    impl ObjectImpl for Cut {}
}

glib::wrapper! {
    /// The Cut dialog, while it is open.
    pub struct Cut(ObjectSubclass<imp::Cut>);
}

impl Cut {
    /// The dialog cutting the worktree session `session`, named `name`, through `core`.
    pub(crate) fn new(core: Rc<dyn CoreApi>, session: &str, name: &str) -> Self {
        let cut: Self = glib::Object::new();
        let imp = cut.imp();
        imp.core.replace(Some(core));
        imp.session.replace(session.to_owned());
        imp.name.replace(name.to_owned());
        cut
    }

    /// Reads what cutting loses, once, as opening the dialog does.
    pub(crate) async fn read_losses(&self) {
        let imp = self.imp();
        let core = imp.core.borrow().clone();
        let Some(core) = core else { return };
        match core.cut_losses(&self.session()).await {
            Ok(view) => {
                imp.losses.replace(Some(CutLosses::of(&self.name(), &view)));
                self.notify_losses();
            }
            Err(error) => {
                imp.losses_problem.replace(Some(error.to_string()));
                self.notify_losses_problem();
            }
        }
        self.update();
    }

    /// Cuts the session, as Cut does, skipping the `before_delete` hooks when
    /// `skipping_hooks`, once the losses were read. Whether the core cut it entirely;
    /// otherwise the dialog shows why.
    pub(crate) async fn cut(&self, skipping_hooks: bool) -> bool {
        let imp = self.imp();
        let core = imp.core.borrow().clone();
        let Some(core) = core else { return false };
        if !imp.is_cuttable.get() {
            return false;
        }
        let reference = self.session();
        let before_delete = if skipping_hooks {
            BeforeDelete::Skip
        } else {
            BeforeDelete::Run
        };
        self.set_cutting(true);
        self.set_hook_failure(None);
        self.set_problem(None);
        info!(session = %reference, skipping_hooks, "cutting a session");
        let outcome = core.cut_session(&reference, before_delete).await;
        self.set_cutting(false);
        match outcome {
            Ok(cut) if cut.left.is_empty() => {
                info!(session = %reference, "cut a session");
                true
            }
            Ok(cut) => {
                info!(session = %reference, left = cut.left.len(), "cut a session partly");
                imp.partial.replace(Some(PartlyCut::of(&self.name(), &cut)));
                self.notify_partly_cut();
                self.update();
                false
            }
            Err(CoreError::Api(error)) if error.kind == ErrorKind::HookFailed => {
                info!(session = %reference, "a before_delete hook failed, so nothing was cut");
                self.set_hook_failure(Some(error.message));
                false
            }
            Err(error) => {
                info!(%error, session = %reference, "the core refused to cut the session");
                self.set_problem(Some(error.to_string()));
                false
            }
        }
    }

    fn set_cutting(&self, is_cutting: bool) {
        if self.imp().is_cutting.replace(is_cutting) != is_cutting {
            self.notify_is_cutting();
        }
        self.update();
    }

    fn set_hook_failure(&self, failure: Option<String>) {
        if *self.imp().hook_failure.borrow() != failure {
            self.imp().hook_failure.replace(failure);
            self.notify_hook_failure();
        }
    }

    fn set_problem(&self, problem: Option<String>) {
        if *self.imp().problem.borrow() != problem {
            self.imp().problem.replace(problem);
            self.notify_problem();
        }
    }

    /// Sets whether Cut can go ahead now.
    fn update(&self) {
        let imp = self.imp();
        let can_cut = imp.losses.borrow().is_some()
            && !imp.is_cutting.get()
            && imp.partial.borrow().is_none();
        if imp.is_cuttable.replace(can_cut) != can_cut {
            self.notify_can_cut();
        }
    }
}
