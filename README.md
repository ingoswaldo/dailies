# Dailies

Dailies turns every coding-agent session into a running copy of a full-stack web app, which you open in your own browser, judge, and keep or cut.

It is in early development: the first milestone (M0) is a `dailies` command line built from source. See the [requirements](docs/requirements/requirements.md), the [architecture](docs/requirements/architecture.md), the [glossary](GLOSSARY.md) and the [decision records](docs/adr/).

## Build from source

Install Rust with [rustup](https://rustup.rs). Dailies needs Rust 1.96 or later.

```bash
git clone https://github.com/ingoswaldo/dailies.git
cd dailies
cargo build
cargo run -p dailies-cli -- --version
```

The binary is `target/debug/dailies`. Before opening a pull request, run the checks CI runs: formatting, clippy with warnings as errors, and the tests.

```bash
scripts/check
```

`scripts/check clippy test` runs only the checks you name. CI also builds on Rust 1.96; that check runs only in CI. Some tests serve a page with PHP's built-in server, so they need `php` on your `PATH`.

## Try it

`dailies serve` is the host: it runs in the foreground until Ctrl-C, which also stops every session's processes. Every other command talks to it, so start it in its own terminal.

```bash
dailies serve
```

Session URLs are HTTPS, with certificates from a certificate authority Dailies creates the first time the host starts. In another terminal, make your system trust it, once: on macOS this adds it to your login keychain and asks for your password; elsewhere it prints the steps to do by hand. `dailies trust --remove` undoes it.

```bash
dailies trust
```

Then add a git repository as a project and create a worktree session on a new branch:

```bash
dailies project add ~/code/shop
dailies session create shop feat-x
dailies session list
```

The session gets its own branch, from the main checkout's current branch, in a worktree at `~/.dailies/worktrees/shop/feat-x`. Gitignored files the app needs come from the main checkout through the `[copy]` table of `.dailies.toml`: `files` are copied into the worktree (as a copy-on-write clone on APFS), and `link` entries become symlinks to the main checkout's path. Paths are relative to the repository's top folder and can't leave it. A path the main checkout doesn't have, or that the session's branch already has, is left out, with a warning in the `dailies serve` log.

```toml
[copy]
files = [".env"]
link = ["storage/app/public"]
```

Then each dependency pair of `[[install]]` gets its folder. When the worktree's lockfile is the main checkout's byte for byte and the main checkout has the folder, the folder is cloned from it, which on APFS is near-instant and uses no extra space; elsewhere it is copied. Otherwise the pair's command runs in the worktree, and its output goes to the `dailies serve` log; if it fails, setup fails and shows its last lines. A pair whose lockfile the worktree doesn't have, or whose folder the worktree already has (from its branch, or from `[copy]`), is left out with a warning. The commands run before the session has ports or a database, so they can't use placeholders. The `laravel` preset lists `composer install` for `vendor`, and `npm ci` (or pnpm or yarn, following the lockfile) for `node_modules`; listing `[[install]]` yourself replaces its pairs.

```toml
[[install]]
lockfile = "composer.lock"
dir = "vendor"
command = "composer install"
```

When `[database] mode` is set, the session then gets its session database, from the connection the worktree's copied env file names through `[database.connection] keys` (`DB_*` reads `DB_CONNECTION` and `DB_DATABASE`). SQLite is built so far; MySQL isn't yet. The database file is `DB_DATABASE`, a path relative to the repository's top folder or an absolute one inside the main checkout, or Laravel's `database/database.sqlite` when it names none. `clone` copies the main checkout's file to the same place in the worktree with SQLite's backup API, so a main app that is writing to it can't leave a torn copy; `empty` makes an empty file there; `shared` uses the main checkout's own file, with a warning in the log that migrations then change the main checkout's data. Dailies makes the session's file itself, so setup fails when the worktree already has something at its path, such as a `[copy] link` to the main checkout's file. With `clone` or `empty`, setup also fails when no `[env.set]` value uses `{{database}}`, since the env file would still name the main checkout's database. `{{database}}` is the database file's full path, and every process also gets it as `DAILIES_DATABASE`. Once the env file is rewritten, `[database] after` runs in the worktree against the session's file, its output going to the `dailies serve` log; it doesn't run with `shared`.

```toml
[database]
mode = "clone"                          # shared | clone | empty
after = "php artisan migrate --force"

[database.connection]
keys = "DB_*"
```

The session's env file, `.env` unless `[env] file` names another, is then rewritten with the values in `[env.set]`, so every command run in the worktree, by you or an agent, uses the session's URL and not the main checkout's. A key the file has gets its new value where it is, a missing one is added at the end, and every other line stays as it was; values with blanks, `#`, `$` or quotes are quoted. Values can use `{{url}}`, `{{domain}}` (the session host, without the port), `{{session}}`, `{{branch}}`, `{{ports.<name>}}`, `{{proxy_port}}`, `{{tls.cert}}`, `{{tls.key}}` and `{{database}}`; `{{database}}` has a value only when `[database] mode` is set, so without one a value that uses it fails setup. The main checkout's env file is never written: when `[copy] link` made the worktree's a symlink to it, a rewritten copy takes the symlink's place.

```toml
[env.set]
APP_URL = "{{url}}"
SESSION_DOMAIN = "{{domain}}"
```

For now its processes come from the `[processes]` table of the repository's `.dailies.toml`, where `{{ports.<name>}}` is the port Dailies gave that process. Each process also gets `DAILIES_URL`, `DAILIES_SESSION` and a `DAILIES_PORT_<NAME>` for every process of the session, such as `DAILIES_PORT_QUEUE_HIGH` for `queue-high`. The process that `[proxy] process` names, `web` unless it names another, is served at the session URL, such as `https://feat-x.shop.localhost:7443`:

```toml
[processes]
web = "php -S 127.0.0.1:{{ports.web}} -t public"
```

`dailies open shop/feat-x` opens it in your default browser, or in the command `$BROWSER` names when `dailies serve` runs with it set. Chrome resolves `*.localhost` by itself; macOS doesn't, so for curl pass the address and the CA:

```bash
curl --cacert ~/.dailies/ca/ca.crt --resolve feat-x.shop.localhost:7443:127.0.0.1 https://feat-x.shop.localhost:7443/
```

The app sees `X-Forwarded-Proto: https` and the original `Host`, port included. Plain HTTP on port 7080 redirects to the session URL. A process that serves TLS itself can use the session host's certificate and key through `{{tls.cert}}` and `{{tls.key}}`. `dailies serve --proxy-port` and `--http-port` change the two ports.

`.dailies.local.toml`, next to `.dailies.toml` in the main checkout and gitignored, holds your personal overrides. With `stack = "laravel"`, the Laravel stack preset supplies the defaults listed in the [requirements](docs/requirements/requirements.md#9-per-repository-config-dailiestoml); sessions of such projects need the `artisan dev` process source, which isn't built yet. `dailies config show shop` prints the effective config, with a comment after each value naming where it came from: the preset, `.dailies.toml` or `.dailies.local.toml`.

`dailies session cut shop/feat-x` stops the processes and removes the route with its certificate, the session's SQLite file, the worktree and the branch, without merging. It never deletes the main checkout's database: a session database path that leads out of the worktree by then is left alone. It removes only what Dailies created, and asks first unless you pass `--yes`.

Everything Dailies writes lives in `~/.dailies`; set `DAILIES_HOME` to use another folder.
