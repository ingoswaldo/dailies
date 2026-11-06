# Session databases use an admin login and server-side cloning

Dailies reads the database connection from the session's env file (per-stack presets: `DB_*` for Laravel, `DATABASE_URL` for Rails and Node). Sail container host names become `127.0.0.1` and the published port. Because Sail's app user cannot create databases, Dailies connects with an admin login (Sail preset: `root` with `DB_PASSWORD`, overridable in `.dailies.local.toml`) to create the session database and grant the app user access to it. MySQL databases are cloned on the server with SQL (each table's `SHOW CREATE TABLE` run in the session database, since `CREATE TABLE … LIKE` leaves out foreign keys and the auto-increment counter, then `INSERT … SELECT`, plus views, triggers and routines), not with `mysqldump`, so the Mac needs no MySQL client tools and no data leaves the server.

## Considered Options

- **`mysqldump | mysql` on the host.** The obvious path, but it needs client binaries that a Sail-only Mac doesn't have, and it streams all the data through the host.
- **`docker compose exec mysql mysqldump …`.** Ties cloning to Docker and to the compose service name.
