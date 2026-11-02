# Laravel processes come from the project's own `artisan dev` registry

For Laravel projects, Dailies builds an environment's process list by running `php artisan dev:list --json` inside the worktree (after the session's `.env` is rewritten), then supervises each listed process itself. The app's own dev-process registration (for example a `DevServiceProvider` that adds queue listeners or drops `server` under Valet) stays the single definition, with nothing duplicated in `.dailies.toml`. Entries in `[processes]` add to or override the imported list. Rails' `Procfile.dev` is the same kind of process source.

## Considered Options

- **Run `php artisan dev --json` as one process.** Less code, but Dailies would lose per-process status, logs, restart and stop, and would depend on the `@laravel/multiplex` event format.
- **Copy the processes into `.dailies.toml`.** Rejected: two definitions that drift apart.
