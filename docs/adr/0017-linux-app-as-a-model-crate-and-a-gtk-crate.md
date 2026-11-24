# The Linux app is a model crate and a GTK crate, in the GNOME style

`apps/linux` keeps the macOS app's layers ([ADR-0012](0012-macos-app-as-one-package-with-layered-modules.md)) and writes the GTK side the way current GNOME Rust apps do. It is two crates in the Cargo workspace:

| Crate | Holds | May depend on |
|---|---|---|
| `dailies-linux-model` (`apps/linux/model`) | The app state as GObjects with properties: the snapshot, the selection, which dialog is open, the quit confirmation. It reaches the core through a trait it defines, which `dailies-core` implements here and tests fake. | `dailies-core`, `glib`, `gio`, `async-channel`, `tokio` |
| `dailies-linux` (`apps/linux/app`) | The binary: the `adw::Application`, the window, one widget per screen, terminals, styles. | `dailies-linux-model`, `dailies-core` (only to start the host), `gtk4`, `libadwaita`, `vte4`, `glib`, `gio` |

Inside `dailies-linux`, each screen or part of one is a GObject subclass (`mod imp` plus `glib::wrapper!`) with a composite template in Blueprint (`.blp`) beside its `.rs`, in a folder per feature, as on macOS. `build.rs` compiles the Blueprint files with `blueprint-compiler` and bundles them, `style.css` and `style-dark.css` (made from `design/color.tokens.json`, [ADR-0011](0011-colour-palette-as-design-tokens.md)) and the icons into a GResource with `glib-build-tools`. State flows down as properties the widgets bind to; behaviour flows up as actions (`app.*`, `win.*`). The core keeps its own tokio runtime: the model spawns calls onto it and awaits them with `glib::spawn_future_local`, and core events reach the main thread over an `async_channel`.

A reader might expect one crate with `model/` and `ui/` folders, as architecture §4.13 first drew it. Rust modules inside one crate can all `use gtk`, so the folders would only ask for the layering that Swift targets enforce on macOS. A crate without a GTK dependency makes the rule a compile error, and keeps the model's tests free of a display.

A reader might also expect Meson, Flatpak and GSettings, the standard GNOME setup. Dailies ships neither through Flathub nor as a sandboxed app ([ADR-0016](0016-on-linux-the-gtk-app-is-the-host.md) makes the app the host, which runs worktrees, databases and agents on the user's machine), and its settings belong to the core. Cargo plus `build.rs` plus `scripts/install-linux` covers what Meson would.

## Considered Options

- **One crate, `model/` and `ui/` folders.** What §4.13 described. Rejected: nothing stops a widget from calling the core or the model from importing GTK.
- **A model crate of plain Rust structs, no glib.** Rejected: widgets would need a second, GObject copy of the state to bind to, and a hand-written "changed" mechanism. glib's properties are the GTK counterpart of Swift's `@Observable`, and glib doesn't need a display.
- **Relm4** (Elm-style components over gtk-rs). Rejected: it puts its own state-and-message framework next to the model layer the core already feeds, and most large GNOME Rust apps, and the gtk-rs book, use plain gtk-rs.
- **`.ui` XML templates, or widgets built in code.** Rejected for Blueprint: XML is verbose and hard to edit well, and code-built screens mix layout with behaviour. Blueprint costs a build tool, `blueprint-compiler`, which Ubuntu 24.04 packages (0.12, universe).
- **Meson and Flatpak.** Deferred, not rejected: revisit if Dailies is ever offered on Flathub, which would also mean living with the sandbox.

## Consequences

- The workspace's `members` gains `apps/linux/*`; `scripts/check` leaves both crates out on macOS, and the Ubuntu CI job installs `libgtk-4-dev`, `libadwaita-1-dev`, `libvte-2.91-gtk4-dev` and `blueprint-compiler` before building, linting and testing them.
- The version floor is Ubuntu 24.04: crate features `gtk4` `v4_14`, `libadwaita` `v1_5`, `vte4` `v0_76`. Widgets newer than that (`adw::Spinner`, `adw::ToggleGroup`, libadwaita's CSS variables) wait until the floor moves.
- Agents write the GTK side with the `gtk-rs-skills` skill, vendored from [leinardi/gtk-rs-skills](https://github.com/leinardi/gtk-rs-skills) and trimmed ([research](../research/linux-gtk-agent-skill.md)); `.ai/rules/linux-structure.md` is the checklist for where code goes.
- Model tests build the model with a fake core and drive it by sending events, like `DailiesModelTests`; widget tests are few, with `#[gtk::test]`, and need a display (`xvfb-run` in CI).
