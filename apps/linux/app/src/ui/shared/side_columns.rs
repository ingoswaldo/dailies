//! Two columns, as the Environment tab and the Agent tab lay out: their processes and logs or
//! their terminals, `main`, beside a side column of cards, `side`, which takes a third of the
//! width, between [`SIDE_MIN`] and [`SIDE_MAX`].
//! On a window too narrow for both, the side column flows under the main one rather than
//! squeezing it, and the tab grows taller, which the session screen scrolls. It only lays
//! out the two children its template gives it, so it has no `.blp` of its own.

use gtk::glib;
use gtk::prelude::*;

/// The narrowest the main column gets beside the side column.
const MAIN_MIN: i32 = 400;
/// The side column's width range beside the main column.
const SIDE_MIN: i32 = 300;
const SIDE_MAX: i32 = 420;
/// Between the columns, side by side or one under the other.
const SPACING: i32 = 12;

mod imp {
    use std::cell::RefCell;

    use adw::subclass::prelude::*;
    use gtk::glib;
    use gtk::prelude::*;

    #[derive(Debug, Default, glib::Properties)]
    #[properties(wrapper_type = super::SideColumns)]
    pub struct SideColumns {
        /// The column that takes the width left, on the left or on top.
        #[property(get, set = Self::set_main)]
        main: RefCell<Option<gtk::Widget>>,
        /// The column of cards, on the right or underneath.
        #[property(get, set = Self::set_side)]
        side: RefCell<Option<gtk::Widget>>,
    }

    impl SideColumns {
        fn set_main(&self, main: Option<gtk::Widget>) {
            self.replace(&self.main, main, true);
        }

        fn set_side(&self, side: Option<gtk::Widget>) {
            self.replace(&self.side, side, false);
        }

        /// Puts `child` in `slot`, in place of the child there: `first` or last, so the
        /// main column comes first for the keyboard focus and screen readers.
        fn replace(
            &self,
            slot: &RefCell<Option<gtk::Widget>>,
            child: Option<gtk::Widget>,
            first: bool,
        ) {
            if slot.borrow().as_ref() == child.as_ref() {
                return;
            }
            if let Some(old) = slot.take() {
                old.unparent();
            }
            if let Some(child) = &child {
                if first {
                    child.insert_after(&*self.obj(), None::<&gtk::Widget>);
                } else {
                    child.set_parent(&*self.obj());
                }
            }
            slot.replace(child);
            self.obj().queue_resize();
        }

        /// The children laid out now, `(main, side)`.
        pub(super) fn children(&self) -> (Option<gtk::Widget>, Option<gtk::Widget>) {
            let shown = |slot: &RefCell<Option<gtk::Widget>>| {
                slot.borrow().clone().filter(WidgetExt::should_layout)
            };
            (shown(&self.main), shown(&self.side))
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SideColumns {
        const NAME: &'static str = "DailiesSideColumns";
        type Type = super::SideColumns;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("side-columns");
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for SideColumns {
        fn dispose(&self) {
            for slot in [&self.main, &self.side] {
                if let Some(child) = slot.take() {
                    child.unparent();
                }
            }
        }
    }

    impl WidgetImpl for SideColumns {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let (main, side) = self.children();
            let (minimum, natural) = match orientation {
                gtk::Orientation::Horizontal => super::widths(main.as_ref(), side.as_ref()),
                _ => super::heights(main.as_ref(), side.as_ref(), for_size),
            };
            (minimum, natural, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let (main, side) = self.children();
            super::allocate(main.as_ref(), side.as_ref(), width, height);
        }
    }
}

glib::wrapper! {
    pub struct SideColumns(ObjectSubclass<imp::SideColumns>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// `child`'s minimum and natural size in `orientation` for `for_size`; nothing for none.
fn measured(
    child: Option<&gtk::Widget>,
    orientation: gtk::Orientation,
    for_size: i32,
) -> (i32, i32) {
    child.map_or((0, 0), |child| {
        let (minimum, natural, _, _) = child.measure(orientation, for_size);
        (minimum, natural)
    })
}

/// The columns' widths at `width`, `(main, side)`, when both fit side by side; `None` when
/// the side column flows under the main one.
fn side_by_side(main: &gtk::Widget, side: &gtk::Widget, width: i32) -> Option<(i32, i32)> {
    let main_min = measured(Some(main), gtk::Orientation::Horizontal, -1)
        .0
        .max(MAIN_MIN);
    let side_min = measured(Some(side), gtk::Orientation::Horizontal, -1)
        .0
        .max(SIDE_MIN);
    if width < main_min + SPACING + side_min {
        return None;
    }
    let side_width = (width / 3)
        .clamp(side_min, SIDE_MAX.max(side_min))
        .min(width - SPACING - main_min);
    Some((width - SPACING - side_width, side_width))
}

/// The minimum and natural widths: as narrow as the wider column, one under the other, and
/// both side by side at their natural widths.
fn widths(main: Option<&gtk::Widget>, side: Option<&gtk::Widget>) -> (i32, i32) {
    let (main_min, main_natural) = measured(main, gtk::Orientation::Horizontal, -1);
    let (side_min, side_natural) = measured(side, gtk::Orientation::Horizontal, -1);
    let minimum = main_min.max(side_min);
    let natural = if main.is_some() && side.is_some() {
        main_natural.max(MAIN_MIN) + SPACING + side_natural.clamp(SIDE_MIN, SIDE_MAX)
    } else {
        main_natural.max(side_natural)
    };
    (minimum, natural.max(minimum))
}

/// The minimum and natural heights at `width`; one column under the other when `width` is
/// unknown, the taller of the two.
fn heights(main: Option<&gtk::Widget>, side: Option<&gtk::Widget>, width: i32) -> (i32, i32) {
    let (Some(main), Some(side)) = (main, side) else {
        return measured(main.or(side), gtk::Orientation::Vertical, width);
    };
    if width >= 0
        && let Some((main_width, side_width)) = side_by_side(main, side, width)
    {
        let (main_min, main_natural) = measured(Some(main), gtk::Orientation::Vertical, main_width);
        let (side_min, side_natural) = measured(Some(side), gtk::Orientation::Vertical, side_width);
        return (main_min.max(side_min), main_natural.max(side_natural));
    }
    let (main_min, main_natural) = measured(Some(main), gtk::Orientation::Vertical, width);
    let (side_min, side_natural) = measured(Some(side), gtk::Orientation::Vertical, width);
    (
        main_min + SPACING + side_min,
        main_natural + SPACING + side_natural,
    )
}

/// Lays the columns out in `width` × `height`: side by side when both fit, each as tall as
/// the tab, else the side column at its natural height under the main one, which takes the
/// height left.
fn allocate(main: Option<&gtk::Widget>, side: Option<&gtk::Widget>, width: i32, height: i32) {
    let (Some(main), Some(side)) = (main, side) else {
        if let Some(child) = main.or(side) {
            child.allocate(width, height, -1, None);
        }
        return;
    };
    if let Some((main_width, side_width)) = side_by_side(main, side, width) {
        main.size_allocate(&gtk::Allocation::new(0, 0, main_width, height), -1);
        side.size_allocate(
            &gtk::Allocation::new(main_width + SPACING, 0, side_width, height),
            -1,
        );
        return;
    }
    let (main_min, _) = measured(Some(main), gtk::Orientation::Vertical, width);
    let (side_min, side_natural) = measured(Some(side), gtk::Orientation::Vertical, width);
    let side_height = side_natural.min(height - SPACING - main_min).max(side_min);
    let main_height = (height - SPACING - side_height).max(0);
    main.size_allocate(&gtk::Allocation::new(0, 0, width, main_height), -1);
    side.size_allocate(
        &gtk::Allocation::new(0, main_height + SPACING, width, side_height),
        -1,
    );
}
