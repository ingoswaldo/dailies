//! The core's project preview of a folder, as the model words it: a row per thing Dailies
//! detected, with its evidence; the `.dailies.toml` adding writes or finds; and the
//! effective config, or why the config is invalid.

use adw::prelude::*;
use adw::subclass::prelude::*;
use dailies_linux_model::{PreviewFinding, ProjectPreview as Preview};
use gtk::glib;

mod imp {
    use adw::subclass::prelude::*;
    use gtk::glib;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/dev/dailies/Dailies/ui/add_project/project_preview.ui")]
    pub struct ProjectPreview {
        #[template_child]
        pub(super) findings_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) findings: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub(super) config_file_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub(super) config_file_heading: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) config_file_text: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) config_file_note: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) effective_config: TemplateChild<gtk::Label>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ProjectPreview {
        const NAME: &'static str = "DailiesProjectPreview";
        type Type = super::ProjectPreview;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ProjectPreview {}
    impl WidgetImpl for ProjectPreview {}
    impl BoxImpl for ProjectPreview {}
}

glib::wrapper! {
    pub struct ProjectPreview(ObjectSubclass<imp::ProjectPreview>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl ProjectPreview {
    /// Shows `preview`; hidden without one, or when the core refuses the folder, since
    /// there is nothing else to show then.
    pub fn show(&self, preview: Option<&Preview>) {
        let imp = self.imp();
        let Some(preview) = preview.filter(|preview| preview.folder_problem.is_none()) else {
            self.set_visible(false);
            return;
        };
        imp.findings.remove_all();
        for finding in &preview.findings {
            imp.findings.append(&finding_row(finding));
        }
        imp.findings_section
            .set_visible(!preview.findings.is_empty());
        // Without a file, such as when its folder is unreadable, the section goes.
        if let Some(file) = &preview.config_file {
            imp.config_file_heading.set_label(&file.heading);
            imp.config_file_text.set_label(&file.text);
            imp.config_file_note.set_label(&file.note);
        }
        imp.config_file_section
            .set_visible(preview.config_file.is_some());
        let (config, is_problem) = match (&preview.config_problem, &preview.effective_config) {
            (Some(problem), _) => (problem.as_str(), true),
            (None, Some(config)) => (config.as_str(), false),
            (None, None) => ("", false),
        };
        imp.effective_config.set_label(config);
        if is_problem {
            imp.effective_config.add_css_class("error");
        } else {
            imp.effective_config.remove_css_class("error");
        }
        self.set_visible(true);
    }
}

/// A row with what Dailies detected and, under it, what showed it.
fn finding_row(finding: &PreviewFinding) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(&finding.label)
        .subtitle(&finding.evidence)
        .use_markup(false)
        .subtitle_selectable(true)
        .build();
    // Decorative: every row is something Dailies found.
    let found = gtk::Image::builder()
        .icon_name("object-select-symbolic")
        .css_classes(["success"])
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    row.add_prefix(&found);
    row
}
