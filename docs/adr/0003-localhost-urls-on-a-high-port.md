# Session URLs use `.localhost` on a high port first

Session URLs are `https://<session>.<project>.localhost:<port>`, served by Dailies' proxy on a high loopback port, which needs no admin rights. Chrome and Firefox resolve `*.localhost` by themselves. macOS does not: on macOS 15, `getaddrinfo("x.y.localhost")` fails, so Safari and server-side calls to the app's own URL break, and binding `127.0.0.1:443` without root is refused. M1 adds an opt-in, one-time admin setup for clean URLs: port 443, plus a resolver so the system resolves `*.localhost`. One domain rule builds every URL, so switching modes is a setting.

## Considered Options

- **`.test`** (Valet/Herd convention). Rejected: Valet and Herd already claim `.test` through `/etc/resolver/test` and their own web server on 443, so Dailies would collide with tools its users already run.
- **Bind `0.0.0.0:443`**, which macOS allows without root. Rejected: it exposes the proxy to the local network, against NF-7.

## Later changes

- [ADR-0014](0014-clean-urls-from-a-launchd-socket-and-the-system-resolver.md) finds that clean URLs need no admin setup for port 443, which a LaunchAgent gets from launchd, and none on macOS 26 for `*.localhost`, which the system resolves itself. Only macOS 14 and 15 need one admin prompt, for `/etc/resolver/localhost`.
