# Dailies — Architecture Specification

> **Status:** Draft v0.4 — 2026-11-24 (the Linux app's two crates)
> **Companion to:** `requirements.md` (Draft v0.4), `GLOSSARY.md`, `docs/adr/`
> **Scope:** How the Rust core is split into crates and modules, how they depend on each other, how long-running work is supervised at runtime, and how the native apps sit on top.

---

## 1. Principles

1. **All logic lives in the Rust core.** Native shells (SwiftUI, GTK, WinUI) only render state and forward user actions. (Requirements §10.)
2. **Split by feature, not by layer.** Each crate is named after what it does (`git`, `db`, `proxy`), not after an architectural layer (`services`, `infrastructure`). This follows common practice in large Rust workspaces.
3. **Feature crates never depend on each other.** Only `dailies-core` combines them. Every feature crate can be built and tested on its own.
4. **Actors for long-running work, plain functions for one-shot work.** Anything that stays alive (agents, processes, the proxy, sessions) is a task that owns its state and receives messages over channels. Anything that runs and returns (copy files, rewrite `.env`, run a git command) is a plain function or a small stateless service.
5. **Events flow out, actions flow in.** Shells call the core's API to act; the core pushes state changes to shells through an event bus. Shells never poll.
6. **No repository pattern.** Each feature crate owns both its logic and its I/O. Where a feature has an entry point worth naming (e.g. database create / clone / drop), it is a small service scoped to that crate.
7. **Modules first, crates later.** A feature starts as a module inside `dailies-core` and is promoted to its own crate once it stabilizes or slows compilation. Module and crate share the same internal shape, so promotion is cheap.
8. **One host.** Exactly one process hosts the core at a time: `dailies serve` (M0) or the app (macOS from M1, Linux from M1.2). Every other caller, including CLI commands and agent hooks, is a client of the host's control endpoint. ([ADR-0001](../adr/0001-one-host-process-runs-the-core.md))
9. **Hands off the main checkout.** Dailies never runs, serves or rewrites the main checkout; single sessions use whatever already runs it. ([ADR-0004](../adr/0004-dailies-never-runs-the-main-checkout.md))
10. **Record before you continue.** Every step that creates something (branch, worktree, session database, route) records it as an owned resource in the store before the next step runs, so a failed setup can always be cut cleanly.

### Legend

| Mark | Meaning |
|------|---------|
| ⚙ | **Actor** — a long-running task that owns its state and receives messages |
| ƒ | **Functions** — stateless; runs and returns |

---

## 2. Crate Overview

| Crate | Kind | Responsibility |
|-------|------|----------------|
| `dailies-domain` | Pure | Types, naming rules, config schema, stack presets, placeholders, policies, events, errors. No I/O, no async. |
| `dailies-git` | ƒ | Worktrees, branches, status, diffs, staging, commits, Keep merges, excludes, GitHub PRs (shells out to `git` / `gh`). |
| `dailies-agents` | ƒ + ⚙ | Agent detection, PTY runner, agent hooks, state heuristics, ACP client, agent context file. |
| `dailies-env` | ƒ | Copy and link files, dependency reuse/install, env file rewriting, hooks, stack detection. |
| `dailies-db` | ƒ | Session databases on shared services (connection from env, admin login, create / clone / drop) for SQLite, MySQL, later PostgreSQL and MariaDB; Redis isolation. |
| `dailies-procs` | ƒ + ⚙ | Port allocation, process sources (`artisan dev`, `Procfile.dev`, table), process supervision, logs. |
| `dailies-proxy` | ƒ + ⚙ | HTTPS reverse proxy for `*.localhost`, local CA and certificates, control endpoint, activity tracking. |
| `dailies-herd` | ƒ | (P2) Detect Laravel Herd and drive `herd workspace` commands. |
| `dailies-store` | ƒ | SQLite persistence for projects, sessions, agent definitions, port allocations, and owned resources. |
| `dailies-core` | ⚙ + ƒ | Host, public API facade, wiring, runtime, supervision, multi-step workflows, view models. |
| `dailies-ffi` | Wrapper | UniFFI wrapper over `dailies-core` for Swift and C#. |
| `dailies-cli` | Binary | `dailies serve` hosts the core; every other command is a client of the control endpoint (M0 first deliverable; also used by agents and tests). |

---

## 3. Workspace Layout

```
dailies/
├── Cargo.toml                          # [workspace]
├── tests/fixtures/                     # small generated Laravel / Rails / Node repos for e2e
├── docs/
├── .github/workflows/                  # CI (M0) + releases (M1): ci.yml, release.yml
├── scripts/                            # check, build-apple, release, install-linux, smoke tests
├── packaging/                          # install.sh and the Homebrew cask and formula templates (ADR-0018)
│
├── apps/
│   ├── macos/                          # SwiftUI + SwiftTerm → dailies-ffi; clean-URL LaunchAgent  M1
│   ├── linux/                          # GTK4 + libadwaita + VTE (gtk-rs) → dailies-core directly  M1.2
│   └── windows/                        # WinUI 3 / C# → dailies-ffi                 M5
│
└── crates/
    ├── dailies-domain/
    ├── dailies-git/
    ├── dailies-agents/
    ├── dailies-env/
    ├── dailies-db/
    ├── dailies-procs/
    ├── dailies-proxy/
    ├── dailies-herd/                   # P2
    ├── dailies-store/
    ├── dailies-core/
    ├── dailies-ffi/
    └── dailies-cli/
```

Everything Dailies writes at runtime lives under `~/.dailies/`: the store (`dailies.db`), the host lock file, the control token, the CA and certificates, the Laravel router for PHP's built-in server (`laravel/router.php`), logs, and `worktrees/<project>/<slug>`.

---

## 4. Crate Specifications

### 4.1 `dailies-domain` — pure types and rules

No I/O, no async, no dependencies on other Dailies crates.

```
dailies-domain/src/
├── project                 # Project, ProjectId, project name rules      PR-1
├── session                 # SessionId, Mode (single|worktree), Status, Outcome (stop|keep|cut|end)  SE-*
├── naming                  # slugs, session URL host, database names, collisions  SE-11
├── agent                   # AgentDefinition (command, args, prompt arg, context arg), AgentState  AG-3 AG-5
├── environment             # EnvStatus, ProcessSpec, ProcessStatus, ProcessSourceKind, DAILIES_* variables  EN-4 EN-5 EN-9
├── env_file                # env variable names; rewriting an env file's values, every other byte kept  EN-4
├── database                # Mode (shared|clone|empty), Connection from env (Sail host → 127.0.0.1 + published port), admin login, DbRef  EN-3
├── session_url             # https://<slug>.<project>.localhost[:port]  EN-6
├── config/
│   ├── schema              # .dailies.toml shape (deny unknown fields)  PR-2 §9
│   ├── presets             # laravel (P0); rails, node, django (P1)     PR-5
│   ├── merge               # preset → .dailies.toml → .dailies.local.toml, with value origins
│   └── placeholders        # {{url}} {{domain}} {{session}} {{branch}} {{database}} {{ports.x}} …  EN-4
├── policies/
│   ├── destructive         # only owned resources; exact list of what will be lost  NF-6
│   ├── conflict            # active session in the main checkout        SE-5
│   └── keep                # merge preconditions + strategy (squash default)  RV-6
├── events                  # SessionReady, AgentStateChanged, LogLine, ProcessExited…
└── error
```

### 4.2 `dailies-git` — ƒ

```
dailies-git/src/
├── cmd                     # runs the git binary, parses output
├── worktree                # add / remove worktree                     SE-2 SE-8
├── branch
├── status                  # uncommitted changes, unmerged commits     SE-8 NF-6
├── diff                    # changed files + hunks, uncommitted or vs base  RV-1
├── stage                   # stage / unstage / discard per file        RV-2
├── commit                                                              RV-2
├── merge                   # Keep: in the main checkout, or `merge-tree` when base isn't checked out  RV-6
├── exclude                 # entries in .git/info/exclude              AG-6
├── carry                   # move uncommitted changes to a worktree    SE-9
└── github                  # create PR via `gh`                        RV-5
```

### 4.3 `dailies-agents`

```
dailies-agents/src/
├── detect          ƒ       # find claude, codex, gemini, opencode… on PATH, then installer folders  AG-1
├── pty             ƒ       # spawn in a pseudo-terminal (portable-pty)      AG-2
├── runner          ⚙       # one per agent: owns the PTY, streams output    AG-2
├── hooks           ƒ       # agent hook settings that call the control endpoint (Claude Code --settings)  AG-5
├── heuristics      ƒ       # guess state from raw PTY output                AG-5
├── acp/                    # Agent Client Protocol                          AG-4 (M3)
│   ├── client      ⚙
│   └── mapping     ƒ       # ACP messages → AgentState
└── context_file    ƒ       # .dailies/context.md: URL, database, processes  AG-6 (M3)
```

### 4.4 `dailies-env` — ƒ

```
dailies-env/src/
├── copy                    # copy and link files, reflink where available     EN-1
├── deps                    # dependency pairs: lockfile compare, clone, or say to install  EN-2
├── dotenv                  # rewrite the session's env file                   EN-4
├── hooks                   # after_create, before_start, before_delete        EN-8
└── stack_detect            # artisan, package.json, Gemfile, manage.py → preset  PR-3
```

### 4.5 `dailies-db` — ƒ

```
dailies-db/src/
├── service                 # create / clone / drop entry point          EN-3
├── mysql                   # server-side clone with SQL (no mysqldump)   ADR-0007
├── sqlite                  # copy with SQLite's backup API
├── postgres                # template cloning                            M2
└── redis                   # logical DB / key prefix                     EN-10 (M2)
```

### 4.6 `dailies-procs`

```
dailies-procs/src/
├── ports           ƒ       # hash-based allocator, skip in-use ports, persisted  EN-5
├── source/         ƒ       # process sources                           EN-5 ADR-0006
│   ├── artisan_dev         # `php artisan dev:list --json`, fallback to preset defaults
│   ├── procfile            # Procfile.dev                               M2
│   └── table               # [processes] entries (add / override by name)
├── process         ⚙       # one per process: run, restart, capture    EN-5
├── command         ƒ       # a setup command run to its end: install commands  EN-2
├── group           ⚙       # all processes of one environment          EN-9
└── logs            ƒ       # ring buffer per process                   EN-9
```

### 4.7 `dailies-proxy`

```
dailies-proxy/src/
├── server          ⚙       # single app-wide HTTPS reverse proxy, 127.0.0.1 and ::1 on the session URL port (:7443), WebSockets  EN-6
├── redirect        ⚙       # plain HTTP on loopback :7080, sends session hosts to HTTPS  EN-6
├── routes          ƒ       # host → port table
├── activity        ƒ       # last request time per route               EN-11
├── control         ⚙       # local control endpoint (CLI clients, agent hooks)  NF-7 NF-10
├── auth            ƒ       # loopback only + per-install token + per-session hook tokens  NF-7
├── resolver        ⚙       # tiny DNS for *.localhost on 127.0.0.1 UDP, the resolver port (:7053), while clean URLs are on  M1
└── ca/
    ├── authority   ƒ       # local certificate authority (rcgen + rustls)  EN-6
    ├── leaf        ƒ       # per-host certificates, also written to disk for dev servers
    └── trust       ƒ       # one-time OS trust step                    Risks §13
```

Clean URLs have no privileged helper ([ADR-0014](../adr/0014-clean-urls-from-a-launchd-socket-and-the-system-resolver.md)). Port 443 comes from a LaunchAgent inside `apps/macos` (`Support/LaunchAgents/dev.dailies.clean-urls.plist`, program `DailiesCleanURLs`), registered with `SMAppService`, whose launchd sockets on `127.0.0.1:443` and `::1:443` the agent checks out (`launch_activate_socket`, through the `CLaunch` module map) and hands, through `dailies-ffi`, to the core's `relay`. The relay passes each connection to the proxy whose address the host lock file holds, in the Dailies home the host writes to `~/Library/Application Support/Dailies/clean-urls-home` while clean URLs are on, as launchd starts the agent without the user's `DAILIES_HOME`. macOS 26 resolves `*.localhost` itself. On macOS 14 and 15, one admin prompt writes `/etc/resolver/localhost`, which points at `resolver`; the core gives the command, the app runs it. The core's `clean_urls` checks the system (who answers on port 443, by a TLS handshake for a name only the proxy has a certificate for; whether `*.localhost` resolves; Valet's and Herd's nginx config) and keeps the one port every session URL is built with: 443 while clean URLs are on and Dailies holds the port, otherwise the proxy's. When another program holds port 443, or Valet's or Herd's config claims it, the app doesn't register the agent, and resolution is still set up. Starting a session, or starting or restarting its processes, rewrites the values in its env file built from `{{url}}` or `{{proxy_port}}` and its processes' `DAILIES_*` variables, so it follows the mode and the session URL port. The agent and the admin prompt live in `apps/macos`; `resolver` stays in the proxy, unprivileged.

### 4.8 `dailies-herd` — ƒ (P2)

```
dailies-herd/src/
├── detect                  # is Herd installed and serving this site?  EN-12
└── workspace               # `herd workspace …` commands               EN-12
```

### 4.9 `dailies-store` — ƒ (rusqlite)

```
dailies-store/src/
├── migrations/
├── projects                                                            PR-1 PR-4
├── sessions                # persisted for restart / restore           SE-7
├── agents                  # custom agent definitions                  AG-3
├── settings                # the browser and the editor                EN-7 RV-3
├── ports                   # stable port allocations per session process  EN-5
└── ownership               # every branch / worktree / database / route Dailies created  NF-6
```

**Rule:** `ownership` is the single source of truth for NF-6. No database, worktree, branch, or route may be dropped or removed unless an ownership record says Dailies created it. Records are written as each resource is created (principle 10). The store is part of M0.

### 4.10 `dailies-core` — host, facade and orchestration

```
dailies-core/src/
├── host                    # lock file, starts proxy + control endpoint + supervisor  ADR-0001
├── app                     # wiring: builds everything at startup (the "container")
├── runtime                 # owns the tokio runtime
├── config                  # reads preset + .dailies.toml + .dailies.local.toml  PR-2 PR-5
├── events          ⚙       # event bus → shells                         AG-5 TN-2
├── supervisor/
│   ├── session_manager ⚙   # owns all sessions, restores on host start  SE-4 SE-7
│   ├── session         ⚙   # one per session, owns its subtree          NF-5
│   └── idle_watcher    ⚙   # stops idle environments                    EN-11 (M2)
├── workflows/      ƒ       # multi-step operations across feature crates
│   ├── create_single                                                    SE-1 SE-5
│   ├── create_worktree                                                  SE-2 SE-10 SE-12
│   ├── environment_up      # copy → deps → db → env → after → hooks → procs → route
│   ├── environment_down
│   ├── stop_start                                                       SE-8 EN-9
│   ├── restore             # bring environments back when the host starts  SE-7
│   ├── keep                                                             RV-6
│   ├── cut                                                              SE-8
│   ├── end                 # single sessions                            SE-8
│   ├── compare             # same prompt → many agents                  SE-6
│   ├── move_to_worktree                                                 SE-9
│   ├── review_comments     # diff comments → follow-up prompt           RV-4
│   ├── open_in_browser     # a session or main checkout URL → browser   EN-7
│   └── open_in_editor      # a checkout, or a file in it, in the editor  RV-3
├── platform/       ƒ       # what differs between the systems the user works on  EN-6 EN-7 RV-3 ADR-0016
│   ├── macos               # security, LaunchServices (osascript), open -b
│   └── linux               # certutil (NSS), XDG applications directories, gio launch, $BROWSER / xdg-open
├── api/                    # public surface, one module per UI area
│   ├── projects                                                         PR-*
│   ├── agents                                                           AG-*
│   ├── sessions                                                         SE-*
│   ├── environments        # start / stop / restart, logs               EN-9
│   ├── review                                                           RV-*
│   ├── terminals                                                        TN-1
│   ├── trust               # trust the local certificate authority      EN-6
│   ├── host                # what quitting the host stops               NF-10
│   ├── settings            # the browser and the editor                 EN-7 RV-3
│   └── launch              # open browser, side by side, open editor    EN-7 EN-14 RV-3
└── view_models/            # ProjectView, SessionView, EnvironmentView, DiffView, LogLine…
```

**Rules:**

- `api/` is the only public surface. Shells, the CLI, and `dailies-ffi` never reach into feature crates directly.
- `workflows/` is the only place that calls more than one feature crate.
- `view_models/` are the only types returned to shells; domain types never cross the API boundary.
- The control endpoint exposes the same `api/` operations to clients; it adds no logic of its own.
- `platform/` is the only place that knows which system the host runs on.

#### The platform layer

The host's platform is the system it was built for: **macOS** or **Linux**. Everything that differs between them goes through four operations, and nowhere else:

| Operation | macOS | Linux |
|---|---|---|
| **Trust** the certificate authority, and remove it | A root in the login keychain trusted only for websites, through `security` (a password prompt) | Added to the user's NSS databases (the shared one Chrome and Chromium use, and each Firefox profile's) with `certutil`, without `sudo`; prints the command for the system store, and names the package when `certutil` is missing |
| **Detect** which known browsers and editors are installed | LaunchServices, by bundle identifier | The XDG applications directories (the user's data directory, then each in `XDG_DATA_DIRS`), by desktop-file ID; a `Hidden=true` desktop file takes the app away |
| **Open a URL** in the browser setting | The chosen app (`open -b`), or `$BROWSER`, or `open` | The chosen app's desktop file (`gio launch`), or `$BROWSER`, or `xdg-open` |
| **Open in the editor** a checkout or a file | The chosen or first detected app (`open -b`) | The chosen or first detected app's desktop file (`gio launch`) |

**Known apps keep one identity.** Browsers and editors are stored and named by their keys (`chrome`, `vscode`…) on every system, so settings mean the same everywhere. Each platform maps a key to its own way of finding and launching the app, and lists only the known apps that exist on it (Safari only on macOS).

**Rules:** the platform layer is plain functions over the host environment and the programs it starts; it holds no state. Detection is asked every time, never cached, so an app installed or removed since shows up. A chosen app that isn't detected is an error, never a fall back to another app.

### 4.11 `dailies-ffi` — UniFFI wrapper

```
dailies-ffi/src/
├── records                 # view models exported as UniFFI records
├── listener                # foreign callback: core pushes events to Swift / C#
└── terminal_stream         # PTY bytes ↔ SwiftTerm / ConPTY
```

**Rule:** no logic. Every function translates a call to `dailies-core/api` and back. Keep the surface coarse-grained.

### 4.12 `dailies-cli`

```
dailies-cli/src/
├── serve                   # hosts the core in the foreground
├── client                  # talks to the running host over the control endpoint
└── commands/               # project, session, config, env, logs, trust, open
```

Built first (M0). Exercises the core headlessly for testing, scripting, and use by agents.

### 4.13 `apps/linux` — the Linux app (M1.2)

A GTK4 and libadwaita app with VTE terminals, through gtk-rs, and the host on Linux ([ADR-0016](../adr/0016-on-linux-the-gtk-app-is-the-host.md)). Being Rust, it calls `dailies-core`'s public API directly, without UniFFI, and only receives view models. Its two crates are members of the Cargo workspace, so they share `Cargo.lock` with the core; a plain `cargo build` and `scripts/check`'s workspace checks leave them out, so a Mac needs no GTK, and `scripts/check linux` and the Ubuntu CI job build, lint and test them.

It mirrors the macOS app's layers ([ADR-0012](../adr/0012-macos-app-as-one-package-with-layered-modules.md)) as two crates, and writes the GTK side the way GNOME Rust apps do ([ADR-0017](../adr/0017-linux-app-as-a-model-crate-and-a-gtk-crate.md)). Where code goes: `.ai/rules/linux-structure.md`.

```
apps/linux/
├── model/                  # dailies-linux-model: no GTK (glib and gio only)
│                           # the app state as GObjects with properties: the snapshot, the selection,
│                           # which dialog is open, the quit confirmation; the core behind a trait
└── app/                    # dailies-linux: the binary, the only crate that imports GTK
    ├── build.rs            # Blueprint → .ui, colour tokens → CSS, GResource bundle
    └── src/
        ├── main  application   # thin entry point; the adw::Application
        └── ui/             # one widget subclass + .blp per screen part, a folder per feature
            ├── window  sidebar  home  session  new_session  add_project
            └── keep  cut  changes  environment  terminal  settings  style  shared
```

**Rules:**

- The core runs on its own tokio runtime. Its events reach the GTK main loop over an `async_channel` read in a `glib::spawn_future_local` loop (glib 0.20 removed `glib::MainContext::channel`), and actions are spawned onto the runtime and awaited the same way; the UI never blocks on the core.
- Each screen part is a GObject subclass with a Blueprint template; widgets bind to the model's properties and trigger behaviour through actions. No Meson, Flatpak or GSettings: Cargo and `build.rs` build it, and settings stay in the core.
- The floor is Ubuntu 24.04: GTK 4.14, libadwaita 1.5, VTE 0.76, blueprint-compiler 0.12.
- Agent terminals and session shells are VTE widgets fed by the core's terminal API (attach, write, resize), the way the macOS app feeds SwiftTerm. The widget never starts a process: the core owns the PTY.
- Look: libadwaita's structure and controls (header bar, split view with a sidebar, dialogs, toasts) with Dailies' colour tokens (`design/color.tokens.json`); light and dark follow the system. The screens hold the same information and actions as the macOS ones, not their styling.
- One main window, in a single-instance GTK application: starting the app again presents the existing window, and only the first instance becomes the host, as it starts up. Without a D-Bus session bus GLib can't make the app single-instance, so a second instance opens a window of its own, finds the host lock held and shows that another host is running: the host lock still guarantees one host. Closing the window (or Ctrl+Q) asks first, with the core's account of what quitting stops, then stops the host; SIGTERM and SIGINT quit without asking, as on macOS.
- Started from the desktop rather than a terminal, the host reads the login shell's variables, as the macOS app does when opened from Finder.
- An install script (`scripts/install-linux`) builds the release binaries and installs the app and the `dailies` CLI in the user's local `bin` directory, a `.desktop` entry and the icon in the user's hicolor theme, without `sudo`.
- Releases ship the same files prebuilt, as an x86_64 tarball built on Ubuntu 24.04, which the release's `install.sh` installs in the same places (ADR-0018). A Homebrew formula builds them from source on any other distribution.

---

## 5. Dependency Rules

```
     macOS ─┐  ┌─ Windows
       dailies-ffi       dailies-cli       Linux (gtk-rs)
            └───────────────┼───────────────┘
                       dailies-core
   ┌──────┬──────┬──────┬───┼───┬──────┬──────┬──────┐
  git  agents   env    db   procs proxy  herd  store
   └──────┴──────┴──────┴───┬───┴──────┴──────┴──────┘
                      dailies-domain
```

| Crate | May depend on |
|-------|---------------|
| `dailies-domain` | No Dailies crates |
| Feature crates (`git`, `agents`, `env`, `db`, `procs`, `proxy`, `herd`, `store`) | `dailies-domain` only |
| `dailies-core` | `dailies-domain` + all feature crates |
| `dailies-ffi`, `dailies-cli`, `dailies-linux-model` | `dailies-core` only |
| `dailies-linux` | `dailies-linux-model`, and `dailies-core` only to start the host |

A feature crate that needs something from another feature crate is a sign the logic belongs in a `dailies-core` workflow.

---

## 6. Runtime Model (Supervision Tree)

What is alive in the host (`dailies serve` or the app) while it runs:

```
host
├── EventBus ⚙ ─────────────────────────────▶ shells (UI updates, notifications)
├── Proxy ⚙              one for the whole host, loopback :7443, routes every session URL
├── ControlEndpoint ⚙    ◀── dailies CLI commands, agent hooks (token-authenticated)
├── IdleWatcher ⚙        asks Proxy for activity, stops idle environments (M2)
└── SessionManager ⚙
     ├── Session "fix-cart" (single; the main checkout runs outside Dailies)
     │    ├── AgentRunner ⚙  (claude)
     │    └── Terminal ⚙
     └── Session "new-checkout" (worktree)
          ├── ProcessGroup ⚙ ── server ⚙ · queue ⚙ · vite ⚙
          ├── AgentRunner ⚙  (codex, started once the environment is ready)
          └── Terminal ⚙
```

**Rules:**

1. Each actor owns its children. A crash affects only that actor; its parent decides whether to restart it or report an error (NF-5).
2. Ending a session means telling one session actor to shut down its subtree, then running the `stop`, `keep`, `cut` or `end` workflow.
3. Single sessions never own an environment. The main checkout is never run by Dailies (ADR-0004), and ending a single session never modifies it (SE-8).
4. Actors communicate only through messages and the event bus. No shared mutable state between sessions.
5. Quitting the host stops every actor after a confirmation; on the next start, `restore` brings environments back from the store (SE-7).

---

## 7. Key Workflow: Create Worktree Session (SE-2)

```
workflows::create_worktree
 ├─ domain::naming ........................ slug, session URL, database name  SE-11
 ├─ domain::policies::conflict ............ check
 ├─ git ................................... branch + worktree           → owned
 ├─ environment_up
 │   ├─ env::copy ......................... copy + link files           EN-1
 │   ├─ env::deps ......................... clone, or procs::command installs  EN-2
 │   ├─ db::service ....................... create / clone (connection read from the copied env file)  EN-3 → owned
 │   ├─ env::dotenv ....................... rewrite the env file, but for values naming ports or TLS  EN-4
 │   ├─ procs::source ..................... artisan dev:list (or the preset's fallback) + table  EN-5 ADR-0006
 │   ├─ procs::ports ...................... a port per process, before env values name them ({{ports.server}})
 │   ├─ env::dotenv ....................... rewrite the session's env file with every value  EN-4
 │   ├─ db::service ....................... run the `after` command      EN-3
 │   ├─ workflows::hooks .................. after_create, before_start through procs::command  EN-8
 │   ├─ procs ............................. start processes with the DAILIES_* variables, PORT, SERVER_PORT  EN-4 EN-5
 │   └─ proxy::routes ..................... session URL + certificate   EN-6  → owned
 ├─ events ................................ EnvironmentReady { url } → shells
 └─ agents ................................ start agent, if any         SE-10 AG-2
```

Each `→ owned` step writes its ownership record before the next step runs. **Cut** (SE-8) first runs the `before_delete` hooks, asking whether to go on when one fails, then runs the chain in reverse, removing only what ownership records list; `domain::policies::destructive` builds the exact list of what will be lost (unmerged commits, the session database), which the user confirms (NF-6). **Keep** (RV-6) checks `domain::policies::keep`, merges, then runs the same removal for the items the user ticked.

---

## 8. Milestone Mapping

### M0 — Core (CLI)

Start with three crates; features are modules inside `dailies-core`:

```
crates/
├── dailies-domain/
├── dailies-core/
│   └── src/
│       ├── git/  env/  db/  procs/  proxy/  store/     ← modules for now
│       ├── host/  supervisor/  workflows/  api/
│       └── …
└── dailies-cli/
```

Not needed for M0: `agents`, `herd`, `ffi`.

### Later milestones

| Milestone | Architecture work |
|-----------|-------------------|
| **M1 — macOS MVP** | Add `dailies-agents` (PTY, hooks, heuristics), `dailies-ffi`, `apps/macos` (the app becomes the host), the clean-URL LaunchAgent and `proxy/resolver`. Promote stable modules to feature crates. |
| **M1.2 — Linux** | `apps/linux` on `dailies-core` directly (§4.13); the core's `platform/` layer for macOS and Linux; the Ubuntu CI job builds and tests the app. Releases ship an x86_64 tarball and a Homebrew formula (ADR-0018). |
| **M2 — Any stack** | Rails / Node / Django presets, `env/stack_detect`, `procs/source/procfile`, Postgres + MariaDB + Redis in `dailies-db`, `idle_watcher`. |
| **M3 — Agents & compare** | ACP in `dailies-agents`, `context_file`, `compare` workflow, side-by-side launch, overlap detection, review comments. |
| **M5 — Windows** | `apps/windows` via `dailies-ffi` (C# bindings); ConPTY + path handling. |
| **Later (P2)** | `dailies-herd`, a `dailies-compose` feature crate (EN-13), `move_to_worktree`, `git/github`. |

**Promotion rule:** move a module out of `dailies-core` into its own `dailies-*` crate when its API has stopped changing often, or when recompiling it slows down iteration on unrelated code.

---

## 9. Requirement Traceability

| Requirement | Location |
|-------------|----------|
| PR-1, PR-4 | `core/api/projects`, `store/projects`, `domain/project` |
| PR-2 | `core/config`, `domain/config/schema`, `domain/config/merge` |
| PR-3 | `env/stack_detect` |
| PR-5 | `domain/config/presets`, `domain/config/merge` |
| AG-1 | `agents/detect` |
| AG-2 | `agents/pty`, `agents/runner` |
| AG-3 | `domain/agent`, `store/agents` |
| AG-4 | `agents/acp` |
| AG-5 | `agents/hooks`, `agents/heuristics`, `agents/acp/mapping`, `core/events` |
| AG-6 | `agents/context_file`, `git/exclude` |
| SE-1, SE-5 | `core/workflows/create_single`, `domain/policies/conflict` |
| SE-2, SE-10, SE-12 | `core/workflows/create_worktree` |
| SE-3 | `domain/config/schema` (`default_mode`) |
| SE-4 | `core/supervisor/session_manager` |
| SE-6 | `core/workflows/compare` |
| SE-7 | `store/sessions`, `core/workflows/restore`, `core/supervisor/session_manager` |
| SE-8 | `core/workflows/stop_start`, `cut`, `end`, `git/status`, `domain/policies/destructive` |
| SE-9 | `core/workflows/move_to_worktree`, `git/carry` |
| SE-11 | `domain/naming` |
| EN-1 | `env/copy` |
| EN-2 | `env/deps`, `procs/command` |
| EN-3 | `db/service`, `domain/database`, `db/mysql`, `db/sqlite`, `db/postgres` |
| EN-4 | `env/dotenv`, `domain/env_file`, `domain/environment`, `domain/config/placeholders` |
| EN-5 | `procs/source`, `procs/process`, `procs/ports`, `store/ports` |
| EN-6 | `proxy/server`, `proxy/redirect`, `proxy/routes`, `proxy/ca`, `proxy/resolver`, `domain/session_url`, `core/api/trust`, `core/platform` |
| EN-7, EN-14 | `core/api/launch`, `core/api/settings`, `core/workflows/open_in_browser`, `core/platform`, `domain/settings`, `store/settings` |
| EN-8 | `core/workflows/hooks` (M0; `env/hooks` once promoted) |
| EN-9 | `procs/group`, `procs/logs`, `core/api/environments` |
| EN-10 | `db/redis` |
| EN-11 | `core/supervisor/idle_watcher`, `proxy/activity` |
| EN-12 | `herd/detect`, `herd/workspace` |
| EN-13 | (P2 — future `dailies-compose` feature crate) |
| EN-15 | `domain/config/presets` (Laravel `server` and `vite` processes), `procs/laravel_router`, `proxy/ca/leaf` |
| EN-16 | `db/service` |
| RV-1 | `git/diff` |
| RV-2 | `git/stage`, `git/commit` |
| RV-3 | `core/api/launch`, `core/api/settings`, `core/workflows/open_in_editor`, `core/platform`, `domain/settings`, `store/settings` |
| RV-4 | `core/workflows/review_comments` |
| RV-5 | `git/github` |
| RV-6 | `core/workflows/keep`, `git/merge`, `domain/policies/keep` |
| RV-7 | `git/diff`, `core/workflows` (overlap check across sessions) |
| TN-1 | `core/api/terminals`, `core/workflows/shell`, `domain/shell`, `agents/runner` |
| TN-2 | `core/events` → shell-native notifications |
| NF-5 | `core/supervisor` (actor isolation) |
| NF-6 | `domain/policies/destructive`, `store/ownership`, `git/status` |
| NF-7 | `proxy/auth`, `proxy/control` |
| NF-10 | `core/host`, `core/api/host` |
