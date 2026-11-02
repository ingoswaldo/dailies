# Dailies — Architecture Specification

> **Status:** Draft v0.1 — 2026-11-02
> **Companion to:** `requirements.md` (Draft v0.2)
> **Scope:** How the Rust core is split into crates and modules, how they depend on each other, and how long-running work is supervised at runtime.

---

## 1. Principles

1. **All logic lives in the Rust core.** Native shells (SwiftUI, GTK, WinUI) only render state and forward user actions. (Requirements §10.)
2. **Split by feature, not by layer.** Each crate is named after what it does (`git`, `db`, `proxy`), not after an architectural layer (`services`, `infrastructure`). This follows common practice in large Rust workspaces.
3. **Feature crates never depend on each other.** Only `dailies-core` combines them. Every feature crate can be built and tested on its own.
4. **Actors for long-running work, plain functions for one-shot work.** Anything that stays alive (agents, processes, the proxy, sessions) is a task that owns its state and receives messages over channels. Anything that runs and returns (copy files, rewrite `.env`, run a git command) is a plain function or a small stateless service.
5. **Events flow out, actions flow in.** Shells call the core's API to act; the core pushes state changes to shells through an event bus. Shells never poll.
6. **No repository pattern.** Each feature crate owns both its logic and its I/O. Where a feature has an entry point worth naming (e.g. database create / clone / drop), it is a small service scoped to that crate.
7. **Modules first, crates later.** A feature starts as a module inside `dailies-core` and is promoted to its own crate once it stabilizes or slows compilation. Module and crate share the same internal shape, so promotion is cheap.

### Legend

| Mark | Meaning |
|------|---------|
| ⚙ | **Actor** — a long-running task that owns its state and receives messages |
| ƒ | **Functions** — stateless; runs and returns |

---

## 2. Crate Overview

| Crate | Kind | Responsibility |
|-------|------|----------------|
| `dailies-domain` | Pure | Types, config schema, placeholders, policies, events, errors. No I/O, no async. |
| `dailies-git` | ƒ | Worktrees, branches, status, diffs, commits, merges, GitHub PRs (shells out to `git` / `gh`). |
| `dailies-agents` | ƒ + ⚙ | Agent detection, PTY runner, state heuristics, ACP client, agent context file. |
| `dailies-env` | ƒ | Copy gitignored files, dependency reuse/install, `.env` rewriting, hooks, stack detection. |
| `dailies-db` | ƒ | Per-session databases for MySQL/MariaDB, PostgreSQL, SQLite; Redis isolation. |
| `dailies-procs` | ƒ + ⚙ | Port allocation, Procfile parsing, process supervision, logs. |
| `dailies-proxy` | ƒ + ⚙ | HTTPS reverse proxy for `*.localhost`, local CA, control endpoint, activity tracking. |
| `dailies-herd` | ƒ | Detect Laravel Herd and drive `herd workspace` commands. |
| `dailies-store` | ƒ | SQLite persistence for projects, sessions, custom agents, and ownership records. |
| `dailies-core` | ⚙ + ƒ | Public API facade, wiring, runtime, supervision, multi-step workflows, view models. |
| `dailies-ffi` | Wrapper | UniFFI wrapper over `dailies-core` for Swift and C#. |
| `dailies-cli` | Binary | Headless CLI over `dailies-core` (M0 first deliverable; also used by agents and tests). |

---

## 3. Workspace Layout

```
dailies/
├── Cargo.toml                          # [workspace]
├── templates/                          # laravel / rails / node / django starters  PR-3
├── tests/fixtures/                     # tiny Laravel / Rails / Node repos for e2e
├── docs/
├── .github/workflows/                  # CI + releases                              M4
│
├── apps/
│   ├── macos/                          # SwiftUI + SwiftTerm → dailies-ffi          M1
│   ├── linux/                          # gtk-rs + VTE → dailies-core directly       M4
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
    ├── dailies-herd/
    ├── dailies-store/
    ├── dailies-core/
    ├── dailies-ffi/
    └── dailies-cli/
```

---

## 4. Crate Specifications

### 4.1 `dailies-domain` — pure types and rules

No I/O, no async, no dependencies on other Dailies crates.

```
dailies-domain/src/
├── project                 # Project, ProjectId                        PR-1
├── session                 # SessionId, Mode (single|worktree), Status SE-*
├── agent                   # AgentDefinition, AgentState               AG-3 AG-5
├── environment             # EnvStatus, ProcessSpec, ProcessStatus     EN-5 EN-9
├── database                # Engine, Mode (shared|clone|empty), DbRef  EN-3
├── site_url                # <branch>.<project>.localhost rules        EN-6
├── config/
│   ├── schema              # .dailies.toml shape                       PR-2 §9
│   ├── merge               # apply .dailies.local.toml overrides
│   └── placeholders        # {{url}} {{domain}} {{branch}} {{database}} {{ports.x}}  EN-4
├── policies/
│   ├── destructive         # what may be dropped / removed             NF-6
│   ├── conflict            # active session in the same directory      SE-5
│   └── merge_strategy      # merge | squash | rebase                   RV-2
├── events                  # SessionReady, AgentStateChanged, LogLine, ProcessExited…
└── error
```

### 4.2 `dailies-git` — ƒ

```
dailies-git/src/
├── cmd                     # runs the git binary, parses output
├── worktree                # add / remove worktree                     SE-2 SE-8
├── branch
├── status                  # uncommitted-changes check                 SE-8 NF-6
├── diff                    # changed files + hunks                     RV-1
├── commit                  # commit / discard                          RV-2
├── merge                   # merge into base                           RV-2
├── carry                   # move uncommitted changes to a worktree    SE-9
└── github                  # create PR via `gh`                        RV-5
```

### 4.3 `dailies-agents`

```
dailies-agents/src/
├── detect          ƒ       # find claude, codex, gemini, opencode… on PATH  AG-1
├── pty             ƒ       # spawn in a pseudo-terminal (portable-pty)      AG-2
├── runner          ⚙       # one per agent: owns the PTY, streams output    AG-2
├── heuristics      ƒ       # guess state from raw PTY output                AG-5
├── acp/                    # Agent Client Protocol                          AG-4
│   ├── client      ⚙
│   └── mapping     ƒ       # ACP messages → AgentState
└── context_file    ƒ       # URL, DB name, ports written for the agent      AG-6
```

### 4.4 `dailies-env` — ƒ

```
dailies-env/src/
├── copy                    # copy/symlink gitignored files, reflink where available  EN-1
├── deps                    # lockfile hashing, reuse parent deps, install steps      EN-2
├── dotenv                  # rewrite APP_URL, DB_DATABASE, SESSION_DOMAIN…           EN-4
├── hooks                   # after_create, before_start, before_delete               EN-8
└── stack_detect            # artisan, package.json, Gemfile, manage.py → template    PR-3
```

### 4.5 `dailies-db` — ƒ

```
dailies-db/src/
├── service                 # create / clone / drop entry point         EN-3
├── naming                  # safe database name from branch
├── mysql                   # sqlx + mysqldump fallback (also MariaDB)
├── postgres                # template cloning
├── sqlite                  # file copy
└── redis                   # logical DB / key prefix                   EN-10
```

### 4.6 `dailies-procs`

```
dailies-procs/src/
├── ports           ƒ       # hash-based allocator, skip in-use ports   EN-5
├── spec            ƒ       # Procfile-compatible parsing               EN-5
├── process         ⚙       # one per process: run, restart, capture    EN-5
├── group           ⚙       # all processes of one environment          EN-9
└── logs            ƒ       # ring buffer per process                   EN-9
```

### 4.7 `dailies-proxy`

```
dailies-proxy/src/
├── server          ⚙       # single app-wide HTTPS reverse proxy       EN-6
├── routes          ƒ       # host → port table
├── activity        ƒ       # last request time per route               EN-11
├── control         ⚙       # local control endpoint                    NF-7
├── auth            ƒ       # loopback only + per-install token         NF-7
└── ca/
    ├── authority   ƒ       # local certificate authority (rcgen + rustls)  EN-6
    ├── leaf        ƒ       # per-host certificates
    └── trust       ƒ       # one-time OS trust step                    Risks §13
```

### 4.8 `dailies-herd` — ƒ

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
├── sessions                # persisted for restart / reattach          SE-7
├── agents                  # custom agent definitions                  AG-3
└── ownership               # every DB / worktree / route Dailies created  NF-6
```

**Rule:** `ownership` is the single source of truth for NF-6. No database, worktree, or route may be dropped or removed unless an ownership record says Dailies created it.

### 4.10 `dailies-core` — facade and orchestration

```
dailies-core/src/
├── app                     # wiring: builds everything at startup (the "container")
├── runtime                 # owns the tokio runtime
├── config                  # reads .dailies.toml + .dailies.local.toml  PR-2
├── events          ⚙       # event bus → shells                         AG-5 TN-2
├── supervisor/
│   ├── session_manager ⚙   # owns all sessions, restores on start       SE-4 SE-7
│   ├── session         ⚙   # one per session, owns its subtree          NF-5
│   └── idle_watcher    ⚙   # stops idle environments                    EN-11
├── workflows/      ƒ       # multi-step operations across feature crates
│   ├── create_single                                                    SE-1 SE-5
│   ├── create_worktree                                                  SE-2
│   ├── end_session                                                      SE-8
│   ├── compare             # same prompt → many agents                  SE-6
│   ├── move_to_worktree                                                 SE-9
│   ├── environment_up      # copy → deps → db → env → hooks → procs → route
│   ├── environment_down
│   ├── merge_and_cleanup                                                RV-2
│   └── review_comments     # diff comments → follow-up prompt           RV-4
├── api/                    # public surface, one module per UI area
│   ├── projects                                                         PR-*
│   ├── agents                                                           AG-*
│   ├── sessions                                                         SE-*
│   ├── environments        # start / stop / restart, logs               EN-9
│   ├── review                                                           RV-*
│   ├── terminals                                                        TN-1
│   └── launch              # open browser, side by side, open editor    EN-7 EN-14 RV-3
└── view_models/            # ProjectView, SessionView, EnvironmentView, DiffView, LogLine…
```

**Rules:**

- `api/` is the only public surface. Shells, the CLI, and `dailies-ffi` never reach into feature crates directly.
- `workflows/` is the only place that calls more than one feature crate.
- `view_models/` are the only types returned to shells; domain types never cross the API boundary.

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
└── commands/               # project, session, env, logs, trust
```

Built first (M0). Exercises the core headlessly for testing, scripting, and use by agents.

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
| `dailies-ffi`, `dailies-cli`, Linux shell | `dailies-core` only |

A feature crate that needs something from another feature crate is a sign the logic belongs in a `dailies-core` workflow.

---

## 6. Runtime Model (Supervision Tree)

What is alive while the app runs:

```
dailies-core
├── EventBus ⚙ ─────────────────────────────▶ shells (UI updates, notifications)
├── Proxy ⚙              one for the whole app, routes every *.localhost
├── ControlEndpoint ⚙
├── IdleWatcher ⚙        asks Proxy for activity, stops idle environments
└── SessionManager ⚙
     ├── Project "shop" main environment
     │    └── ProcessGroup ⚙ ── web ⚙ · queue ⚙ · vite ⚙
     ├── Session "fix-cart" (single, uses the main environment)
     │    ├── AgentRunner ⚙  (claude)
     │    └── Terminal ⚙
     └── Session "new-checkout" (worktree)
          ├── AgentRunner ⚙  (codex)
          ├── Terminal ⚙
          └── ProcessGroup ⚙ ── web ⚙ · queue ⚙ · vite ⚙
```

**Rules:**

1. Each actor owns its children. A crash affects only that actor; its parent decides whether to restart it or report an error (NF-5).
2. Ending a session means telling one session actor to shut down its subtree, then running the `end_session` workflow.
3. Single sessions never own an environment; they use the project's main environment and never modify the working directory on end (SE-8).
4. Actors communicate only through messages and the event bus. No shared mutable state between sessions.

---

## 7. Key Workflow: Create Worktree Session (SE-2)

```
workflows::create_worktree
 ├─ domain::policies::conflict ............ check
 ├─ git ................................... branch + worktree
 ├─ environment_up  (or herd::workspace if [herd] delegate = true)    EN-12
 │   ├─ env::copy ......................... .env, certs                EN-1
 │   ├─ env::deps ......................... reuse or install           EN-2
 │   ├─ db::service ....................... clone / empty + migrate    EN-3
 │   ├─ env::dotenv ....................... APP_URL, DB_DATABASE…      EN-4
 │   ├─ env::hooks ........................ after_create               EN-8
 │   ├─ procs ............................. web, queue, vite + ports   EN-5
 │   └─ proxy::routes ..................... HTTPS URL                  EN-6
 ├─ agents ................................ start agent in PTY         AG-2
 ├─ store ................................. session + ownership        SE-7 NF-6
 └─ events ................................ SessionReady { url } → shells
```

Teardown (`end_session`, SE-8) runs the same chain in reverse. `domain::policies::destructive` and `store::ownership` are checked before any drop or removal, and the user confirms with an exact list of what will be lost (NF-6).

---

## 8. Milestone Mapping

### M0 — Core spike (CLI)

Start with three crates; features are modules inside `dailies-core`:

```
crates/
├── dailies-domain/
├── dailies-core/
│   └── src/
│       ├── git/  env/  db/  procs/  proxy/     ← modules for now
│       ├── supervisor/  workflows/  api/
│       └── …
└── dailies-cli/
```

Not needed for M0: `agents`, `herd`, `store`, `ffi`.

### Later milestones

| Milestone | Architecture work |
|-----------|-------------------|
| **M1 — macOS MVP** | Add `dailies-agents`, `dailies-store`, `dailies-ffi`, `apps/macos`. Promote stable modules to feature crates. |
| **M2 — Any stack** | Postgres + Redis in `dailies-db`, `stack_detect` + `templates/`, ACP in `dailies-agents`. |
| **M3 — Herd & compare** | Add `dailies-herd`; `compare` workflow; side-by-side launch. |
| **M4 — Linux** | `apps/linux` on `dailies-core` directly; CI releases. |
| **M5 — Windows** | `apps/windows` via `dailies-ffi` (C# bindings); ConPTY + path handling. |

**Promotion rule:** move a module out of `dailies-core` into its own `dailies-*` crate when its API has stopped changing often, or when recompiling it slows down iteration on unrelated code.

---

## 9. Requirement Traceability

| Requirement | Location |
|-------------|----------|
| PR-1, PR-4 | `core/api/projects`, `store/projects`, `domain/project` |
| PR-2 | `core/config`, `domain/config/schema`, `domain/config/merge` |
| PR-3 | `env/stack_detect`, `templates/` |
| AG-1 | `agents/detect` |
| AG-2 | `agents/pty`, `agents/runner` |
| AG-3 | `domain/agent`, `store/agents` |
| AG-4 | `agents/acp` |
| AG-5 | `agents/heuristics`, `agents/acp/mapping`, `core/events` |
| AG-6 | `agents/context_file` |
| SE-1, SE-5 | `core/workflows/create_single`, `domain/policies/conflict` |
| SE-2 | `core/workflows/create_worktree` |
| SE-3 | `domain/config/schema` (`default_mode`) |
| SE-4 | `core/supervisor/session_manager` |
| SE-6 | `core/workflows/compare` |
| SE-7 | `store/sessions`, `core/supervisor/session_manager` |
| SE-8 | `core/workflows/end_session`, `git/status` |
| SE-9 | `core/workflows/move_to_worktree`, `git/carry` |
| EN-1 | `env/copy` |
| EN-2 | `env/deps` |
| EN-3 | `db/service`, `db/mysql`, `db/postgres`, `db/sqlite` |
| EN-4 | `env/dotenv`, `domain/config/placeholders` |
| EN-5 | `procs/process`, `procs/spec`, `procs/ports` |
| EN-6 | `proxy/server`, `proxy/routes`, `proxy/ca`, `domain/site_url` |
| EN-7, EN-14 | `core/api/launch` |
| EN-8 | `env/hooks` |
| EN-9 | `procs/group`, `procs/logs`, `core/api/environments` |
| EN-10 | `db/redis` |
| EN-11 | `core/supervisor/idle_watcher`, `proxy/activity` |
| EN-12 | `herd/detect`, `herd/workspace` |
| EN-13 | (P2 — future `dailies-compose` feature crate) |
| RV-1 | `git/diff` |
| RV-2 | `git/commit`, `git/merge`, `core/workflows/merge_and_cleanup`, `domain/policies/merge_strategy` |
| RV-3 | `core/api/launch` |
| RV-4 | `core/workflows/review_comments` |
| RV-5 | `git/github` |
| TN-1 | `core/api/terminals` |
| TN-2 | `core/events` → shell-native notifications |
| NF-5 | `core/supervisor` (actor isolation) |
| NF-6 | `domain/policies/destructive`, `store/ownership`, `git/status` |
| NF-7 | `proxy/auth`, `proxy/control` |
