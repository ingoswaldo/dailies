//! A session's row state on screen: its dot and its words, in the colour the core picked, from
//! the colour tokens' `state.<colour>.dot` and `state.<colour>.text` (`ui/style/rules.css`).

use dailies_linux_model::StateColour;
use gtk::prelude::*;

/// The style class of `colour`, which `rules.css` gives each `.state-dot` and `.state-text`.
pub fn colour_class(colour: StateColour) -> &'static str {
    match colour {
        StateColour::Red => "red",
        StateColour::Amber => "amber",
        StateColour::Green => "green",
        StateColour::Blue => "blue",
        StateColour::Grey => "grey",
    }
}

/// Shows `widget`, a `.state-dot` or a `.state-text`, in `colour`.
pub fn paint(widget: &impl IsA<gtk::Widget>, colour: StateColour) {
    widget.add_css_class(colour_class(colour));
}
