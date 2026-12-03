//! The Environment tab's Setup card: the model's [`SetupCard`] of the selected session.
//! Its rows are made again only when the card changes, so a selection in one of them
//! survives the tab's refreshes.

use adw::subclass::prelude::*;
use dailies_linux_model::{SetupCard as SetupCardModel, SetupStepRow, SetupStepState};
use gtk::glib;
use gtk::prelude::*;

use crate::ui::shared::text;

mod imp {
    use std::cell::RefCell;

    use adw::subclass::prelude::*;
    use dailies_linux_model::SetupCard as SetupCardModel;
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/environment/setup_card.ui")]
    pub struct SetupCard {
        #[template_child]
        pub(super) steps: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) notice: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) ready_in: TemplateChild<gtk::Label>,
        /// The card it shows, to make its rows again only when it changes.
        pub(super) shown: RefCell<Option<SetupCardModel>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SetupCard {
        const NAME: &'static str = "DailiesSetupCard";
        type Type = super::SetupCard;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SetupCard {}
    impl WidgetImpl for SetupCard {}
    impl BoxImpl for SetupCard {}
}

glib::wrapper! {
    pub struct SetupCard(ObjectSubclass<imp::SetupCard>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl SetupCard {
    /// Shows `card`, the model's Setup card of the selected session.
    pub fn show(&self, card: &SetupCardModel) {
        let imp = self.imp();
        if imp.shown.borrow().as_ref() == Some(card) {
            return;
        }
        text::show(&imp.notice, card.notice.as_deref());
        text::show(&imp.ready_in, card.ready_in.as_deref());
        let steps = &*imp.steps;
        while let Some(child) = steps.first_child() {
            steps.remove(&child);
        }
        steps.set_visible(!card.steps.is_empty());
        for step in &card.steps {
            steps.append(&step_row(step));
        }
        imp.shown.replace(Some(card.clone()));
    }
}

/// `step`'s row: its mark, then its label and duration over what it did and why it failed.
fn step_row(step: &SetupStepRow) -> gtk::Box {
    let row = gtk::Box::builder()
        .spacing(10)
        .css_classes(["setup-step"])
        .build();
    row.append(&mark(step.state));
    let words = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .build();
    let head = gtk::Box::builder().spacing(8).build();
    head.append(
        &gtk::Label::builder()
            .label(&step.label)
            .xalign(0.0)
            .hexpand(true)
            .wrap(true)
            .selectable(true)
            .build(),
    );
    if let Some(duration) = &step.duration {
        head.append(
            &gtk::Label::builder()
                .label(duration)
                .valign(gtk::Align::Start)
                .css_classes(["caption", "setup-faint"])
                .build(),
        );
    }
    words.append(&head);
    if let Some(detail) = &step.detail {
        words.append(&wrapped(detail, &["caption", "setup-faint"]));
    }
    if let Some(error) = &step.error {
        words.append(&wrapped(error, &["caption", "monospace", "setup-error"]));
    }
    row.append(&words);
    row
}

/// A selectable label of `text` that wraps anywhere, styled with `classes`.
fn wrapped(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .css_classes(classes)
        .build()
}

/// What marks a step `state`: a tick, a spinner or a cross, named for a screen reader.
fn mark(state: SetupStepState) -> gtk::Widget {
    let (widget, said): (gtk::Widget, &str) = match state {
        SetupStepState::Done => (icon("object-select-symbolic", "success"), "Done"),
        SetupStepState::Running => (
            gtk::Spinner::builder().spinning(true).build().upcast(),
            "Running",
        ),
        SetupStepState::Failed => (icon("window-close-symbolic", "error"), "Failed"),
    };
    widget.set_size_request(16, 16);
    widget.set_valign(gtk::Align::Start);
    widget.update_property(&[gtk::accessible::Property::Label(said)]);
    widget
}

fn icon(name: &str, class: &str) -> gtk::Widget {
    gtk::Image::builder()
        .icon_name(name)
        .css_classes([class])
        .accessible_role(gtk::AccessibleRole::Img)
        .build()
        .upcast()
}
