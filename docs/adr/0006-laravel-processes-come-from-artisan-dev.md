# Laravel processes come from the project's own `artisan dev` registry

For Laravel projects, Dailies builds an environment's process list by running `php artisan dev:list --json` inside the worktree (after the session's `.env` is rewritten), then supervises each listed process itself. The app's own dev-process registration (for example a `DevServiceProvider` that adds queue listeners or drops `server` under Valet) stays the single definition, with nothing duplicated in `.dailies.toml`. Entries in `[processes]` add to or override the imported list. Rails' `Procfile.dev` is the same kind of process source.

A Laravel without `artisan dev` (before 13), where artisan knows no `dev:list` command, gets the stack preset's fallback processes instead: `server` (`php artisan serve`), `queue` (`php artisan queue:listen --tries=1`) and `vite` (`npm run dev`, or the project's package manager), which `[processes]` also adds to or overrides. Any other failure of `dev:list` fails setup with its output, since falling back would hide a broken app. The fallback lives in the preset, so changing the `server` command is one line there, and `dailies config show` lists it.

## Considered Options

- **Run `php artisan dev --json` as one process.** Less code, but Dailies would lose per-process status, logs, restart and stop, and would depend on the `@laravel/multiplex` event format.
- **Copy the processes into `.dailies.toml`.** Rejected: two definitions that drift apart.

## Later changes

- [ADR-0010](0010-laravel-and-vite-under-the-https-session-url.md) gives the laravel preset its own `server` and `vite` entries, which replace the listed ones by name, so the fallback now holds only `queue`.
