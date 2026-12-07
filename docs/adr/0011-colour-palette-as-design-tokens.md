# The colour palette lives in one design-tokens file

The palette is kept once, in `design/color.tokens.json`, in the Design Tokens (DTCG 2025.10) format, with each colour named by role (`text.muted`, `accent.text`) rather than by value. Each token's `$value` is its dark-mode colour and `$extensions['dailies.modes'].light` its light-mode colour. Every shell (SwiftUI, GTK, WinUI) gets its colours from this file in its own native form: dynamic `Color`s, libadwaita's `style.css`/`style-dark.css`, XAML `ThemeDictionaries`. Each toolkit then switches between light and dark with the system appearance by itself. Row-state colours are keyed by the core's `ColourFamily`: the core says which family a state belongs to, and the tokens say what that family looks like.

## Considered Options

- **Palette as Rust constants exported through `dailies-ffi`.** Rejected: colours are rendering, which the shells own (architecture principle 1), and colours fetched from the core at runtime would bypass each toolkit's own light/dark switching, so every shell would have to rebuild it.
- **Hand-maintained colours in each shell.** Rejected: three copies of about 80 colour pairs drift apart, and a hex value in Swift or XAML doesn't say what it is for.
- **Style Dictionary to generate the shells' files.** Deferred, not rejected: it is the usual tool, but it brings a Node toolchain into a Rust, Swift and C# repo for one file. Keeping the standard DTCG format means it can be adopted later without rewriting the tokens.
- **One file per mode** (`dark.tokens.json`, `light.tokens.json`). Rejected: two parallel files drift, and side-by-side values are easier to review.

## Consequences

- Token names are a contract between the shells: renaming one means changing every shell that uses it.
- A colour change goes into `design/color.tokens.json` first; no shell hard-codes a palette value.
- Until a generator exists, the macOS shell's `Theme.swift` mirrors the file by hand. A generator, with `scripts/check` failing when its output is stale, comes when a second shell needs the palette.
- `prototype/prototype-light.html` is a snapshot and is no longer regenerated from `prototype.html`.
