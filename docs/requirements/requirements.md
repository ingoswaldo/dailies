# Dailies — Requirements Document

> **Name:** Dailies (in film, "dailies" are the raw footage reviewed each day to decide what makes the cut)
> **Tagline:** Watch every agent's work run before it makes the cut.
> **Status:** Draft v0.2 — 2026-11-02
> **Owner:** Personal project, to be published as open source on GitHub

---

## 1. Overview

Dailies is a desktop app that brings the **Laravel Herd Workspaces experience to every stack**, with **coding-agent sessions built in**.

Every session (an agent working in the main checkout, or in its own git worktree) becomes a **complete, running copy of your full-stack app**: env files in place, dependencies installed, its own database, background processes running, and its own HTTPS URL that you open and test **in your real browser**.

It is agent-agnostic (Claude Code, Codex, Gemini CLI, OpenCode, any CLI agent), stack-agnostic (Laravel, Node, Rails, Django, …), uses the agents and subscriptions you already have, and needs no account, license, or API key of its own.

## 2. Problem Statement

Agents now write code faster than developers can **run and judge** it. For full-stack web developers, testing an agent's branch means:

- Gitignored files (`.env`, certs, `master.key`) are missing in a new worktree.
- Dependencies (`vendor`, `node_modules`, gems) must be reinstalled.
- Every branch shares **one database**, so one branch's migrations break another.
- Dev servers, workers, and Vite collide on ports.
- Sessions, cookies, Sanctum/CSRF, and OAuth callbacks break when the URL changes.

### What exists today (researched 2026-11-02)

| Tool | Open source | Agent sessions | Full environment per branch | Any stack | Platforms |
|------|-------------|----------------|-----------------------------|-----------|-----------|
| **Maestro** | Yes (AGPL-3.0) | Yes, strong | No (embedded preview only) | — | Mac, Win, Linux |
| **Orca** | Yes (MIT) | Yes | No (manual dev server) | — | Mac, Win, Linux |
| **Conductor** | No | Yes | Via hand-written scripts + port var | Yes (scripted) | Mac only |
| **Laravel Herd Workspaces** | No | Yes ("Build with AI") | **Yes, excellent** | **Laravel/PHP only** | Mac, Win |
| **isola** | Yes (MIT) | No (CLI, pairs with Orca) | Yes, but **Postgres only**, CLI/TUI | Yes | Mac, Linux (Win experimental) |
| **Sidebranch** | Yes (MIT) | No | Partial: one dev command, no DB | Yes | Chromium extension |
| **JetBrains Air** | No | Yes | No | — | Mac (IDE plugin) |
| **Unstoppable** | No | Yes | No | — | Mac, Win |

**Gap:** no tool combines agent sessions **and** Herd-quality full-stack environments, for **any stack**, in a **GUI**, **cross-platform**, **open source**.

## 3. Positioning

> **"Herd Workspaces for every stack — with your coding agents built in."**

Dailies does not try to be the best agent orchestrator (Maestro and Orca are). Its focus is the moment after the agent finishes: **run it, open it in your browser, judge it, keep it or cut it.**

## 4. Goals

| ID | Goal |
|----|------|
| G1 | Two session modes: **single sessions** in the main checkout, and **worktree sessions** isolated for parallel work. |
| G2 | **Every session is a running full-stack environment**: env files, dependencies, own database, all processes, stable HTTPS URL. |
| G3 | **Test in the user's real browser** (Chrome, Firefox, Safari, Arc…), not an embedded preview. |
| G4 | **Stack-agnostic**: Laravel, Node (Next, Nuxt, Remix, Express), Rails, Django, and anything that serves HTTP. |
| G5 | **Agent-agnostic**, using the user's own installed and logged-in agent CLIs. |
| G6 | **Plays well with existing tools**: delegate to Laravel Herd when present; interoperate with isola-style configs. |
| G7 | Native macOS app first; Linux and Windows on the same Rust core. |
| G8 | Free, open source (MIT), no telemetry, no account, no backend. |

## 5. Non-Goals (v1)

- Not a code editor or IDE (opens files in the user's editor).
- Not an AI service: no bundled models, no API keys, no billing.
- Not a multi-agent orchestrator (no group chat, playbooks, agent-to-agent coordination).
- No embedded browser as the primary testing surface.
- No cloud execution, team features, or mobile app.
- Does not install or manage database **servers**; it uses servers the user already runs (Herd, DBngin, Homebrew, Docker, Postgres.app…).

## 6. Target Users

1. **Primary:** a full-stack web developer (the author: Laravel, daily changes, tests the full stack in the browser) running one or more coding agents.
2. **Secondary:** Node, Rails, and Django developers with the same workflow, who have no Herd equivalent.

## 7. Functional Requirements

Priority: **P0** = MVP, **P1** = soon after MVP, **P2** = later.

### 7.1 Projects

| ID | Requirement | Priority |
|----|-------------|----------|
| PR-1 | Add a local git repository as a project. | P0 |
| PR-2 | Read the per-repo config file `.dailies.toml` (see §9). | P0 |
| PR-3 | **Stack detection**: suggest a starter config by detecting the framework (`artisan`, `package.json` scripts, `Gemfile`/`bin/rails`, `manage.py`, `docker-compose.yml`). | P1 |
| PR-4 | List projects with their sessions, environments, and URLs at a glance. | P0 |

### 7.2 Agents

| ID | Requirement | Priority |
|----|-------------|----------|
| AG-1 | Detect installed agent CLIs on `PATH` (claude, codex, gemini, opencode, aider…). | P0 |
| AG-2 | Run any agent in a real pseudo-terminal (PTY), so every CLI agent works unmodified with its own login. | P0 |
| AG-3 | Custom agents defined as data (name + command + args), editable by the user. | P0 |
| AG-4 | Structured sessions via **ACP (Agent Client Protocol)** where supported: status, tool calls, permission prompts. | P1 |
| AG-5 | Agent state shown per session: working / needs input / done / error. | P0 basic → P1 via ACP |
| AG-6 | Give the agent its environment's details (URL, database name, ports) via env vars and a generated context file, so it can test its own work. | P1 |

### 7.3 Sessions

| Mode | Where the agent works | Branch | Environment |
|------|----------------------|--------|-------------|
| **Single session** | The project's main working directory | Current branch | The project's main environment |
| **Worktree session** | A new git worktree | New branch | Its own full environment (§7.4) |

| ID | Requirement | Priority |
|----|-------------|----------|
| SE-1 | Create a **single session**: launch an agent in the main working directory, no new branch or worktree. | P0 |
| SE-2 | Create a **worktree session**: new branch + worktree + environment + agent, in one action. | P0 |
| SE-3 | Choose the mode per session; default mode configurable per project. | P0 |
| SE-4 | Run several sessions and switch between them; worktree sessions run fully in parallel. | P0 |
| SE-5 | Warn before starting a single session where another session is already active in the same directory. | P0 |
| SE-6 | Same prompt to multiple agents (one worktree session each) to compare their results as running apps. | P1 |
| SE-7 | Persist sessions across app restarts; reattach or resume where the agent supports it. | P1 |
| SE-8 | End a session. Single: stop agent; never modify the working directory. Worktree: stop agent and environment; optionally remove worktree and **drop its database** (warn on uncommitted changes). | P0 |
| SE-9 | Move a single session into a worktree, carrying its uncommitted changes. | P2 |

### 7.4 Environments (the core differentiator)

Each worktree session gets an environment; the main checkout has one too.

| ID | Requirement | Priority |
|----|-------------|----------|
| EN-1 | **Copy or symlink gitignored files** listed in config (`.env`, `.env.local`, certs, `config/master.key`, `storage/app/public`…). | P0 |
| EN-2 | **Dependencies**: run configured install steps; reuse the parent's `vendor`/`node_modules` when lock files are identical (copy-on-write clone where the filesystem supports it). | P0 |
| EN-3 | **Database per session**, modes `shared` / `clone` / `empty` (+ migrate), for **MySQL, MariaDB, PostgreSQL, and SQLite**, on servers the user already runs. | P0 (SQLite, MySQL, Postgres) |
| EN-4 | **Env rewriting**: update `APP_URL`, `DB_DATABASE`/`DATABASE_URL`, `SESSION_DOMAIN`, `SANCTUM_STATEFUL_DOMAINS`, CORS origins, and any key listed in config, with placeholders like `{{url}}`, `{{domain}}`, `{{branch}}`, `{{database}}`, `{{port}}`. | P0 |
| EN-5 | **Multiple processes per environment** (web server, queue worker, scheduler, Vite, websockets), each with an auto-assigned port and injected env. Procfile-compatible. | P0 |
| EN-6 | **Stable HTTPS URLs** via a built-in reverse proxy and local certificate authority: `<branch>.<project>.localhost` (or `.test`). Subdomains of the parent so parent-scoped cookies keep working. | P0 |
| EN-7 | **Open in real browser**: one click opens the session's URL in the user's default (or chosen) browser. | P0 |
| EN-8 | **Lifecycle hooks**: `after_create`, `before_start`, `before_delete` commands (e.g. `php artisan storage:link`, `bin/rails db:prepare`, `npx prisma migrate deploy`). | P0 |
| EN-9 | Start / stop / restart an environment; stream each process's logs. | P0 |
| EN-10 | Redis isolation per session (separate logical DB or key prefix). | P1 |
| EN-11 | Auto-stop idle environments after a configurable time. | P1 |
| EN-12 | **Herd delegation**: for a Laravel project served by Laravel Herd, create and manage the session via Herd Workspaces (`herd workspace …`) instead of the built-in environment layer. | P1 |
| EN-13 | Per-session `docker compose` stack with a unique project name, for apps that need it. | P2 |
| EN-14 | Open two sessions in the browser side by side (e.g. two agents' results, or a session vs main). | P1 |

### 7.5 Review and Git

| ID | Requirement | Priority |
|----|-------------|----------|
| RV-1 | Changed files and diffs per session. | P0 |
| RV-2 | Single session: commit or discard on the current branch. Worktree session: commit, discard, or **merge into base and clean up** (worktree, database, URL) in one action. | P0 |
| RV-3 | Open a file or the worktree in the user's editor (VS Code, PhpStorm, Zed…). | P0 |
| RV-4 | Comments on diff lines, sent back to the agent as a follow-up prompt. | P1 |
| RV-5 | Create a GitHub PR from a session branch (via `gh` if installed). | P2 |

### 7.6 Terminals and Notifications

| ID | Requirement | Priority |
|----|-------------|----------|
| TN-1 | Extra shell terminal per session, with the session's environment loaded. | P0 |
| TN-2 | System notification when an agent finishes, errors, or needs input, including the session's URL. | P1 |

## 8. Non-Functional Requirements

| ID | Requirement |
|----|-------------|
| NF-1 | No account, no telemetry, no network calls of its own; only the agents talk to their providers. |
| NF-2 | Never stores or handles model credentials; agents use their own existing auth. |
| NF-3 | A new worktree session is browsable in under ~30 seconds for a typical project with warm dependencies. |
| NF-4 | Lightweight: native app + Rust core, low idle memory. |
| NF-5 | A crashing agent, process, or environment never takes down the app or other sessions. |
| NF-6 | Destructive actions (drop database, remove worktree, discard changes) always confirm and state exactly what will be lost; never drop a database Dailies didn't create; never touch the main database. |
| NF-7 | Proxy and control endpoints listen on loopback only and require a per-install token, so other local processes or browser tabs can't trigger actions. |
| NF-8 | License: **MIT**. Do not copy code from AGPL projects (e.g. Maestro); MIT projects (isola, Orca, Sidebranch) may be studied and reused with attribution. |

## 9. Per-Repository Config (`.dailies.toml`)

Committed to the repo; a `.dailies.local.toml` (gitignored) holds personal overrides. Laravel example:

```toml
default_mode = "worktree"          # or "single"

[copy]
files = [".env", "storage/app/public"]

[install]
steps = ["composer install", "npm install"]
reuse_when_lockfiles_match = true

[database]
mode = "clone"                     # shared | clone | empty
migrate = true                     # run migrations on "empty"
migrate_command = "php artisan migrate --seed"

[env]
APP_URL = "{{url}}"
DB_DATABASE = "{{database}}"
SESSION_DOMAIN = "{{domain}}"
VITE_PORT = "{{ports.vite}}"

[processes]
web   = "php artisan serve --port={{ports.web}}"
queue = "php artisan queue:work"
vite  = "npm run dev -- --port={{ports.vite}}"

[hooks]
after_create  = ["php artisan key:generate --force", "php artisan storage:link"]
before_delete = ["php artisan queue:clear"]

[herd]
delegate = true                    # use Herd Workspaces when Herd serves this site
```

Rails example (`processes`):

```toml
[processes]
web = "bin/rails server -p {{ports.web}}"
css = "bin/rails tailwindcss:watch"
job = "bin/jobs"

[env]
DATABASE_URL = "{{database_url}}"
```

## 10. Architecture

Shared Rust core with thin native UI shells.

```
┌──────────────────┐ ┌──────────────────┐ ┌──────────────────┐
│ macOS shell      │ │ Linux shell      │ │ Windows shell    │
│ SwiftUI          │ │ GTK (gtk-rs)     │ │ WinUI / C#       │
│ SwiftTerm        │ │ VTE              │ │ ConPTY terminal  │
│      (v1)        │ │    (later)       │ │    (later)       │
└────────┬─────────┘ └────────┬─────────┘ └────────┬─────────┘
         │ UniFFI             │ direct Rust        │ UniFFI (C#)
┌────────┴────────────────────┴────────────────────┴─────────┐
│                    dailies-core (Rust)                      │
│  projects · sessions · git/worktrees · agent runner         │
│  environments: copy · install · database · env rewrite      │
│  process manager · port allocator · HTTPS proxy + local CA  │
│  Herd adapter · config · events · persistence               │
└─────────────────────────────────────────────────────────────┘
```

| Module | Responsibility | Candidate crates |
|--------|----------------|------------------|
| `git` | Worktrees, branches, diffs, commits, merges | shell out to `git` (simplest, full worktree support) |
| `agents` | Detect agents, PTY runner, ACP client | `portable-pty`, ACP Rust crate |
| `env` | File copy (copy-on-write where available), install steps, env rewriting | `reflink-copy`, `dotenvy` |
| `db` | Create / clone / drop per-session databases | `sqlx` (MySQL, Postgres), file copy for SQLite; `mysqldump` fallback |
| `procs` | Run and supervise multiple processes per environment, logs | `tokio::process` |
| `ports` | Stable per-session port allocation (hash-based, skip in-use) | std |
| `proxy` | `*.localhost` routing, HTTPS with local CA | `hyper`/`axum`, `rcgen`, `rustls` |
| `herd` | Detect Herd; drive `herd workspace` commands | CLI calls |
| `config` | Parse `.dailies.toml` + local overrides | `serde`, `toml` |
| `store` | Persist projects and sessions | `rusqlite` |
| `ffi` | API for native shells | `uniffi` |

**Rules:** all logic lives in the core; shells only render state and forward actions. A `dailies` CLI exercises the core headlessly (useful for testing and for agents).

## 11. Milestones

| Milestone | Scope |
|-----------|-------|
| **M0 — Core spike (CLI)** | Worktree session for a Laravel project: copy `.env`, reuse/install deps, clone a **SQLite and MySQL** database, rewrite env, run `web` + `vite`, serve at `https://<branch>.<project>.localhost`, open in browser. Teardown drops everything it created. |
| **M1 — macOS MVP** | SwiftUI app: projects, single + worktree sessions, agent terminal, environment status and logs, open-in-browser, diffs, commit / merge-and-clean-up. All P0. |
| **M2 — Any stack** | Postgres, Rails/Node/Django templates, stack detection, Redis isolation, notifications, ACP. |
| **M3 — Herd & compare** | Herd delegation, side-by-side browser compare, same-prompt-to-many-agents. |
| **M4 — Linux** | GTK shell; GitHub Actions releases. |
| **M5 — Windows** | WinUI shell; ConPTY and path handling verified. |

## 12. Validation Before Building

Spend a few hours with existing tools to confirm the gap is real for the author's daily work:

1. **Laravel Herd Workspaces** + an agent on a real Laravel project.
2. **isola + Orca** on a Node or Rails project.
3. Write down every friction point; those become the M0/M1 acceptance criteria.

## 13. Risks

| Risk | Mitigation |
|------|------------|
| Herd already serves Laravel well. | Delegate to Herd (EN-12); win on Node, Rails, Django, Linux, and open source. |
| Database cloning differs per engine and can be slow for large DBs. | Start with SQLite + MySQL; Postgres template cloning; `empty` + seed mode as a fast alternative. |
| Agent state from raw PTY output is unreliable. | ACP where available; simple, clearly labeled heuristics otherwise. |
| `*.localhost` and local CA trust vary by OS/browser. | One-time trust step with clear instructions; fallback to `localhost:<port>`. |
| Three UI shells are a lot for one person. | Strict "logic in core" rule; Linux/Windows after the macOS MVP. |
| Crowded market, fast-moving competitors. | Stay focused on the environment niche; interoperate rather than compete on orchestration. |

## 14. Open Questions

1. Confirm "Dailies" is free to use: domain (e.g. `dailies.dev`), GitHub org, and a USPTO trademark search.
2. Default local domain: `.localhost` (no setup, works in modern browsers) vs `.test` (Herd/Valet convention, needs DNS setup).
3. Should Dailies read existing `herd.yml` / `.isola.toml` / `conductor.json` files to import a project's setup?
4. Proxy on port 443 (clean URLs, needs privileges) vs a high port.
5. Merge strategy default: merge commit, squash, or rebase?
