# A session's env file is the source of truth

Dailies rewrites the env file inside each worktree (default `.env`), replacing values such as `APP_URL` and `DB_DATABASE` with the session's own, and also injects `DAILIES_*` variables into every process it starts. Injecting variables alone would be simpler and leave files untouched, but the copied `.env` would still point at the main database: a `php artisan migrate:fresh` run from an editor's terminal inside the worktree would wipe main's data. Rewriting the file makes every command run in the worktree, by anyone, hit the session database.
