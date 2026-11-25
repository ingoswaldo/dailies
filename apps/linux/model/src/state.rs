//! A session's row state as the app shows it: [`StateColour`], the colour it shows in,
//! which the widgets turn into the colour tokens' `state.<colour>.dot` and
//! `state.<colour>.text` (ADR-0011), and what a screen reader reads for a session's row.

use dailies_core::view_models::ColourFamily;

/// The colour family the core picked for a session's row state.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, glib::Enum)]
#[enum_type(name = "DailiesStateColour")]
pub enum StateColour {
    Red,
    Amber,
    Green,
    Blue,
    #[default]
    Grey,
}

impl From<ColourFamily> for StateColour {
    fn from(colour: ColourFamily) -> Self {
        match colour {
            ColourFamily::Red => Self::Red,
            ColourFamily::Amber => Self::Amber,
            ColourFamily::Green => Self::Green,
            ColourFamily::Blue => Self::Blue,
            ColourFamily::Grey => Self::Grey,
        }
    }
}

/// What a screen reader reads for a session's row, in the sidebar and on Home: its name,
/// its row state (which the row shows by colour too), what the row says of its agent, its
/// mode, and whether it is ready to Keep.
pub(crate) fn session_label(
    name: &str,
    state: &str,
    detail: &str,
    mode: &str,
    is_pull_request_merged: bool,
) -> String {
    let mut parts = vec![name, state, detail, mode];
    if is_pull_request_merged {
        parts.push("pull request merged, ready to Keep");
    }
    parts.retain(|part| !part.is_empty());
    parts.join(", ")
}
