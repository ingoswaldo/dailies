//! The `.dailies.toml` that Add project writes into a repository that has none (ADR-0004).
//! It holds only what differs from the defaults (ADR-0008): the stack preset, and the
//! default session mode when it isn't worktree.

use super::presets::Stack;
use crate::session::SessionMode;

/// The draft for a project built on `stack`, if any, whose new sessions are `mode`. Empty
/// when nothing differs from the defaults: then Add project writes no file.
pub fn draft(stack: Option<Stack>, mode: SessionMode) -> String {
    let stack = stack.map(|stack| format!("stack = \"{}\"\n", stack.as_str()));
    let mode =
        (mode != SessionMode::Worktree).then(|| format!("default_mode = \"{}\"\n", mode.as_str()));
    [stack, mode].into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::schema::Layer;

    #[test]
    fn the_draft_names_the_preset_and_a_single_default_mode() {
        for (stack, mode, text) in [
            (None, SessionMode::Worktree, ""),
            (
                Some(Stack::Laravel),
                SessionMode::Worktree,
                "stack = \"laravel\"\n",
            ),
            (None, SessionMode::Single, "default_mode = \"single\"\n"),
            (
                Some(Stack::Laravel),
                SessionMode::Single,
                "stack = \"laravel\"\ndefault_mode = \"single\"\n",
            ),
        ] {
            assert_eq!(draft(stack, mode), text, "{stack:?} {mode:?}");
        }
    }

    #[test]
    fn each_draft_reads_back_as_the_same_choices() {
        for stack in [None, Some(Stack::Laravel)] {
            for mode in [SessionMode::Worktree, SessionMode::Single] {
                let layer = Layer::parse(&draft(stack, mode)).unwrap();
                assert_eq!(layer.stack, stack);
                assert_eq!(layer.default_mode.unwrap_or(SessionMode::Worktree), mode);
            }
        }
    }
}
