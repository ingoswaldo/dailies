# Dailies — Requirements Document

> **Name:** Dailies (in film, "dailies" are the raw footage reviewed each day to decide what makes the cut)
> **Tagline:** Watch every agent's work run before it makes the cut.
> **Status:** Draft v0.5 — 2026-12-10 (MVP shipped as v1.0; M1 leftovers before M2; decisions in `docs/adr/`, vocabulary in `GLOSSARY.md`)
> **Owner:** Personal project, to be published as open source on GitHub

Terms in **bold** throughout (project, main checkout, session, environment, keep, cut…) are defined in [`GLOSSARY.md`](../../GLOSSARY.md).
UI prototype: [`prototype/prototype.html`](../../prototype/prototype.html), screenshots in [`prototype/screens/`](../../prototype/screens/).

---

## 1. Overview

Dailies is a desktop app that brings the **Laravel Herd Workspaces experience to every stack**, with **coding-agent sessions built in**.

Every **worktree session** (an agent, or just you, working on its own branch in its own git worktree) becomes a **complete, running copy of your full-stack app**: env files in place, dependencies installed, its own database, background processes running, and its own HTTPS URL that you open and test **in your real browser**. A **single session** lets an agent work directly in your **main checkout**, which keeps running however you run it today.

It is agent-agnostic (Claude Code, Codex, Gemini CLI, OpenCode, any CLI agent), stack-agnostic through **stack presets** (Laravel first; Node, Rails and Django next), works alongside the tools you already use (Sail, Valet, Herd, Docker), uses the agents and subscriptions you already have, and needs no account, license, or API key of its own.

## 2. Problem Statement

Agents now write code faster than developers can **run and judge** it. For full-stack web developers, testing an agent's branch means:

- Gitignored files (`.env`, certs, `master.key`) are missing in a new worktree.
- Dependencies (`vendor`, `node_modules`, gems) must be reinstalled.
- Every branch shares **one database**, so one branch's migrations break another.
- Dev servers, workers, and Vite collide on ports.
- Sessions, cookies, Sanctum/CSRF, and OAuth callbacks break when the URL changes. (OAuth callbacks are not solved in v1; see §5.)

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
| G2 | **Every worktree session is a running full-stack environment**: env files, dependencies, own database, all processes, stable HTTPS URL. |
| G3 | **Test in the user's real browser** (Chrome, Firefox, Safari, Arc…), not an embedded preview. |
| G4 | **Stack-agnostic through stack presets**: Laravel first, then Node (Next, Nuxt, Remix, Express), Rails, Django, and anything that serves HTTP. |
| G5 | **Agent-agnostic**, using the user's own installed and logged-in agent CLIs. |
| G6 | **Plays well with existing tools**: works next to Sail, Valet and Herd, using the services the main checkout already runs, and never takes over the main checkout. |
| G7 | Native macOS app first, then Linux, then Windows, all on the same Rust core. |
| G8 | Free, open source (MIT), no telemetry, no account, no backend. |

## 5. Non-Goals (v1)

- Not a code editor or IDE (opens files in the user's editor).
- Not an AI service: no bundled models, no API keys, no billing, no AI-written summaries.
- Not a multi-agent orchestrator (no group chat, playbooks, agent-to-agent coordination).
- No embedded browser as the primary testing surface.
- No cloud execution, team features, or mobile app.
- Does not install, start, or manage database, cache or mail servers. It uses the **shared services** the main checkout already runs (Sail containers, DBngin, Homebrew, Postgres.app…). ([ADR-0002](../adr/0002-sessions-run-on-the-host-with-shared-services.md))
- Does not run, serve, or rewrite the **main checkout**. ([ADR-0004](../adr/0004-dailies-never-runs-the-main-checkout.md))
- Does not make OAuth callbacks work on session URLs; providers must be configured by the user.
- Does not import other tools' configs (`herd.yml`, `.isola.toml`, `conductor.json`).

## 6. Target Users

1. **Primary:** a full-stack web developer (the author: Laravel 11–13 on Sail and Valet, PHP and Node on the host, Chrome; daily changes; tests the full stack in the browser) running one or more coding agents, on macOS, Linux or Windows.
2. **Secondary:** Node, Rails, and Django developers with the same workflow, who have no Herd equivalent.

## 7. Functional Requirements

Priority: **P0** = MVP (M0–M1, and M1.1 for what the MVP turned out to need), **P1** = soon after MVP (M1.1–M3), **P2** = later. Milestones in §11.

### 7.1 Projects

| ID | Requirement | Priority |
|----|-------------|----------|
| PR-1 | Add a local git repository as a **project**. Its name comes from the folder name, is unique across projects, and can be edited when adding. When the repository has no `.dailies.toml`, adding may write a draft holding the chosen stack preset and default session mode; Dailies never edits or overwrites an existing one ([ADR-0004](../adr/0004-dailies-never-runs-the-main-checkout.md)). | P0 |
| PR-2 | Read the per-repo config `.dailies.toml` and the personal, gitignored `.dailies.local.toml` (see §9). | P0 |
| PR-3 | **Stack detection**: suggest the stack preset and a starter `.dailies.toml` by detecting the framework (`artisan`, `package.json` scripts, `Gemfile`/`bin/rails`, `manage.py`). | P1 |
| PR-4 | List projects with their sessions, agent states, and session URLs at a glance. | P0 |
| PR-5 | **Stack presets**: built-in defaults per framework (env keys to rewrite, database connection, dependency pairs, process source, which process receives the URL). `dailies config show` prints the effective config and where each value came from. ([ADR-0008](../adr/0008-stack-presets-instead-of-full-config-files.md)) | P0 Laravel · P1 Rails, Node, Django |
| PR-6 | **Remove** a project from Dailies (`dailies project remove <project>`; in the app, the ✕ in the top right corner of the project's card on Home while the pointer is over it, Remove Project… in the sidebar's context menu, and the menu bar). Refused while the project has any session, naming them so the user can keep, cut or end them first; the app confirms before removing. The main checkout, including `.dailies.toml`, is left untouched; Dailies forgets everything it stored about the project, so adding the folder again starts afresh. | P0 |

### 7.2 Agents

| ID | Requirement | Priority |
|----|-------------|----------|
| AG-1 | Detect installed agent CLIs on `PATH` (claude, codex, gemini, opencode, aider…), and in the folders their official installers use (such as `~/.local/bin`, `~/.opencode/bin` or npm's global bin) when an app opened from the desktop doesn't have those on its `PATH`. | P0 |
| AG-2 | Run any agent in a real pseudo-terminal (PTY), so every CLI agent works unmodified with its own login. Until ACP lands, a session's Agent view **is** this terminal: the agent's own interface. | P0 |
| AG-3 | **Agent definitions** as data: name, command, arguments, **prompt argument** (how to pass a first prompt), an optional **resume argument** (AG-7), and an optional **context argument** (AG-6). Built in for known agents; users can add custom ones. | P0 |
| AG-4 | Structured sessions via **ACP (Agent Client Protocol)** where supported: status, tool calls, permission prompts, the agent's question quoted in notifications. | P1 |
| AG-5 | **Agent state** per session: working / needs input / done / error. Basic: from the agent's own hooks where it has them (Claude Code: hooks passed with `--settings` that call the control endpoint; Codex: command hooks passed with `-c` that do the same, so its state is guessed until they first report, as Codex runs them only once the user trusts them) and output heuristics otherwise, shown as a guess. Precise: via ACP. | P0 basic → P1 via ACP |
| AG-6 | The agent knows its environment: `DAILIES_URL`, `DAILIES_DATABASE`, `DAILIES_SESSION` and `DAILIES_PORT_<PROCESS>` in its terminal and the session shell; a `.dailies/context.md` file in the worktree, excluded through `.git/info/exclude`; and the agent definition's context argument (Claude Code: `--append-system-prompt`) to point the agent at it. Dailies never edits `CLAUDE.md` or `AGENTS.md`. | P1 |
| AG-7 | **Resume** the agent's conversation. Every launch after a session's first resumes its current conversation, through the agent definition's resume argument: Single sessions share the main checkout, so a built-in agent resumes its exact conversation, never the checkout's latest. Claude Code is given a conversation id at its first launch (`--session-id`) and resumes exactly that one (`--resume`), falling back to `--continue` for sessions launched before the id was recorded; Gemini CLI does the same with `--session-id` and `--resume`, falling back to `--resume latest`; OpenCode is passed `--session ses_<id>` at every launch, falling back to `--continue`. Codex can't be given an id: a `SessionStart` hook passed on its command line reports its conversation id, its current conversation follows the agent's own `/new` and `/resume`, and it resumes with `resume <id>`, or with `resume` (Codex's picker) when no id was recorded. Codex runs its hooks, this one and its state hooks (AG-5), only once the user trusts them, in Codex's own review of new or changed hooks at the first launch that passes them; Codex saves that choice, and the hooks never change from launch to launch, so the review comes once per change of them. Dailies never writes an agent's own config to pass it these. A custom agent may resume the latest conversation in the checkout (SE-5 warns). An agent without a resume argument starts fresh. The app's button reads **Resume agent** after the first launch, and **Start new conversation** in the Session menu makes a new conversation the current one. A resume that fails shows the agent's exit with Start new conversation; Dailies never falls back to a new conversation on its own. CLI: `dailies session agent start <session>` resumes, `--new` starts a new conversation. | P0 |

### 7.3 Sessions

| Mode | Where the agent works | Branch | Environment | Agent |
|------|----------------------|--------|-------------|-------|
| **Single session** | The main checkout | Its current branch | None; uses whatever already runs the main checkout | Required |
| **Worktree session** | A new git worktree | New branch from the **base branch** | Its own (§7.4) | Optional |

The main checkout is **not** a session.

| ID | Requirement | Priority |
|----|-------------|----------|
| SE-1 | Create a **single session**: launch an agent in the main checkout, no new branch or worktree. | P0 |
| SE-2 | Create a **worktree session**: new branch + worktree + environment, then the agent (if any), in one action. | P0 |
| SE-3 | Choose the mode per session; default mode configurable per project. | P0 |
| SE-4 | Run several sessions and switch between them; worktree sessions run fully in parallel. | P0 |
| SE-5 | Warn before starting a single session where another session is already active in the main checkout. A single session is active from creation until it is ended, whether its agent runs or not; worktree sessions never count. When the new session's agent resumes the latest conversation in the checkout (a custom agent's resume argument), also warn that resuming may load another session's conversation. | P0 |
| SE-6 | Same prompt to multiple agents (one worktree session each, named `<branch>-<agent>`) to compare their results as running apps. | P1 |
| SE-7 | Persist sessions. When the host restarts, environments come back up (P0, [ADR-0001](../adr/0001-one-host-process-runs-the-core.md)); agents resume their conversation when they start again (AG-7). | P0 |
| SE-8 | **Session outcomes.** Worktree session: **Stop** (stop agent and processes, keep everything), **Keep** (RV-6), **Cut** (remove every owned resource including the branch, without merging; the confirmation lists the commits on no remote branch and the database that will be lost, and says that a pushed branch and its pull request stay on the remote). Single session: **End** (stop the agent; never touch the main checkout). Kept or cut sessions leave the app; no archive in v1. In the app, Stop and End on a session's screen and in the Session menu always ask first, as the agent's terminal output is lost, and Cut lists exactly what it loses before asking (NF-6); Cancel is the default in each, so Return alone never confirms. | P0 |
| SE-9 | Move a single session into a worktree, carrying its uncommitted changes. | P2 |
| SE-10 | The agent starts once the environment is ready, so it never races dependency installs or database cloning. If setup fails, the session shows the error and offers **Start agent anyway**. | P0 |
| SE-11 | **Naming.** A worktree session's name is the branch name as typed; a single session's is `<agent> on <branch>` (the short commit on a detached `HEAD`), fixed at creation. Its slug (lowercase; runs of other characters become `-`; at most 40 characters; `-xxxx` appended on collision or truncation) is fixed at creation and used for the session URL, the worktree folder (`~/.dailies/worktrees/<project>/<slug>`) and the session database name (`<project>_<slug>`, `-` → `_`, within engine limits). The base branch can be chosen per session from the local branches; by default it is the config's `base_branch`, or else the main checkout's current branch. A new branch starts from it; for an existing branch it is only what Keep merges into and Cut compares against. | P0 |
| SE-12 | A worktree session can have **no agent**: a running copy of any branch, e.g. a teammate's. Its branch may be new or already exist: a local branch is checked out as it is, and a branch exactly one remote has gets a local branch tracking it (Dailies never fetches). Dailies owns only a branch it created, so Cut keeps a local branch that existed before the session. A branch checked out elsewhere, or equal to the session's base branch, is refused. | P0 |

### 7.4 Environments (the core differentiator)

Each worktree session gets an **environment**. The main checkout has none in Dailies; it keeps running however the user runs it.

| ID | Requirement | Priority |
|----|-------------|----------|
| EN-1 | **Copy or link gitignored files** listed in config: `[copy] files` are copied, `[copy] link` are symlinked to the main checkout (`.env`, certs, `config/master.key`, `storage/app/public`…). | P0 |
| EN-2 | **Dependencies**: for each dependency pair (lockfile → directory → install command), reuse the main checkout's directory by copy-on-write clone when the lockfile is identical, then run the pair's optional `after_clone` command (for what the install would have done besides filling the directory, such as Composer's `post-autoload-dump` scripts); otherwise run the install command. | P0 |
| EN-3 | **Session database** per worktree session, modes `shared` / `clone` / `empty`, plus an `after` command (e.g. migrate). The mode defaults to `[database] mode` and can be chosen per session, when the config gives sessions a database. Engines: SQLite, MySQL (P0); PostgreSQL, MariaDB (P1). Created on the project's shared services ([ADR-0007](../adr/0007-session-databases-use-an-admin-login-and-server-side-cloning.md)): the connection is read from the env file through the preset; Sail container host names become `127.0.0.1` and the published port; an admin login creates the database and grants the app user access; MySQL is cloned on the server with SQL, so no client tools are needed. If the shared services are down, setup stops with a clear message. | P0 (SQLite, MySQL) |
| EN-4 | **Env rewriting**: the worktree's env file (default `.env`) is the source of truth and is rewritten with the session's values (`APP_URL`, `DB_DATABASE`/`DATABASE_URL`, `SESSION_DOMAIN`, `SANCTUM_STATEFUL_DOMAINS`, CORS origins, any key in config) using placeholders like `{{url}}`, `{{domain}}`, `{{session}}`, `{{branch}}`, `{{database}}`, `{{ports.<process>}}`. `DAILIES_*` variables are also injected into every process. ([ADR-0005](../adr/0005-session-env-file-is-the-source-of-truth.md)) | P0 |
| EN-5 | **Multiple processes per environment** (web server, queue workers, scheduler, Vite, websockets), each supervised separately with its own allocated port (`{{ports.<name>}}`, `SERVER_PORT`/`PORT`) and injected env. The list comes from a **process source**: Laravel's `php artisan dev:list --json` (Laravel with `artisan dev`; older versions fall back to preset defaults), Rails' `Procfile.dev` (P1), or the `[processes]` table, whose entries add to or override the imported ones. The process named `server` or `web` (configurable) receives the session URL. ([ADR-0006](../adr/0006-laravel-processes-come-from-artisan-dev.md)) | P0 |
| EN-6 | **Session URLs** via a built-in reverse proxy and local certificate authority: `https://<slug>.<project>.localhost:7443` (port configurable), served on loopback with no admin rights. Cookies are **isolated per session** by rewriting `SESSION_DOMAIN`. Opt-in **clean URLs** give port 443 (no port in the URL) and make the system resolve `*.localhost`, so Safari and server-side calls work. They need an admin prompt only on macOS 14 and 15, and are macOS only for now. ([ADR-0003](../adr/0003-localhost-urls-on-a-high-port.md), [ADR-0014](../adr/0014-clean-urls-from-a-launchd-socket-and-the-system-resolver.md)) | P0 (clean URLs in M1) |
| EN-7 | **Open in real browser**: one click opens the session's URL in the user's default (or chosen) browser. | P0 |
| EN-8 | **Lifecycle hooks**: `after_create`, `before_start`, `before_delete` commands (e.g. `php artisan storage:link`, `bin/rails db:prepare`, `npx prisma migrate deploy`). | P0 |
| EN-9 | Start / stop / restart an environment and each of its processes; stream each process's logs. A crashed process starts again on its own, unless its command wasn't found; the session shows as `crashing`, with the process and its last output, until it runs again. | P0 |
| EN-10 | Redis isolation per session (separate logical DB or key prefix). | P1 |
| EN-11 | Auto-stop idle environments after a configurable time (a **Stop**). | P1 |
| EN-12 | **Herd delegation**: for a Laravel project served by Laravel Herd, create and manage the session via Herd Workspaces instead of the built-in environment layer. | P2 |
| EN-13 | Per-session `docker compose` stack with a unique project name, for apps that need it. | P2 |
| EN-14 | Open two sessions in the browser side by side (e.g. two agents' results, or a session vs main). | P1 |
| EN-15 | **The app works under the HTTPS session URL without code changes**: the app sees requests as HTTPS (Laravel: the preset's `server` process tells PHP the request is secure), and the Vite dev server, including hot reload, works on the session page: Vite stays on plain HTTP on loopback, which Chrome lets an HTTPS page load from. ([ADR-0010](../adr/0010-laravel-and-vite-under-the-https-session-url.md)) | P0 |
| EN-16 | Session database actions: **Re-clone from main** and **Reset empty** (then the `after` command). | P1 |

### 7.5 Review and Git

| ID | Requirement | Priority |
|----|-------------|----------|
| RV-1 | Changed files and diffs per session, as uncommitted changes or the whole branch vs its base branch, refreshed live while the agent edits. | P0 |
| RV-2 | Stage or discard per file; commit. A single session commits or discards on the current branch. | P0 |
| RV-3 | Open a file or the worktree in the user's editor (VS Code, PhpStorm, Zed…). | P0 |
| RV-4 | Comments on diff lines, sent back to the agent as a follow-up prompt. | P1 |
| RV-5 | **Pull requests** (`pull-request` landing mode, §9). Through `gh` or `glab`, whichever is logged in to the host of the branch's remote (self-hosted included); without one, Dailies only pushes. **Create pull request** first looks up the session branch's pull request, as the agent may have opened one, and offers to create one only when there is none: it pushes if needed, then asks for a title (from the only commit, or the branch name), a body (from the commit list) and Draft; it targets the session's base branch, and refuses when the remote lacks it. The session stays open during review. The session header shows the pull request (`#123 · open`, draft, merged or closed) and opens it in the browser; the sidebar marks sessions whose pull request is merged. Its state is read when the session is opened, after Dailies' own push or create, and from a refresh button; Dailies never polls. A pull request closed without merging lets the user create another, or Cut. CLI: `dailies pr <session>` shows it, or creates it with `--title`, `--body`, `--draft`. | P1 |
| RV-6 | **Keep** (`merge` landing mode): merge the session branch into its base branch, then remove the chosen owned resources (one checkbox each: processes and route, session database, worktree, branch). Strategy: **squash** by default, or merge commit, or rebase. Processes and the session URL always go, as a kept session leaves the app; a resource left unticked stays and is no longer owned. The merge runs inside the main checkout only if it is on the base branch, has no uncommitted changes, and has no active single session; otherwise Dailies refuses and says why. If the base branch isn't checked out anywhere, Dailies merges without a checkout, whatever branch the main checkout is on. If it is checked out in a worktree other than the main checkout, Dailies refuses and names that worktree. Uncommitted session files are committed first with a message the user writes. On a conflict, nothing changes, and Dailies offers to ask the agent to rebase onto the base branch. Afterwards, Dailies reminds the user that the main checkout may need migrations or an install. | P0 |
| RV-7 | **Overlap** warning: show when two open sessions of a project changed the same file. | P1 |
| RV-8 | **Push** the session's branch, from a worktree session, or the main checkout's current branch from a single session. A **Push** button shows whenever the branch has commits its upstream lacks or has no upstream, and the commit box offers **Commit & push**. Dailies pushes with `-u` to the branch's upstream remote, else the only remote, else `origin`, and refuses when there is no remote or several without an `origin`. It never force-pushes and never fetches; a rejected push shows git's output. The remote branch is never an owned resource. CLI: `dailies push <session>`. | P0 |
| RV-9 | **Keep** (`pull-request` landing mode, [ADR-0013](../adr/0013-pull-request-projects-keep-without-merging.md)): never merges. Enabled once the code host reports the session's pull request merged (RV-5); it then removes the chosen owned resources as in RV-6. Refused while the session has uncommitted changes or unpushed commits. Without `gh` or `glab`, or when the code host can't be reached, Dailies asks the user to confirm the branch was merged. A pull request closed without merging keeps Keep disabled and says why. | P1 |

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
| NF-3 | A new worktree session is browsable in under ~30 seconds for a typical project with warm dependencies (lockfiles unchanged). |
| NF-4 | Lightweight: native app + Rust core, low idle memory. |
| NF-5 | A crashing agent, process, or environment never takes down the app or other sessions. |
| NF-6 | Destructive actions (drop database, remove worktree, delete branch, discard changes) always confirm and state exactly what will be lost. Dailies removes only **owned resources**, each recorded the moment it is created (before the next setup step runs, so a half-finished setup can still be cut). It never touches the main checkout's database or files. |
| NF-7 | The proxy and the control endpoint listen on loopback only. The control endpoint requires a per-install token; agent hooks use a per-session token. Other local processes or browser tabs can't trigger actions. |
| NF-8 | License: **MIT**. Do not copy code from AGPL projects (e.g. Maestro); MIT projects (isola, Orca, Sidebranch) may be studied and reused with attribution. |
| NF-9 | From M1, macOS releases are signed with Dailies' own certificate, not notarized, and distributed through GitHub Releases and the `ingoswaldo/homebrew-tap` cask. Linux releases are an x86_64 tarball on the same GitHub Releases and a formula in the same tap that builds from source. On both systems, `install.sh` from the latest release installs with one `curl` command. A pushed `vX.Y.Z` tag publishes the release. ([ADR-0018](../adr/0018-free-releases-without-the-apple-developer-program.md)) |
| NF-10 | Exactly one host process runs the core at a time (`dailies serve` or the app); every other caller is a client of its control endpoint. ([ADR-0001](../adr/0001-one-host-process-runs-the-core.md)) |

## 9. Per-Repository Config (`.dailies.toml`)

Committed to the repo; `.dailies.local.toml` (gitignored) holds personal overrides. Values merge in this order: **stack preset → `.dailies.toml` → `.dailies.local.toml`**. Unknown keys are errors.

A worktree session reads the file of the branch it checks out. When that differs from the main checkout's, creating the session needs the user's consent, as its hooks and processes run as the user and the branch may be someone else's.

A typical Laravel project needs only this, because the `laravel` preset supplies everything else:

```toml
stack = "laravel"                  # stack preset: laravel (P0) | rails | node | django (P1)
default_mode = "worktree"          # worktree | single
landing      = "merge"             # merge (Keep merges) | pull-request (Keep after the code host merged it)

[copy]
files = ["config/app.key"]         # copied into each worktree, besides the preset's .env
link  = ["storage/app/public"]     # symlinked to the main checkout

[database]
mode  = "clone"                    # shared | clone | empty
after = "php artisan migrate --force"   # runs after clone or empty, against the session database

[hooks]
after_create  = ["php artisan storage:link"]
before_delete = ["php artisan queue:clear"]
```

Never run `php artisan key:generate` in a hook when cloning: a new `APP_KEY` makes encrypted columns and stored sessions in the cloned database unreadable.

What the `laravel` preset supplies (each can be overridden in either file); listing `[[install]]` replaces all of its pairs, so a project changes or drops the Composer pair's `after_clone` by listing its pairs with or without it). The `[copy]` lists are the exception: each file's paths add to the preset's, and a path any of them lists under `link` is linked, not copied, so a project that links `.env` keeps doing so:

```toml
base_branch = "<main checkout's current branch>"

[copy]
files = [".env"]                   # the session's env file starts as the main checkout's

[env]
file = ".env"                      # the env file Dailies rewrites

[env.set]                          # rewritten in the session's env file
APP_URL                  = "{{url}}"
DB_DATABASE              = "{{database}}"
SESSION_DOMAIN           = "{{domain}}"
SANCTUM_STATEFUL_DOMAINS = "{{domain}},{{domain}}:{{proxy_port}}"
SERVER_PORT              = "{{ports.server}}"

[database]
mode = "clone"                     # each session gets a copy of the main checkout's database

[database.connection]              # where the connection is read from
keys = "DB_*"                      # DB_CONNECTION, DB_HOST, DB_PORT, DB_DATABASE, DB_USERNAME, DB_PASSWORD

[[install]]                        # dependency pairs; npm, yarn and pnpm lockfiles are detected
lockfile    = "composer.lock"
dir         = "vendor"
command     = "composer install"
after_clone = "composer run-script post-autoload-dump"   # runs only when vendor was cloned

[[install]]
lockfile = "package-lock.json"
dir      = "node_modules"
command  = "npm ci"

[processes]
from   = "artisan-dev"             # process source; older Laravel falls back to a queue listener
server = "php -S 127.0.0.1:{{ports.server}} -t public '{{laravel.router}}'"   # requests read as HTTPS
vite   = "npm run dev -- --host 127.0.0.1 --port {{ports.vite}} --strictPort"  # with a package.json

[proxy]
process = "server"                 # the process that receives the session URL
```

Personal overrides, e.g. the admin login used to create session databases (Sail preset default: `root` with `DB_PASSWORD`):

```toml
# .dailies.local.toml
[database.admin]
user         = "root"
password_env = "DB_PASSWORD"       # read from the session's env file
```

Extra processes add to (or replace by name) the imported ones:

```toml
[processes]
reverb = "php artisan reverb:start --port={{ports.reverb}}"
```

Rails example (P1):

```toml
stack = "rails"                    # DATABASE_URL, Procfile.dev, process "web"

[copy]
files = ["config/master.key", ".env"]

[database]
mode  = "clone"
after = "bin/rails db:prepare"
```

**Placeholders:** `{{url}}` (full session URL), `{{domain}}` (host without port), `{{session}}` (slug), `{{branch}}`, `{{database}}`, `{{database_url}}`, `{{ports.<process>}}`, `{{proxy_port}}`, `{{tls.cert}}`, `{{tls.key}}`, `{{laravel.router}}` (Dailies' router for PHP's built-in server, which tells Laravel the request is HTTPS).

## 10. Architecture

Shared Rust core with thin native UI shells. Details in [`architecture.md`](architecture.md); decisions in [`docs/adr/`](../adr/).

```
┌──────────────────┐ ┌──────────────────┐ ┌──────────────────┐ ┌──────────────────┐
│ macOS shell      │ │ Linux shell      │ │ Windows shell    │ │ dailies CLI      │
│ SwiftUI          │ │ GTK4 (gtk-rs)    │ │ WinUI / C#       │ │ serve = host     │
│ SwiftTerm        │ │ libadwaita, VTE  │ │ ConPTY terminal  │ │ other = client   │
│  (M1, host)      │ │  (M1.2, host)    │ │  (M5, host)      │ │  (M0)            │
└────────┬─────────┘ └────────┬─────────┘ └────────┬─────────┘ └────────┬─────────┘
         │ UniFFI             │ direct Rust        │ UniFFI (C#)        │ direct / control endpoint
┌────────┴────────────────────┴────────────────────┴────────────────────┴─────────┐
│                               dailies-core (Rust)                                │
│  projects · sessions · git/worktrees · agent runner                              │
│  environments: copy · deps · session database · env rewrite · hooks              │
│  process sources · process manager · ports · HTTPS proxy + local CA              │
│  stack presets · config · events · store (owned resources) · control endpoint    │
│  platform: macOS · Linux (trust, detect, open URL, open editor)                  │
└──────────────────────────────────────────────────────────────────────────────────┘
```

**Rules:** all logic lives in the core; shells only render state and forward actions. One host process runs the core at a time; the `dailies` CLI either is the host (`dailies serve`) or a client of the running host.

### Platforms

| System | App | Since |
|--------|-----|-------|
| **macOS** 14 and later | The SwiftUI app | M1 |
| **Linux** (verified on Ubuntu 24.04 with GNOME) | The GTK app ([ADR-0016](../adr/0016-on-linux-the-gtk-app-is-the-host.md)) | M1.2 |
| **Windows** | A WinUI app | M5 |

What differs between the systems (trusting the certificate authority, detecting browsers and editors, opening a URL, opening the editor) lives in the core's platform layer ([`architecture.md`](architecture.md) §4.10). Other Linux distributions and desktops should work but aren't verified. Running the Linux app under WSL isn't supported.

## 11. Milestones

| Milestone | Scope |
|-----------|-------|
| **M0 — Core (CLI)** | Worktree sessions for Laravel projects from the CLI: `dailies serve` (host), `project add`, `session create / stop / start / cut`, `config show`, `trust`, `open`, `logs`. Copy and link files, reuse or install dependencies, SQLite and MySQL session databases on shared services, env rewrite, `artisan dev` processes, Vite and HTTPS working under `https://<slug>.<project>.localhost:7443` in Chrome. Store with owned resources from day one; sessions restored when the host restarts. Accepted on **vensure** (MySQL on Sail) and **techdepcrm** (SQLite). |
| **M1 — macOS MVP** | SwiftUI app as the host: projects, single and worktree sessions, agent terminal with basic agent state, environment status and logs, changes with live diffs, staging and commit, Keep / Cut / Stop / End, session shell, open in browser and editor, opt-in clean URLs, signed releases through GitHub Releases, Homebrew and `install.sh`. All P0. |
| **M1.1 — Push, resume, pull requests** | Push and Commit & push (RV-8), resume the agent's conversation (AG-7, SE-7), the `pull-request` landing mode with pull requests through `gh` or `glab` and Keep after the merge (RV-5, RV-9). |
| **M1.2 — Linux** | A GTK4 and libadwaita app as the host on Linux ([ADR-0016](../adr/0016-on-linux-the-gtk-app-is-the-host.md)), with the macOS MVP's features and M1.1's (push, resume, the `pull-request` landing mode): the same screens, VTE agent terminals and session shells, Keep / Cut / Stop / End, Settings. The core's platform layer trusts the certificate authority, detects browsers and editors, and opens URLs and the editor on Linux. Closing the window quits Dailies, after confirming. Installed from source with one script, which adds Dailies to the desktop's application menu. Built and tested by CI on Ubuntu. Released with the macOS app (NF-9) as an x86_64 tarball that `install.sh` installs, and as a Homebrew formula. **Out of scope:** clean URLs (session URLs keep the proxy's port), `.deb`, AppImage, Flatpak and Snap packages, running under WSL, the Windows app (M5). From parity on, every new feature ships in the macOS and Linux apps together; until then macOS gets only fixes. |
| **M2 — Any stack** | Rails, Node and Django presets, stack detection, PostgreSQL and MariaDB, `Procfile.dev`, Redis isolation, idle auto-stop, session database re-clone and reset. Starts after the M1 leftovers (the Linux acceptance and the macOS and Linux parity gaps) ship as v1.0.x. Each feature is done only when it works in the core, the CLI where it has a command, and both the macOS and Linux apps. |
| **M3 — Agents & compare** | ACP structured view, agent environment context (AG-6), notifications, agent state from Codex's hooks, following conversation switches made inside Gemini CLI and OpenCode, same prompt to many agents, side-by-side browser compare, overlap warning, review comments to the agent. |
| **M5 — Windows** | WinUI shell; ConPTY and path handling verified. |
| **Later (P2)** | Herd delegation, per-session Docker Compose, move a single session into a worktree. |

## 12. Acceptance Targets

The pre-build validation spike (trying Herd Workspaces and isola + Orca first) was dropped: the requirements are clear enough. Instead:

- **Manual acceptance** runs on the author's real projects: **vensure** (Laravel 13, MySQL on Sail, `artisan dev` with several queue listeners, Valet for main) and **techdepcrm** (Laravel 13, SQLite, Vite, database queue).
- **Linux acceptance (M1.2)** runs on an Ubuntu 24.04 GNOME desktop (a virtual machine will do), on vensure and techdepcrm, through the same checklist as the macOS acceptance: install, start, add a project, create a worktree session, open its URL in Firefox and Chrome with a trusted certificate, use the agent terminal, Keep and Cut.
- **Automated tests** run against small generated fixture repositories in `tests/fixtures/`.

## 13. Risks

| Risk | Mitigation |
|------|------------|
| Herd already serves Laravel well. | Focus on Sail/Valet users and on other stacks; Herd delegation is P2. |
| Database cloning differs per engine and can be slow for large DBs. | Server-side SQL cloning for MySQL (no data through the host); `empty` + `after` command as the fast alternative; Postgres template cloning in M2. |
| Agent state from raw PTY output is unreliable. | The agent's own hooks where available (Claude Code); clearly labeled heuristics otherwise; ACP in M3. |
| macOS doesn't resolve `*.localhost` subdomains: Safari, Node and server-side code fail; only Chrome and Firefox resolve them themselves. | Chrome/Firefox in M0. macOS 26 resolves `*.localhost` itself. On 14 and 15, opt-in clean URLs in M1 install `/etc/resolver/localhost` ([ADR-0014](../adr/0014-clean-urls-from-a-launchd-socket-and-the-system-resolver.md); confirmed on macOS 15). |
| Laravel behind a TLS proxy sees plain HTTP by default (no trusted proxies), so it generates `http://` links. | The Laravel preset's `server` process runs Dailies' router, which tells PHP the request is HTTPS, without app changes; verified on vensure and techdepcrm in the M0 spike ([ADR-0010](../adr/0010-laravel-and-vite-under-the-https-session-url.md)). |
| `laravel-vite-plugin` derives Vite's host from `APP_URL` including its port, and Node can't resolve `*.localhost` on macOS, so its TLS env vars don't work with session URLs. | Vite stays on plain HTTP at `127.0.0.1` on its own port, which Chrome treats as secure; verified with hot reload in the M0 spike ([ADR-0010](../adr/0010-laravel-and-vite-under-the-https-session-url.md)). Safari waits for clean URLs. |
| `php artisan dev` only exists in recent Laravel 13 releases. | The preset falls back to `queue:listen` when `dev:list` is unavailable; its own `server` and `vite` run either way. |
| Sail's app user can't create databases. | Admin login (Sail default: `root` with `DB_PASSWORD`), overridable locally. |
| Three UI shells are a lot for one person. | Strict "logic in core" rule; Linux and Windows after the macOS MVP, Linux first, as its app calls the core directly in Rust. |
| Crowded market, fast-moving competitors. | Stay focused on the environment niche; interoperate rather than compete on orchestration. |
| Signing and notarization need the paid Apple Developer Program, and Dailies is free. | Releases are signed with Dailies' own long-lived certificate, so macOS keeps its grants across upgrades, and aren't notarized. The cask and `install.sh` remove the quarantine flag, so the app opens without a Gatekeeper prompt. Enrolling later means swapping the certificate and adding a notarization step ([ADR-0018](../adr/0018-free-releases-without-the-apple-developer-program.md)). |

## 14. Open Questions

1. Confirm "Dailies" is free to use: domain (e.g. `dailies.dev`), GitHub org, and a USPTO trademark search.

Resolved in the 2026-11-02 design review:

- ~~Default local domain~~ → `.localhost` on a high port, with opt-in clean URLs ([ADR-0003](../adr/0003-localhost-urls-on-a-high-port.md)).
- ~~Import `herd.yml` / `.isola.toml` / `conductor.json`?~~ → No, not in v1.
- ~~Proxy on 443 vs a high port~~ → High port by default; 443 through opt-in clean URLs in M1, from a launchd socket ([ADR-0014](../adr/0014-clean-urls-from-a-launchd-socket-and-the-system-resolver.md)).
- ~~Merge strategy default~~ → Squash.
