# Sessions run on the host and share the main checkout's services

A worktree session's processes (`php artisan serve`, queue workers, Vite…) run directly on the Mac, and its session database is created on the database server the main checkout already runs, usually the project's Sail MySQL container published on `127.0.0.1`. Dailies never starts, stops or installs those shared services; if they are down, session setup fails with a clear message (a `before_start` hook may start them). This keeps a new session light enough to be browsable in about 30 seconds (NF-3).

## Considered Options

- **A Docker Compose stack per session** (`docker compose -p <session>`). Faithful to Sail, but it means a database container per session, slow starts and container-to-container cloning. Kept as a later, opt-in mode (EN-13, P2).

## Consequences

- The host needs the project's runtimes (PHP with the right extensions, Node). Projects that only run inside containers aren't supported until EN-13.
