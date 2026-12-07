# gtk-rs review checklist

Upstream: the `gtk-rs-review` skill of leinardi/gtk-rs-skills, trimmed for Dailies: the documents/text/clipboard section and the Flatpak and Meson checks are gone, because Dailies' Linux app has neither (ADR-0017).

Review gtk-rs code against the conventions of current GNOME Rust apps. Findings must be concrete: file and line,
what goes wrong at runtime (or why it is outdated), and the fix. Do not report style nits that `rustfmt`/`clippy`
already enforce, and do not flag a deliberate house style (e.g. `.ui` XML instead of Blueprint) as a defect.

## How to run the review

1. Establish scope: the diff (`git diff <base>...HEAD`) or the files/modules the user named. Read `Cargo.toml`
   for crate versions and features — a finding about a "missing" API is only valid if the enabled feature has it.
2. Walk the checklist below over the scope. For each hit, confirm it by reading the surrounding code (e.g. a
   strong capture is fine when the closure's owner is the captured object's child).
3. For fixes, follow this skill's references (paths below are relative to the skill's folder). When
   a finding depends on an API detail, verify it in the crate source under `~/.cargo/registry/src/` rather than
   from memory.
4. If you can build, run `cargo clippy --all-targets -- -D warnings -W clippy::await_holding_refcell_ref` and
   include relevant lints.

## Checklist

Severity guide: **bug** = crash, freeze, leak, data loss or wrong behaviour; **risk** = breaks under plausible
conditions (Flatpak, Devel build, slow disk, re-entrancy); **modernise** = outdated but working.

### Main loop and threads (`references/async-and-threads.md`)

- Blocking calls on the main thread: sync file/network I/O (`std::fs`, `gio::File::*` without `_future` on user
  files, `reqwest::blocking`), `block_on`, `thread::sleep`, heavy loops in signal handlers. → bug
- GTK objects moved to other threads, or `unsafe impl Send` around them. → bug
- `#[tokio::main]` owning the main thread; tokio futures awaited on glib without a runtime context. → bug
- Spawned futures never cancelled when their widget goes away (no stored handle aborted in `dispose`/`unbind`/close);
  results applied to a widget that has since changed (no re-check after `.await`). → risk
- Timer `SourceId` removed after the source already finished (panic), or timers that never stop
  (`ControlFlow::Continue` after a failed upgrade). → bug

### Memory and lifetimes (`references/closures-and-lifetimes.md`)

- Closures connected to a longer-lived object (app, settings, model, `StyleManager`) that capture the widget
  strongly → cycle/leak; or that are never disconnected → handler runs on a disposed widget. → bug
- `clone!` with `#[strong]` capturing the signal's own emitter or an ancestor. → bug
- `#[weak]` in a long-lived `async` loop (upgraded once, held for the loop's life). → risk
- `RefCell` borrow alive while emitting a signal, calling `items_changed`, `notify`, a callback, or across
  `.await`. → bug (BorrowMutError panic)
- Strong references to windows stored in the application or in models. → risk
- `ExpressionWatch`/`Binding`/`SignalHandlerId` dropped on the floor when the source can change. → risk

### GObject structure (`references/gobject.md`)

- Overrides that do not chain up (`parent_constructed`, `parent_startup`, `parent_close_request`, ...). → bug
  `dispose` is the exception: glib chains it to the parent itself and there is no `parent_dispose()`, so do not
  report its absence (and flag any attempt to add one).
- `glib::wrapper!` missing ancestors/interfaces. → bug
- Hand-written property boilerplate, `set_data`, `once_cell`/`lazy_static`, `RefCell<Option<T>>` for set-once
  fields. → modernise
- Custom setters without equality check + `explicit_notify` (notify storms, binding loops). → risk
- `impl Default for Application` that *creates* an app instead of downcasting `gio::Application::default()`. → bug

### Templates, actions and lists

- Template child names/ids out of sync with the Blueprint; `$Types` used only in templates without `ensure_type()`;
  `&self` callbacks without `swapped`. → bug (`references/templates-and-blueprint.md`)
- App behaviour reachable only through a button handler (no action) so shortcuts/menus cannot share it; manual key
  dispatch instead of accelerators. → modernise (`references/actions-and-shortcuts.md`)
- `connect_*` inside `SignalListItemFactory::connect_bind` without disconnect in `unbind`; per-row state stored on
  recycled widgets; `ListBox` with thousands of rows; mutating items without `filter.changed()`/`sorter.changed()`;
  `items_changed` emitted while a borrow is held. → bug/risk (`references/lists-and-models.md`)

### UI, style, a11y, i18n

- Deprecated widgets (`TreeView`, `gtk::Dialog`, `MessageDialog`, `FileChooser*`, `PreferencesWindow`,
  `AboutWindow`, `ShortcutsWindow`, `Leaflet`...). → modernise. Not `gtk::Spinner`: `adw::Spinner` needs
  libadwaita 1.6, above Dailies' 1.5 floor (`references/deprecated-apis.md`)
- Colours not taken from Dailies' tokens (`design/color.tokens.json`), `.dim-label`; forced dark mode. → modernise.
  Not `@define-color` or `style-dark.css`: libadwaita 1.5 has no CSS variables, so they are how Dailies styles
  (`references/css-drawing-animation.md`)
- Windows/dialogs with a minimum size above 360×294 or no breakpoints for narrow widths. → risk
  (`references/libadwaita-ui.md`)
- User-visible strings not wrapped in `gettext`/`_()`, string concatenation of translated fragments, files with
  strings missing from `POTFILES.in`. → bug for translators (`references/accessibility-and-i18n.md`)
- Icon-only buttons without tooltip/accessible label; custom widgets without an accessible role; non-focusable
  interactive custom widgets. → bug for accessibility
- Errors shown as `unwrap`/`expect` panics or only logged; cancelled dialogs reported as errors. → risk

### Build and resources (`references/project-layout-and-build.md`, section 6)

- The gresource prefix in `build.rs` differs from the path templates and `style.css` are loaded from (they
  silently don't load). → bug
- A new `.blp` not compiled by `build.rs` or not listed in the gresource XML. → bug
- Crate version features above the Ubuntu 24.04 floor (`gtk4` `v4_14`, `libadwaita` `v1_5`, `vte4` `v0_76`), or
  a widget newer than them. → bug
- `gtk`, `adw` or `vte4` imported by `dailies-linux-model`, or the core called from a widget instead of the
  model. → bug (`.ai/rules/linux-structure.md`)
- The `.desktop` file or icon installed anywhere but under `~/.local/share`, or the install needing `sudo`. → bug

## Output format

Group findings by severity (bug, risk, modernise), most important first. For each:

```
<path>:<line> — <short title> [bug|risk|modernise]
What happens: <concrete runtime consequence or why it is outdated>
Fix: <the change, with a short snippet when it is not obvious>
```

End with a one-paragraph summary: overall health and the two or three changes with the best payoff. If the scope is
clean, say so plainly instead of inventing findings.
