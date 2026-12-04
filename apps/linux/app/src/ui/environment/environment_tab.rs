//! A worktree session's Environment tab: the model's [`EnvironmentTab`] of the selected
//! session, shown again each time it changes, with its Database, Env values and Setup cards
//! beside its processes. Its rows stay while the session lists the same processes, so the
//! row with the focus keeps it through every refresh. Its buttons are the tab's actions:
//! `process.restart`, `process.stop`, `process.start`, each with the process's name, after
//! which the keyboard focus stays on the row; and the status bar's
//! `environment.restart-all`, `environment.stop` and `environment.start`, after which it
//! stays on the status bar.

use std::future::Future;

use adw::subclass::prelude::*;
use dailies_linux_model::{
    EnvironmentAction, EnvironmentTab as EnvironmentTabModel, HostModel, ProcessAction,
};
use gtk::glib;
use gtk::prelude::*;

use crate::ui::environment::ProcessRow;
use crate::ui::shared::text;

/// The rows the tab shows, in order, and the session whose processes they are.
#[derive(Debug, Default)]
struct ShownRows {
    session: String,
    rows: Vec<ProcessRow>,
}

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};

    use adw::subclass::prelude::*;
    use dailies_linux_model::{EnvironmentAction, HostModel, ProcessAction};
    use gtk::glib;
    use gtk::prelude::*;

    use crate::ui::environment::{
        DatabaseCard, EnvValuesCard, EnvironmentStatusBar, LogConsole, ProcessRow, SetupCard,
    };
    use crate::ui::shared::SideColumns;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/environment/environment_tab.ui")]
    pub struct EnvironmentTab {
        #[template_child]
        pub(super) pages: TemplateChild<gtk::Stack>,
        #[template_child]
        pub(super) reading: TemplateChild<gtk::Spinner>,
        #[template_child]
        pub(super) status_bar: TemplateChild<EnvironmentStatusBar>,
        #[template_child]
        pub(super) problem: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) processes: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) empty_notice: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) logs_title: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) logs_notice: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) console: TemplateChild<LogConsole>,
        #[template_child]
        pub(super) database: TemplateChild<DatabaseCard>,
        #[template_child]
        pub(super) env_values: TemplateChild<EnvValuesCard>,
        #[template_child]
        pub(super) setup: TemplateChild<SetupCard>,
        pub(super) model: OnceCell<HostModel>,
        pub(super) rows: RefCell<super::ShownRows>,
        /// It is selecting the row of the process the model shows, which isn't the user
        /// choosing one.
        pub(super) is_selecting: Cell<bool>,
        /// Connected to the model, which outlives the tab's widgets.
        pub(super) handlers: RefCell<Vec<(glib::Object, glib::SignalHandlerId)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for EnvironmentTab {
        const NAME: &'static str = "DailiesEnvironmentTab";
        type Type = super::EnvironmentTab;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            DatabaseCard::ensure_type();
            EnvValuesCard::ensure_type();
            EnvironmentStatusBar::ensure_type();
            LogConsole::ensure_type();
            SetupCard::ensure_type();
            SideColumns::ensure_type();
            klass.bind_template();
            for (name, action) in [
                ("environment.restart-all", EnvironmentAction::RestartAll),
                ("environment.stop", EnvironmentAction::Stop),
                ("environment.start", EnvironmentAction::Start),
            ] {
                klass.install_action(name, None, move |tab, _, _| {
                    tab.act_on_environment(action);
                });
            }
            for (name, action) in [
                ("process.restart", ProcessAction::Restart),
                ("process.stop", ProcessAction::Stop),
                ("process.start", ProcessAction::Start),
            ] {
                klass.install_action(
                    name,
                    Some(glib::VariantTy::STRING),
                    move |tab, _, target| {
                        if let Some(process) = target.and_then(glib::Variant::get::<String>) {
                            tab.act(process, action);
                        }
                    },
                );
            }
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for EnvironmentTab {
        fn constructed(&self) {
            self.parent_constructed();
            self.processes.connect_row_selected(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |_, row| {
                    let Some(row) = row.and_then(|row| row.downcast_ref::<ProcessRow>()) else {
                        return;
                    };
                    if !imp.is_selecting.get()
                        && let Some(model) = imp.model.get()
                    {
                        model.show_logs_of(row.process());
                    }
                }
            ));
        }

        fn dispose(&self) {
            for (object, handler) in self.handlers.take() {
                object.disconnect(handler);
            }
        }
    }

    impl WidgetImpl for EnvironmentTab {}
    impl BinImpl for EnvironmentTab {}
}

glib::wrapper! {
    pub struct EnvironmentTab(ObjectSubclass<imp::EnvironmentTab>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl EnvironmentTab {
    /// Shows the Environment tab of the worktree session `model` selects, as the core
    /// reports it.
    pub fn set_model(&self, model: &HostModel) {
        let imp = self.imp();
        imp.model
            .set(model.clone())
            .expect("the tab shows one model");
        imp.console.set_model(model);
        imp.database.set_model(model);
        let changed = model.connect_environment_tab_notify(glib::clone!(
            #[weak(rename_to = tab)]
            self,
            move |model| tab.show(model.environment_tab().as_ref())
        ));
        imp.handlers
            .borrow_mut()
            .push((model.clone().upcast(), changed));
        self.show(model.environment_tab().as_ref());
    }

    /// Shows `tab`; a spinner until the core was read, and on a screen without the tab.
    fn show(&self, tab: Option<&EnvironmentTabModel>) {
        let imp = self.imp();
        let Some(tab) = tab else {
            imp.pages.set_visible_child_name("reading");
            imp.reading.set_spinning(true);
            imp.console.show(None);
            return;
        };
        imp.reading.set_spinning(false);
        imp.pages.set_visible_child_name("tab");
        imp.status_bar.show(&tab.status);
        let was = imp.problem.label();
        text::show(&imp.problem, tab.problem.as_deref());
        // The focus stays where it was: a screen reader says it now.
        if let Some(problem) = &tab.problem
            && was != *problem
        {
            self.announce(problem, gtk::AccessibleAnnouncementPriority::High);
        }
        text::show(&imp.empty_notice, tab.empty_notice.as_deref());
        imp.processes.set_visible(!tab.processes.is_empty());
        self.show_rows(tab);
        imp.logs_title
            .set_label(&tab.shown_process.as_ref().map_or_else(
                || "Logs".to_owned(),
                |process| format!("Logs \u{b7} {process}"),
            ));
        text::show(&imp.logs_notice, tab.logs_notice.as_deref());
        imp.console.set_visible(tab.logs_notice.is_none());
        imp.console.show(tab.logs.as_ref());
        imp.database.show(&tab.session, &tab.database);
        imp.env_values.show(&tab.env_values);
        imp.setup.show(&tab.setup);
    }

    /// Shows `tab`'s processes in their rows, made again only when it lists others, and
    /// selects the row whose logs show.
    fn show_rows(&self, tab: &EnvironmentTabModel) {
        let imp = self.imp();
        let is_same = {
            let shown = imp.rows.borrow();
            shown.session == tab.session
                && shown
                    .rows
                    .iter()
                    .map(ProcessRow::process)
                    .eq(tab.processes.iter().map(|row| row.name.as_str()))
        };
        if !is_same {
            imp.processes.remove_all();
            let rows: Vec<ProcessRow> = tab
                .processes
                .iter()
                .map(|row| ProcessRow::new(&row.name))
                .collect();
            for row in &rows {
                imp.processes.append(row);
            }
            imp.rows.replace(ShownRows {
                session: tab.session.clone(),
                rows,
            });
        }
        let rows = imp.rows.borrow().rows.clone();
        for (widget, row) in rows.iter().zip(&tab.processes) {
            widget.show(row);
        }
        let shown = tab
            .shown_process
            .as_deref()
            .and_then(|process| self.row_of(process));
        imp.is_selecting.set(true);
        imp.processes.select_row(shown.as_ref());
        imp.is_selecting.set(false);
    }

    /// The row of `process`, if it shows one.
    fn row_of(&self, process: &str) -> Option<ProcessRow> {
        self.imp()
            .rows
            .borrow()
            .rows
            .iter()
            .find(|row| row.process() == process)
            .cloned()
    }

    /// Runs `call` with the model on the main loop.
    fn with_model<F, Call>(&self, call: F)
    where
        F: FnOnce(HostModel) -> Call,
        Call: Future<Output = ()> + 'static,
    {
        if let Some(model) = self.imp().model.get().cloned() {
            glib::spawn_future_local(call(model));
        }
    }

    /// Chooses `action` for `process`, then gives the focus back to its row: the button
    /// that had it may have gone.
    fn act(&self, process: String, action: ProcessAction) {
        let tab = self.downgrade();
        self.with_model(|model| async move {
            model.act_on_process(&process, action).await;
            let Some(tab) = tab.upgrade() else { return };
            if let Some(row) = tab.row_of(&process)
                && row.is_drawable()
            {
                row.focus_after(action);
            }
        });
    }

    /// Chooses `action` for the whole environment, then gives the focus back to the status
    /// bar, or to the tab when none of its buttons can take it.
    fn act_on_environment(&self, action: EnvironmentAction) {
        let tab = self.downgrade();
        self.with_model(|model| async move {
            model.act_on_environment(action).await;
            let Some(tab) = tab.upgrade() else { return };
            let status_bar = &tab.imp().status_bar;
            if status_bar.is_drawable() && !status_bar.focus_after(action) {
                tab.grab_focus();
            }
        });
    }
}
