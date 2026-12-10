# Linux app structure

Where code goes in `apps/linux`, and what each part may depend on. Why: [ADR-0017](../../docs/adr/0017-linux-app-as-a-model-crate-and-a-gtk-crate.md) and [ADR-0016](../../docs/adr/0016-on-linux-the-gtk-app-is-the-host.md). How to write the gtk-rs itself: the `gtk-rs-skills` skill.

## Layout

```
apps/linux/
├── model/                         # crate dailies-linux-model: no GTK
│   ├── src/
│   │   ├── lib.rs                 # re-exports the model's public types
│   │   ├── core.rs                # the trait the model reaches the core through, and its dailies-core impl
│   │   ├── host_model.rs          # HostModel: the snapshot, the selection, dialogs, the quit confirmation
│   │   └── <feature>.rs           # model objects one feature needs (GObjects with properties)
│   └── tests/                     # against a fake core
└── app/                           # crate dailies-linux: the binary
    ├── build.rs                   # Blueprint → .ui, style.css from the colour tokens, GResource bundle
    ├── data/
    │   ├── resources.gresource.xml
    │   ├── icons/                 # hicolor app icon, made from design/logo/ by scripts/make-logo
    │   └── <app-id>.desktop       # installed by scripts/install-linux
    └── src/
        ├── main.rs                # thin: tracing, resources, the tokio runtime, the host, run
        ├── application.rs         # the adw::Application subclass: single instance, actions, quit
        └── ui/
            ├── window/  sidebar/  home/  session/  new_session/  add_project/
            ├── keep/  cut/  changes/  environment/  terminal/  settings/
            ├── shortcuts/         # every keyboard shortcut, which its bindings and Keyboard Shortcuts read
            ├── style/             # rules.css: the app's own CSS rules, in the tokens' named colours
            └── shared/            # widgets two or more features use
```

Each widget is one `.rs` (its `mod imp`, its wrapper, its methods) with its `.blp` beside it, both named after the widget in snake_case (`session_header.rs`, `session_header.blp`). A widget that only draws itself in `snapshot`, with no children, has no `.blp` (`sidebar/logo_mark.rs`), nor does one built from data rather than laid out (`shortcuts/shortcuts_window.rs`, from the list of shortcuts). A feature folder's `mod.rs` re-exports its public widgets.

## Where a change goes

| You are adding | Put it in |
|---|---|
| A screen, dialog, or part of one | A widget subclass with its own `.blp` in `app/src/ui/<feature>/` |
| A new feature area | A new folder in `app/src/ui/`, matching the macOS feature folder's name |
| A widget a second feature now needs | Move it to `app/src/ui/shared/` |
| A colour | `design/color.tokens.json` first (ADR-0011); `build.rs` turns it into CSS |
| A CSS rule | `app/src/ui/style/rules.css`, using the tokens' named colours (`@dailies_state_red_dot`); `build.rs` appends it to `style.css`, and `style-dark.css` turns it dark |
| App state, a call to the core, refresh or selection logic | `model/`, as a property or method on a model object, with a test against the fake core |
| How a core record reads on screen (a label, a notice, a colour family) | A function in the feature's folder, or `ui/shared/` when two features use it |
| State only widgets need, such as the open terminals | The widget that owns it (`ui/terminal/`), not the model |
| A menu entry, shortcut, or app lifecycle code | An action in `application.rs` or the window; a shortcut's keys go in `ui/shortcuts/list.rs`, where it is bound from |
| A new `.blp` | Also into `build.rs`'s list and `resources.gresource.xml` |

## Dependency rules

- `dailies-linux-model` never depends on `gtk4`, `libadwaita` or `vte4`. It holds the core behind its own trait, not as `dailies_core::Core`, so tests pass a fake.
- Widgets reach the core only through the model, never by calling `dailies-core` themselves. `main.rs` starts the host and hands the core to the model; nothing else in `dailies-linux` names `dailies-core`.
- Children never call methods on their parent: they activate an action or emit a signal.
- `imp` fields stay private; other modules use the wrapper's methods.
- Logic that decides something (what a session can do, what a branch is called, which defaults apply) belongs in the Rust core, not in either crate (architecture principle 1). The app renders what the core returns.

## Conventions

- Crate features stay at the Ubuntu 24.04 floor: `gtk4` `v4_14`, `libadwaita` `v1_5`, `vte4` `v0_76`. `scripts/install-linux` checks the same floors with `pkg-config` and names their Ubuntu packages, as do the CI job and `CONTRIBUTING.md`: change them together.
- Every model object that widgets show is a GObject with `#[derive(glib::Properties)]`; widgets bind to its properties.
- New model behaviour gets a test in `model/tests/` with the fake core, with no display. Widget tests stay few: they need a display, so they run on GTK's test thread through `gtk::test_synced` and pass without running when there is none (`ui/changes/diff_text.rs`).
- Both crates opt into the workspace lints (`[lints] workspace = true`).
- Verify as the Ubuntu CI job does: `xvfb-run -a scripts/check fmt linux` (clippy with warnings as errors and the tests of both crates, the widget tests on Xvfb's display), then `dbus-run-session -- xvfb-run -a scripts/smoke-linux-app`, which runs the app as the host.
