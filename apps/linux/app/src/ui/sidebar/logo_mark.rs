//! The Branch D mark: a capital D drawn as a git graph, from `design/logo/mark.svg`. Its
//! straight side is the base branch, its bowl a session branch that leaves it and merges
//! back, and its large dot the merge, Keep. The tests check it still draws the master.
//! Drawn in the widget's CSS colour
//! (`accent.logo`, from `style.css`), with the ringed dots' holes cut out so what is behind
//! it shows through. Decorative: the row it is in names it.

use gtk::prelude::*;
use gtk::{glib, graphene, gsk};

/// The master's grid: the mark is drawn on 64 × 64.
const GRID: f32 = 64.0;

/// The base branch: the D's straight side.
const BASE_BRANCH: &str = "M16 5 V59";
/// The session branch: it leaves the base branch, bows out and merges back.
const SESSION_BRANCH: &str = "M16 14 H28 A18 18 0 0 1 28 50 H16";
/// Both branches are stroked this wide, with round caps and joins.
const BRANCH_WIDTH: f32 = 5.5;

/// Where the branch leaves, a commit on it, and the merge.
const DOTS: [(f32, f32, f32); 3] = [(16.0, 14.0, 6.0), (46.0, 32.0, 6.0), (16.0, 50.0, 7.0)];

/// The holes in the two ringed dots.
const HOLES: [(f32, f32, f32); 2] = [(16.0, 14.0, 2.4), (46.0, 32.0, 2.4)];

mod imp {
    use gtk::glib;
    use gtk::subclass::prelude::*;

    #[derive(Debug, Default)]
    pub struct LogoMark;

    #[glib::object_subclass]
    impl ObjectSubclass for LogoMark {
        const NAME: &'static str = "DailiesLogoMark";
        type Type = super::LogoMark;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("dailies-logo-mark");
            klass.set_accessible_role(gtk::AccessibleRole::Presentation);
        }
    }

    impl ObjectImpl for LogoMark {}

    impl WidgetImpl for LogoMark {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            super::draw(&self.obj(), snapshot);
        }
    }
}

glib::wrapper! {
    pub struct LogoMark(ObjectSubclass<imp::LogoMark>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// A path of circles, each `(x, y, radius)`.
fn circles(centres_and_radii: &[(f32, f32, f32)]) -> gsk::Path {
    let builder = gsk::PathBuilder::new();
    for &(x, y, radius) in centres_and_radii {
        builder.add_circle(&graphene::Point::new(x, y), radius);
    }
    builder.to_path()
}

/// Draws the mark in the largest square that fits `mark`, centred.
#[expect(
    clippy::cast_precision_loss,
    reason = "a widget's size in pixels is far below 2^23"
)]
fn draw(mark: &LogoMark, snapshot: &gtk::Snapshot) {
    let (width, height) = (mark.width() as f32, mark.height() as f32);
    let side = width.min(height);
    if side <= 0.0 {
        return;
    }
    let colour = mark.color();
    let branches = gsk::Path::parse(&format!("{BASE_BRANCH} {SESSION_BRANCH}"))
        .expect("the mark's branches are a path");
    let stroke = gsk::Stroke::new(BRANCH_WIDTH);
    stroke.set_line_cap(gsk::LineCap::Round);
    stroke.set_line_join(gsk::LineJoin::Round);

    snapshot.save();
    snapshot.translate(&graphene::Point::new(
        (width - side) / 2.0,
        (height - side) / 2.0,
    ));
    snapshot.scale(side / GRID, side / GRID);
    // The holes are the mask, inverted: the mark shows everywhere else.
    snapshot.push_mask(gsk::MaskMode::InvertedAlpha);
    snapshot.append_fill(&circles(&HOLES), gsk::FillRule::Winding, &colour);
    snapshot.pop();
    snapshot.append_stroke(&branches, &stroke, &colour);
    snapshot.append_fill(&circles(&DOTS), gsk::FillRule::Winding, &colour);
    snapshot.pop();
    snapshot.restore();
}

#[cfg(test)]
mod tests {
    use super::{BASE_BRANCH, BRANCH_WIDTH, DOTS, HOLES, SESSION_BRANCH};

    /// The master every Dailies mark and app icon comes from.
    const MASTER: &str = include_str!("../../../../../../design/logo/mark.svg");

    #[test]
    fn the_mark_draws_the_master_in_design_logo() {
        assert!(MASTER.contains(&format!("d=\"{BASE_BRANCH}\"")));
        assert!(MASTER.contains(&format!("d=\"{SESSION_BRANCH}\"")));
        assert!(MASTER.contains(&format!("stroke-width=\"{BRANCH_WIDTH}\"")));
        for (x, y, radius) in DOTS.iter().chain(&HOLES) {
            let circle = format!("<circle cx=\"{x}\" cy=\"{y}\" r=\"{radius}\"");
            assert!(MASTER.contains(&circle), "the master has no {circle}");
        }
    }
}
