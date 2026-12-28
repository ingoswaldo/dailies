# The `dailies` command line

The `dailies` command line drives the same core as the macOS app: projects, sessions, their environments, logs and pull requests. The app is the host while it runs, and `dailies` commands talk to it; without the app, `dailies serve` is the host. Terms in this guide are defined in the [glossary](../GLOSSARY.md).

## Build

Install Rust 1.96 or later with [rustup](https://rustup.rs), then build from the repository's top folder:

```bash
cargo build
cargo run -p dailies-cli -- --version
```

The binary is `target/debug/dailies`; put it on your `PATH`, or run it from there.

## Try it

`dailies serve` is the host: it runs in the foreground until Ctrl-C, which also stops every session's processes. The next `dailies serve` starts again every session that was running, with the same ports and URLs. Every other command talks to it, so start it in its own terminal.

```bash
dailies serve
```

Session URLs are HTTPS, with certificates from a certificate authority Dailies creates the first time the host starts. In another terminal, make your browsers trust it, once: on macOS this adds it to your login keychain and asks for your password. On Linux it adds it to your NSS databases, the shared one Chrome and Chromium read and each Firefox profile's, without `sudo`; it needs `certutil` from the NSS tools (`libnss3-tools` on Ubuntu), and prints the command that would trust it system-wide too. `dailies trust --remove` undoes it. The certificate authority can vouch only for `localhost` names. One made before Dailies 1.1.1 can vouch for any site: `dailies trust` says so, and how to replace it.

```bash
dailies trust
```

Then add a git repository as a project and create a worktree session on a new branch:

```bash
dailies project add ~/code/shop
dailies session create shop feat-x
dailies session list
```

`dailies project remove shop` takes the project out of Dailies again, leaving its folder, `.dailies.toml` included, exactly as it is; it refuses while the project has any session, so keep, cut or end them first. In the app, it is the ✕ that shows in the top right corner of the project's card on Home while the pointer is over it, Remove Project… in the project's context menu in the sidebar, or File › Remove Project.

`session create` and `session list` show the session's status: `creating` while setup runs, `failed` when it failed, `running` once its processes started, `crashing` when one of them crashed and hasn't run for 10 seconds since, or was given up on, `no processes` when its config names none, so the session has nothing to serve, `stopped` when its environment isn't up, because you stopped it or the host hasn't restored it yet, and `broken` when it can't start, because its worktree was deleted by hand or a cut couldn't remove all of it; `session list` shows why under it, and cutting the session removes what is left. For a `crashing` session, it shows each process that crashed, how it ended and the last line it wrote. `session create` and `session start` watch the processes for two seconds before they report, and warn about any that crashed in that time; the session is still created or started.

The session gets its own branch, from the main checkout's current branch, in a worktree at `~/.dailies/worktrees/shop/feat-x`. `--base <branch>` starts it from another local branch (by default, `base_branch` in `.dailies.toml`, else the main checkout's branch), and `--database shared|clone|empty` picks the session's database mode in place of `[database] mode`. When the branch it starts from has its own `.dailies.toml`, different from the main checkout's, creating is refused until you have read it and add `--accept-config`, as its commands run as you. The branch can also exist already, such as a teammate's: a local branch is checked out as it is, and Cut keeps it, as Dailies didn't create it; a branch only one remote has gets a local branch tracking it, which Cut removes (the remote one stays). Dailies never fetches, so run `git fetch` first. Gitignored files the app needs come from the main checkout through the `[copy]` table of `.dailies.toml`: `files` are copied into the worktree (as a copy-on-write clone on APFS), and `link` entries become symlinks to the main checkout's path. Paths are relative to the repository's top folder and can't leave it. A path the main checkout doesn't have, or that the session's branch already has, is left out, with a warning in the `dailies serve` log. The `laravel` preset copies `.env`; the `[copy]` lists of the preset, `.dailies.toml` and `.dailies.local.toml` add up, each path once, and a path any of them links is linked rather than copied.

```toml
[copy]
files = [".env"]
link = ["storage/app/public"]
```

Then each dependency pair of `[[install]]` gets its folder. When the worktree's lockfile is the main checkout's byte for byte and the main checkout has the folder, the folder is cloned from it, which on APFS is near-instant and uses no extra space; elsewhere it is copied. A cloned folder then gets the pair's `after_clone` command, when it has one, for what the install would have done besides filling the folder. Otherwise the pair's command runs in the worktree, and its output goes to the `dailies serve` log; if it fails, setup fails and shows its last lines. The same goes for `after_clone`. A pair whose lockfile the worktree doesn't have, or whose folder the worktree already has (from its branch, or from `[copy]`), is left out with a warning. The commands run before the session has ports or a database, so they can't use placeholders. The `laravel` preset lists `composer install` for `vendor`, with `composer run-script post-autoload-dump` after a clone so scripts such as Filament's asset publishing still run, and `npm ci` (or pnpm or yarn, following the lockfile) for `node_modules`; listing `[[install]]` yourself replaces its pairs.

```toml
[[install]]
lockfile = "composer.lock"
dir = "vendor"
command = "composer install"
after_clone = "composer run-script post-autoload-dump"   # optional; runs only when vendor was cloned
```

When `[database] mode` is set, the session then gets its session database, from the connection the worktree's copied env file names through `[database.connection] keys` (`DB_*` reads `DB_CONNECTION`, then `DB_DATABASE` and, for MySQL, `DB_HOST`, `DB_PORT`, `DB_USERNAME` and `DB_PASSWORD`). The connection can be SQLite or MySQL. With `clone` or `empty`, setup fails when no `[env.set]` value uses `{{database}}`, since the env file would still name the main checkout's database. The `laravel` preset sets `clone`. Without a mode the session gets no database, so setup fails before copying anything, and the New session dialog won't create one, when an `[env.set]` value uses `{{database}}` or `{{database_url}}`. `shared` uses the main checkout's own database, with a warning in the log that migrations then change the main checkout's data. Every process gets `{{database}}` as `DAILIES_DATABASE`. Once the env file is rewritten, `[database] after` runs in the worktree against the session database, its output going to the `dailies serve` log; it doesn't run with `shared`.

With SQLite, the database file is `DB_DATABASE`, a path relative to the repository's top folder or an absolute one inside the main checkout, or Laravel's `database/database.sqlite` when it names none. `clone` copies the main checkout's file to the same place in the worktree with SQLite's backup API, so a main app that is writing to it can't leave a torn copy; `empty` makes an empty file there. Dailies makes the session's file itself, so setup fails when the worktree already has something at its path, such as a `[copy] link` to the main checkout's file. `{{database}}` is the file's full path.

With MySQL, the session database is `<project>_<slug>`, each `-` as `_`, on the main checkout's own server, one of the project's shared services. When `DB_HOST` is a Sail container (`mysql` or `mariadb`), which only other containers reach by name, Dailies uses `127.0.0.1` and `FORWARD_DB_PORT` (3306 when unset) instead, and sets `DB_HOST` and `DB_PORT` to them in the session's env file. Sail's app user can't create databases, so Dailies logs in as `[database.admin] user`, with the password the env file gives `password_env`: the `laravel` preset's is `root` with `DB_PASSWORD`, as Sail sets them up, and with no admin user it uses the app's own login. It creates the database with the main database's character set and collation and gives the app user (`DB_USERNAME`) every privilege on it. `clone` then copies the main database on the server with SQL: each table as `SHOW CREATE TABLE` defines it, so its indexes, foreign keys and auto-increment counter come along, then its rows, then the views, triggers and routines. So no MySQL client tools are needed, and no row leaves the server. If the server doesn't answer, setup stops and says the project's shared services aren't running; Dailies never starts them. Setup also stops, leaving it alone, when the server already has a database by the session's name. `{{database}}` is the database's name. A server that isn't on this computer must offer TLS with a certificate Dailies can verify, as the admin login goes to it: from a public authority, or from the one whose certificate `MYSQL_ATTR_SSL_CA` names in the env file, as for Laravel.

```toml
[database]
mode = "clone"                          # shared | clone | empty
after = "php artisan migrate --force"

[database.connection]
keys = "DB_*"

[database.admin]                        # usually in .dailies.local.toml
user = "root"
password_env = "DB_PASSWORD"
```

The session's env file, `.env` unless `[env] file` names another, is then rewritten with the values in `[env.set]`, so every command run in the worktree, by you or an agent, uses the session's URL and not the main checkout's. A key the file has gets its new value where it is, a missing one is added at the end, and every other line stays as it was; values with blanks, `#`, `$` or quotes are quoted. Values can use `{{url}}`, `{{domain}}` (the session host, without the port), `{{session}}`, `{{branch}}`, `{{ports.<name>}}`, `{{proxy_port}}`, `{{tls.cert}}`, `{{tls.key}}` and `{{database}}`; `{{database}}` has a value only when `[database] mode` is set, so without one a value that uses it fails setup. The main checkout's env file is never written: when `[copy] link` made the worktree's a symlink to it, a rewritten copy takes the symlink's place.

```toml
[env.set]
APP_URL = "{{url}}"
SESSION_DOMAIN = "{{domain}}"
```

Then the `[hooks]` run in the worktree, each list in its order: `after_create` once, after the env file is rewritten and `[database] after` has run, and `before_start` every time the environment starts, before its processes. Each hook gets the session's `DAILIES_*` variables and the same placeholders as a process command, and its output goes to the `dailies serve` log. A failing hook fails setup with its command and last lines of output, and no later hook or process runs. `before_delete` runs when the session is cut (see below). Don't run `php artisan key:generate` in a hook when the database is cloned: a new `APP_KEY` makes the clone's encrypted columns and stored sessions unreadable.

```toml
[hooks]
after_create = ["php artisan storage:link"]
before_delete = ["php artisan queue:clear"]
```

Its processes come from the `[processes]` table of the repository's `.dailies.toml`, where `{{ports.<name>}}` is the port Dailies gave that process, and from the process source `[processes] from` names, if any. With `from = "artisan-dev"`, as the `laravel` preset sets, Dailies runs `php artisan dev:list --json` in the worktree once its env file names the session (values that need ports or the certificate are filled in right after), and runs each process it lists, so an app that leaves out `server` under Valet gets it back in a session. A Laravel without `artisan dev` (before 13) gets the preset's `queue` (`php artisan queue:listen --tries=1`) instead. If `dev:list` fails for another reason, setup fails with its output. `[processes]` entries add to these or replace them by name, and the `laravel` preset has two, so the app works under the HTTPS session URL without changes: `server` runs PHP's built-in server the way `php artisan serve` does, through Dailies' router (`{{laravel.router}}`), which tells Laravel the request came over HTTPS; and, when the checkout has a `package.json`, `vite` runs `npm run dev -- --host 127.0.0.1 --port {{ports.vite}} --strictPort` (or the pnpm or yarn equivalent), so each session's Vite has its own port, on plain HTTP at `127.0.0.1`, which Chrome lets an HTTPS page load scripts and hot updates from. Each process gets its port as `PORT`, and the one the session URL routes to also as `SERVER_PORT`. Each process also gets `DAILIES_URL`, `DAILIES_SESSION` and a `DAILIES_PORT_<NAME>` for every process of the session, such as `DAILIES_PORT_QUEUE_HIGH` for `queue-high`. The process that `[proxy] process` names (`server` in the `laravel` preset, otherwise `web`) is served at the session URL, such as `https://feat-x.shop.localhost:7443`:

```toml
[processes]
web = "php -S 127.0.0.1:{{ports.web}} -t public"
```

A process that exits without Dailies asking it to starts again on its own port after a quarter of a second, then twice as long after each crash in a row, up to 30 seconds; one that ran for 10 seconds before crashing starts again after the shortest wait. A process whose command wasn't found (`sh` exits with 127, as when `npm` isn't on the `PATH` that `dailies serve` runs with) isn't started again, as that can't help: it stays down until you restart it, and its logs say so. `dailies session restart shop/feat-x [process]` restarts one process, or all of them. `dailies session stop shop/feat-x` stops its processes and takes its URL off the proxy, keeping its worktree, branch, session database, ports and URL; it stays stopped when `dailies serve` starts again. `dailies session start shop/feat-x` runs its `before_start` hooks, then its processes on the same ports, with the config its worktree has now. `dailies logs shop/feat-x [process] [--follow]` prints the last 2,000 lines of each process, each after its process's name unless you name one; Dailies' own notes (a crash, a restart, a stop) start with `[dailies]`, and `--follow` keeps printing new lines until Ctrl-C.

`dailies open shop/feat-x` opens it in the browser `dailies settings browser` chose, or else in the command `$BROWSER` names when `dailies serve` runs with it set, or else in your default browser (`xdg-open` on Linux). `dailies open shop` opens the project's main checkout URL, set with `dailies project url shop <url>`, without checking that anything serves it, as your own setup does; a single session has no session URL, so opening it opens that one too. Chrome resolves `*.localhost` by itself; macOS doesn't, so for curl pass the address and the CA:

```bash
curl --cacert ~/.dailies/ca/ca.crt --resolve feat-x.shop.localhost:7443:127.0.0.1 https://feat-x.shop.localhost:7443/
```

The app sees `X-Forwarded-Proto: https` and the original `Host`, port included. Plain HTTP on port 7080 redirects to the session URL. A process that serves TLS itself can use the session host's certificate and key through `{{tls.cert}}` and `{{tls.key}}`. `dailies settings port <port>` changes the session URL port from the next time the host starts; `dailies serve --proxy-port` overrides it for one run, and `--http-port` changes the redirect's port.

Clean URLs drop the port (`https://feat-x.shop.localhost`) and make macOS itself resolve `*.localhost`, so Safari, Node and PHP reach session URLs too. They are set up in the app, in Settings › Domains & HTTPS: Dailies registers a background item that holds port 443 on loopback, and on macOS 14 and 15 asks once for an admin password to write `/etc/resolver/localhost`, which points `*.localhost` lookups at Dailies. Turning them off there undoes both. While another program, such as Valet's nginx, holds port 443, Dailies leaves it alone: names still resolve, and URLs keep their port. A session picks up the new URL in its env file the next time it, or one of its processes, starts. `dailies settings resolver-port <port>` changes the UDP port Dailies answers those lookups on (7053), while clean URLs are off. If you delete the app with clean URLs on, remove the resolver file by hand, or `*.localhost` lookups take 30 seconds to fail on macOS 14 and 15:

```bash
sudo rm /etc/resolver/localhost && sudo dscacheutil -flushcache && sudo killall -HUP mDNSResponder
```

`.dailies.local.toml`, next to `.dailies.toml` in the main checkout and gitignored, holds your personal overrides. With `stack = "laravel"`, the Laravel stack preset supplies the defaults listed in the [requirements](requirements/requirements.md#9-per-repository-config-dailiestoml). `dailies config show shop` prints the effective config, with a comment after each value naming where it came from: the preset, `.dailies.toml` or `.dailies.local.toml`. A session reads `.dailies.toml` from its worktree, so the file must be committed to the base branch: setup fails when the main checkout has one the worktree doesn't, and `config show` notes a `.dailies.toml` that isn't committed. A single session works in the main checkout, so it reads the file either way.

`dailies session cut shop/feat-x` runs the `before_delete` hooks while everything is still there, then stops the processes and removes the route with its certificate, the session database (its SQLite file, or its MySQL database, dropped), the worktree and the branch, without merging. It never deletes the main checkout's database: a session database path that leads out of the worktree by then is left alone, and a MySQL database whose name is the one the main checkout's env file names is never dropped, whatever the record says. Dropping a MySQL database uses the admin login of the main checkout's config and env file. It removes only what Dailies created, and asks first unless you pass `--yes`, listing exactly what will be lost: the session URL, the session database's engine and name, the worktree with every file whose changes aren't committed (ignored files, such as `.env`, aren't listed), and the branch with the subject of every commit that neither its base branch nor any remote branch has, as the last fetch left them. A branch you pushed (`dailies push shop/feat-x`) stays on the remote, with its pull request if it has one: the cut says so, and never deletes a remote branch. When a `before_delete` hook fails, nothing is removed yet: the cut shows the hook's command and output and asks whether to go on without the hooks, which `--yes` also answers yes to. What git can't read, as in a worktree whose `.git` file is gone, is listed as unknown, with why, and the cut still asks. When something can't be removed, the cut says why and still removes the rest; the session then stays, stopped, holding only what is left, and cutting it again retries that.

A project whose `.dailies.toml` sets `landing = "pull-request"` lands its sessions through pull requests on the code host instead of merging them on Keep. Dailies asks the host of the branch's remote through `gh` (GitHub) or `glab` (GitLab), whichever is logged in to it (`gh auth status --hostname <host>`), self-hosted included; without either, it only pushes. `dailies pr shop/feat-x` shows the branch's pull request, whoever opened it, or how to create one; `--create`, `--title`, `--body` and `--draft` create it against the session's base branch, pushing the branch first when it needs to, and refuse when the remote has no such branch as of the last fetch. The app shows it in the session's header (`#123 · open`), with Create pull request… and a refresh button, and marks a session whose pull request is merged in the sidebar. Dailies reads it when you open the session, after creating it, and when you refresh; it never polls. Keep then merges nothing: it goes ahead once the pull request is merged, and refuses while the session has uncommitted or unpushed work. When `gh` and `glab` can't say, `dailies session keep --merged` confirms the branch was merged. The remote branch is never removed.

Everything Dailies writes lives in `~/.dailies`; set `DAILIES_HOME` to use another folder.
