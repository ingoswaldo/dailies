# Laravel and Vite work under the HTTPS session URL through the preset, not the app

A session URL is HTTPS (`https://<session>.<project>.localhost:7443`), but Dailies' proxy reaches the app over plain HTTP, and Laravel trusts no proxy's `X-Forwarded-Proto` unless the app says so. So the laravel preset replaces two of the processes `artisan dev` lists, by name, and the app needs no changes:

- **`server`** runs PHP's built-in server the way `php artisan serve` does, through a router Dailies ships: `php -S 127.0.0.1:{{ports.server}} -t public '{{laravel.router}}'`. The router sets `$_SERVER['HTTPS'] = 'on'`, changes to `public/`, and returns what Laravel's own `vendor/laravel/framework/src/Illuminate/Foundation/resources/server.php` returns, since its `false` is what tells PHP to serve a static file itself. The host writes the router to `$DAILIES_HOME/laravel/router.php` when it starts.
- **`vite`** stays on plain HTTP on loopback, on the port Dailies gave it: `npm run dev -- --host 127.0.0.1 --port {{ports.vite}} --strictPort` (pnpm and yarn take the flags without `--`). Chrome treats `http://127.0.0.1` as a secure origin (Firefox does too, though the spike checked only Chrome), so the HTTPS page loads Vite's scripts and opens its hot-reload WebSocket with no mixed-content errors, and `laravel-vite-plugin`'s CORS already allows `*.localhost` origins. It runs only when the checkout has a `package.json`, as an app without one lists no `vite`.

The M0 spike (issue #13) checked this on vensure (Vue, MySQL on Sail) and techdepcrm (Filament, SQLite) in Chrome: links and redirects stay on `https://`, login keeps its CSRF token and `Secure` session cookie, a form POST redirects back logged in, static assets load with their content types, and editing CSS updates the page through hot reload.

Safari fails before it connects ("Safari can't find the server"), since macOS doesn't resolve `*.localhost` (ADR-0003). It waits for clean URLs in M1.

## Considered Options

- **Trusted proxies in the app** (`trustProxies(at: '127.0.0.1')`). The usual fix, and Dailies already sends `X-Forwarded-Proto: https`, but it changes every app's code.
- **`HTTPS=on` in the server's environment.** No file to ship, but PHP's built-in server never copies environment variables into `$_SERVER`, even with `variables_order=EGPCS`.
- **Vite through the proxy on a host of its own.** Vite would be HTTPS too, but it needs a second route and certificate per session, and its WebSocket proxied, for what Chrome already allows.
- **`laravel-vite-plugin`'s TLS variables** (`VITE_DEV_SERVER_KEY`/`CERT`). The plugin takes its host from `APP_URL` with the `:7443` port, and Node on macOS can't resolve `*.localhost`. Possible once clean URLs exist.
- **`VITE_PORT`.** The plugin reads it only under Sail, and then binds Vite to every address, against NF-7.

## Consequences

- An app whose `server` or `vite` is more than the standard command loses it in a session; `[processes]` in `.dailies.toml` or `.dailies.local.toml` brings it back.
- Each session's Vite has its own port, so sessions no longer race for 5173 (Sail also publishes 5173). A taken port fails Vite instead of moving it, and Dailies restarts it.
- The router depends on the path of Laravel's `server.php` in the framework, where it has been since it left the app skeleton in Laravel 9.
- This narrows ADR-0006's fallback for a Laravel without `artisan dev`: it now holds only `queue`, as `server` and `vite` come from the preset's `[processes]` entries either way.
