# VTE terminals

Written for Dailies (not from upstream). Read this when you add or change an agent terminal or a session shell in
the Linux app. Check every call against the `vte4` 0.10 source (`~/.cargo/registry/src/*/vte4-0.10.*/src/auto/`)
before relying on it: this file names the API, it doesn't pin its signatures.

## Who owns what

On macOS, SwiftTerm draws what the core's terminal stream sends and hands keystrokes back. On Linux,
`vte4::Terminal` plays the same role. The core owns the pseudo-terminal (`portable-pty`, AG-2) and the process in
it, so the widget never starts one:

- Don't call `Terminal::spawn_async` or create a `vte4::Pty`. The process belongs to the core and outlives the
  widget; closing a tab or the window detaches, it doesn't kill.

The core's side is `Core::attach_terminal(reference, kind)` (`crates/dailies-core/src/api/terminals.rs`), which
returns a `Terminal`; dropping it detaches.

- Output: `Terminal::next()` yields `TerminalOutputView::Bytes`, the output kept so far first, then live output;
  feed each with `terminal.feed(&bytes)` on the main thread. `TerminalOutputView::Exited` ends the stream: show
  the exit, stop reading. A viewer that fell behind gets a reset and the kept output again, so just keep feeding.
- Input: connect the `commit` signal (what the user typed or pasted) and send the bytes with
  `TerminalInput::write` (from `Terminal::input()`). It fails once the program has exited.
- Size: when the widget's grid changes (`column_count()` and `row_count()`, read after a size allocation), call
  `TerminalInput::resize(cols, rows)`; the last resize wins, and 0 × 0 is refused, so skip it while the widget has
  no size yet.

## Wiring

- The terminal widget lives in `dailies-linux` (`ui/terminal/session_terminal.rs`). The model only says which
  agent or shell a terminal is attached to (`TerminalId`) and hands it a `TerminalStream`; it never holds a
  `vte4::Terminal`, just as `HostModel` never holds a SwiftTerm view.
- Hold a plain `vte4::Terminal`; never subclass it. `vte4` 0.10's subclass `commit` trampoline wraps the text VTE
  lends it in an owned `GString`, which frees it, and the app aborts with a double free on the first key typed.
- Connect the `commit` signal; don't override the class's `commit`. VTE emits `commit` only while a handler is
  connected, so an override alone never runs.
- Read the grid in a `size_allocate` the widget runs itself: a `gtk::Widget` subclass with no layout manager that
  allocates its child, then reads `column_count()` and `row_count()`. `adw::Bin` allocates through a layout
  manager and never calls `size_allocate`, and `gtk::ScrolledWindow` can't be subclassed.
- Attach: call `attach_terminal` on the core's runtime, move the `Terminal` into a tokio task that forwards each
  `next()` over an `async_channel`, and read that channel in one `glib::spawn_future_local` loop that feeds the
  widget. Keep both handles and abort them in `dispose` or on detach; aborting the tokio task drops the
  `Terminal`, which detaches.
- Writes and resizes go to the core's tokio runtime; never await them in a way that blocks the main loop.
- Capture the terminal weakly (`#[weak]`) in the `commit` handler and the read loop, so the core's stream doesn't
  keep a closed widget alive.

## Look

- Colours: set the palette, foreground and background with `set_colors` from the design tokens, and set them again
  when `adw::StyleManager::is_dark` changes, so the terminal follows light and dark.
- Font: the system monospace font is the default; change it with `set_font` only if a setting asks for it.
- Scrollback: `set_scrollback_lines` with a bound, not unlimited, since several agents run at once.

## Version floor

Ubuntu 24.04 ships VTE 0.76 (`libvte-2.91-gtk4-dev`). `vte4` 0.10 needs at least VTE 0.65 by default; enable the
`v0_76` feature, and don't use anything gated behind `v0_78` or later (the crate's `Cargo.toml` lists them).
