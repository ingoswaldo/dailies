---
name: gtk-rs-skills
description: >
  gtk-rs guidelines for the Dailies Linux app (apps/linux): GTK 4, libadwaita
  and VTE through gtk4-rs, trimmed to what this project uses. Use when
  writing, reviewing, or refactoring the Linux app's Rust or Blueprint code,
  or any code that uses gtk::, adw::, vte4:: or glib::. Covers GObject
  subclassing, composite templates in Blueprint, clone! and memory, the
  bridge between the core's tokio runtime and the GLib main loop, actions,
  list models, libadwaita UI, CSS, VTE terminals, testing, and compile-error
  diagnosis. Invoke with /gtk-rs-skills.
license: MIT
metadata:
  author: leinardi
  upstream: https://github.com/leinardi/gtk-rs-skills
  upstream-version: "200428b (main, 2026-11-16)"
  trimmed-for: Dailies
---

# gtk-rs (Dailies)

Build the Linux app the way current GNOME Rust apps do, inside the structure Dailies chose. Picked from
[gtk-rs-skills](https://github.com/leinardi/gtk-rs-skills) at `200428b` (its `gtk-rs-development` skill and its
`gtk-rs-review` checklist), which distils the gtk-rs book and apps such as Fractal, Amberol and Shortwave. Why this
skill: `docs/research/linux-gtk-agent-skill.md`. Where code goes: `.ai/rules/linux-structure.md` and
[ADR-0017](../../../docs/adr/0017-linux-app-as-a-model-crate-and-a-gtk-crate.md). General Rust rules still come from
the `rust-skills` skill.

## Dailies overrides

These win over anything in `references/`, which was written for a Meson + Flatpak app on GNOME 50.

**Versions.** The floor is Ubuntu 24.04: GTK 4.14, libadwaita 1.5, VTE 0.76, blueprint-compiler 0.12. Crates:
`gtk4` 0.11 with feature `v4_14`, `libadwaita` 0.9 with `v1_5`, `vte4` 0.10 with `v0_76`. The references target
GTK 4.22 and libadwaita 1.9, so check every widget and method against those features before using it, in the crate
source under `~/.cargo/registry/src/`. Newer than the floor, so not available:

| Not available | Use instead |
|---|---|
| `adw::Spinner`, `adw::SpinnerPaintable` (1.6) | `gtk::Spinner` |
| `adw::ToggleGroup`, `adw::WrapBox` (1.7) | linked `gtk::ToggleButton`s, `gtk::FlowBox` |
| `adw::ShortcutsDialog` (1.8) | `gtk::ShortcutsWindow` |
| `adw::BottomSheet`, `adw::MultiLayoutView` (1.6) | `adw::NavigationSplitView`, `adw::Breakpoint` |
| libadwaita CSS variables (`var(--accent-bg-color)`, 1.6) | `@define-color` named colours, and `style-dark.css` for dark |

**No Meson, no Flatpak, no GSettings.** The app builds with Cargo alone: `build.rs` compiles the Blueprint files
with `blueprint-compiler batch-compile` and bundles them with `glib-build-tools` (the "Cargo-only alternative" in
`references/project-layout-and-build.md`). Ignore the references' Meson, Flatpak, `POTFILES.in`, metainfo and
`.Devel` profile advice, and the claim that no shipping app builds this way: the install script, not Meson,
installs the desktop file and icons. Settings belong to the core, so there is no GSettings schema: don't add one.
No requirement asks for translations yet, so strings aren't wrapped in `gettext`; keep accessibility labels and
tooltips. The references' Blueprint snippets assume blueprint-compiler 0.16 or later: check syntax newer than 0.12
against the Blueprint docs for 0.12 before relying on it.

**Layers.** Two crates (ADR-0017):

- `dailies-linux-model` holds the app state as GObjects with properties (`glib`, `gio`): the snapshot, the
  selection, which dialog is open, the quit confirmation. It never depends on `gtk4`, `libadwaita` or `vte4`, and it
  reaches the core only through the trait it defines, so its tests use a fake core and plain `cargo test`.
- `dailies-linux` holds the widgets, one composite-template subclass per screen, and binds them to the model's
  properties. Widgets never call the core; they activate an action or call the model.

**Core bridge.** `dailies-core` runs on its own tokio runtime, which the app starts in `main` and hands to the
model; it is not the references' lazy static. Actions spawn onto that runtime and the model awaits the `JoinHandle`
inside `glib::spawn_future_local`. Core events arrive on an `async_channel` whose receiver one long-lived
`glib::spawn_future_local` loop reads, updating the model's properties on the main thread.
`glib::MainContext::channel` is gone (glib 0.20); don't reach for it. Details: `references/async-and-threads.md`.

**Window.** A single-instance `adw::Application`: `activate` presents the existing window. The main window is
`adw::ApplicationWindow` with `adw::ToolbarView`, `adw::HeaderBar`, `adw::NavigationSplitView` (sidebar plus
content) and `adw::ToastOverlay`. `close-request` stops the close, asks an `adw::AlertDialog` (`choose_future`) with
the core's account of what quitting stops, then stops the host and quits; guard it against a second Ctrl+Q while
the dialog is open. Light and dark follow `adw::StyleManager`; colours come from `design/color.tokens.json`
(ADR-0011), turned into `style.css` and `style-dark.css` by `build.rs`.

**Terminals.** Agent terminals and session shells are `vte4::Terminal` widgets fed by the core's terminal API,
the way SwiftTerm is fed on macOS. See `references/vte-terminals.md`; none of the upstream references covers VTE.

**Install.** `scripts/install-linux` puts the binaries in `~/.local/bin` and the `.desktop` file and hicolor icons
under `~/.local/share`, without `sudo`. Started from the desktop, the host reads the login shell's environment.

## Rules that hold everywhere

**Threading.** GTK runs on one thread and widgets are `!Send`. Never block the main loop: core calls go to the
tokio runtime, `gio::spawn_blocking` for other blocking work, `glib::spawn_future_local` to await results on the
main thread. Worker threads never touch widgets or the model's GObjects.

**Memory.** Signal closures are `'static` and GObjects are refcounted, so a closure that captures the object owning
the signal source makes a cycle. Capture with `glib::clone!` in the attribute syntax (`#[weak]`,
`#[weak(rename_to = imp)] self`, `#[upgrade_or]`). Keep `SignalHandlerId`s and `Binding`s for anything connected
to a longer-lived object (the model, `StyleManager`) and disconnect them in `dispose`. Never hold a `RefCell` borrow
across a signal emission, `items_changed`, a callback or an `.await`. Details: `references/closures-and-lifetimes.md`.

**GObject shape.** `mod imp` plus `glib::wrapper!` listing every ancestor and interface;
`#[derive(glib::Properties)]` with `#[glib::derived_properties]`; signals in a `LazyLock<Vec<Signal>>`; every
override chains up (`parent_constructed()`, `parent_startup()`), except `dispose`, which glib chains itself.
`OnceCell` for set-once fields, `glib::WeakRef` for back-references. Keep `imp` fields private and expose typed
methods on the wrapper. Details: `references/gobject.md`.

**Data flow.** Down: properties. Up: actions or signals. The model exposes state as properties; widgets bind to
them (Blueprint `bind`, `bind_property(...).sync_create()`) rather than being set by hand from many places.
Behaviour is an action (`app.*`, `win.*`, or `klass.install_action`) so buttons, menus and shortcuts share it.
Details: `references/architecture.md`, `references/actions-and-shortcuts.md`.

**UI.** Composite templates in Blueprint, one `.blp` beside each widget's `.rs`, loaded from the GResource;
libadwaita widgets first; `gtk::ListView` with a model for anything long; style through classes and named colours,
never colours hard-coded in Rust or Blueprint. Icon-only buttons get a tooltip and an accessible label. Details:
`references/templates-and-blueprint.md`, `references/libadwaita-ui.md`, `references/lists-and-models.md`,
`references/css-drawing-animation.md`, `references/accessibility-and-i18n.md`.

**Errors.** The core and the model return `Result`; the widget layer decides how to show it (a toast for transient
failures, an `adw::AlertDialog` when the user must act) and logs once with `tracing`. A dismissed or cancelled
dialog isn't an error. `expect` only for true invariants (template children, resources compiled into the binary).

## Verify, don't recall

gtk-rs changes between 0.x releases and much code online is outdated. Before writing a call you aren't sure of,
grep the crate source cargo already downloaded (`~/.cargo/registry/src/*/gtk4-0.11.*/src/auto/`; macro syntax in
`glib-macros-*` and `gtk4-macros-*`) and confirm with `cargo check`. A call that won't compile: look it up in
`references/compile-traps.md` first. Code that looks old: `references/deprecated-apis.md`.

## Which reference to open

| Task or symptom | Reference |
|---|---|
| App and window structure, module layout, where state lives, errors, logging | `references/architecture.md` |
| Subclassing, properties, signals, enums and boxed types, interfaces | `references/gobject.md` |
| `clone!`, weak refs, leaks, handler disconnects, `RefCell` panics, dispose | `references/closures-and-lifetimes.md` |
| UI freezes, background work, tokio, channels, cancellation, async dialogs | `references/async-and-threads.md` |
| Cargo setup, `build.rs`, GResource, Blueprint build, desktop file, icons | `references/project-layout-and-build.md` (section 6 is Dailies' route) |
| Blueprint syntax, composite templates, template callbacks, bindings, expressions | `references/templates-and-blueprint.md` |
| Actions, menus, accelerators, shortcuts window | `references/actions-and-shortcuts.md` |
| `ListView`, factories, filters and sorters, custom `ListModel`, boxed lists | `references/lists-and-models.md` |
| Adaptive layout, navigation, dialogs, toasts, style manager | `references/libadwaita-ui.md` |
| CSS, style classes, custom drawing, animations | `references/css-drawing-animation.md` |
| Agent terminals and session shells | `references/vte-terminals.md` |
| Tests, headless runs, inspector, criticals, leaks | `references/testing-and-debugging.md` |
| Accessibility | `references/accessibility-and-i18n.md` |
| A gtk-rs call doesn't compile | `references/compile-traps.md` |
| Old API, "is this still current?" | `references/deprecated-apis.md` |
| Reviewing a diff or PR that touches the Linux app | `references/review-checklist.md` |

Load only what the task needs. The references sometimes point to upstream files that weren't vendored
(`document-apps.md`, `text-editing.md`, `clipboard-and-dnd.md`, `packaging-and-ci.md`, `platform-integration.md`,
`settings-and-state.md`): Dailies doesn't need them; read them upstream at `200428b` if a task ever does.

## Workflow for a change

1. Read `.ai/rules/linux-structure.md` and `Cargo.toml`'s version features, then open the matching reference.
2. New screen or part of one: a new widget subclass with its own `.blp`, in its feature folder. New behaviour: an
   action. New state: a property on a model object in `dailies-linux-model`, with a test against the fake core.
3. Keep registered things in sync: a new `.blp` goes into `build.rs` and the gresource XML; a custom type used
   only from a template gets `ensure_type()` in `class_init`.
4. Check as the Ubuntu CI job does: `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, for the
   two Linux crates. Run the app when the change is visible and watch the terminal for GTK criticals.

## Definition of done

- No blocking work on the main thread; worker threads never touch widgets or model GObjects.
- Every closure stored in a longer-lived object captures weakly or is disconnected; no `RefCell` borrow is held
  across a callback, emission or `.await` (`clippy::await_holding_refcell_ref` is clean).
- Overrides chain up (except `dispose`); `glib::wrapper!` lists the full ancestry; template child names match the
  Blueprint.
- `dailies-linux-model` still builds without `gtk4`, `libadwaita` and `vte4`; widgets don't call the core.
- Nothing newer than `v4_14`, `v1_5` and `v0_76`; nothing from `deprecated-apis.md`'s left column that the floor
  offers a replacement for.
- `cargo clippy -D warnings` and the tests pass; running the app prints no new GTK criticals or warnings.

## Delegating to subagents

A subagent doesn't inherit this skill. When you hand Linux app work to one, tell it to load `gtk-rs-skills` and
read `.ai/rules/linux-structure.md` before writing code.
