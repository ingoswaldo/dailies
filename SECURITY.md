# Security Policy

## Supported versions

Only the latest release gets security fixes; a fix ships in a new release, not as a patch to an older one.

## Reporting a vulnerability

Please don't open a public issue, discussion or pull request for a vulnerability.

Report it privately through GitHub: on the repository's [Security tab](https://github.com/ingoswaldo/dailies/security), choose **Report a vulnerability**. Include what an attacker can do, the steps to reproduce it, and the Dailies version and the macOS version or Linux distribution you found it on.

You can expect an acknowledgement within 7 days and an assessment within 14. Once a fix is released, the advisory is published, crediting you unless you'd rather stay anonymous.

## Scope

Dailies runs on your machine with your user's rights, and some of what it sets up reaches beyond a single app. These areas are in scope:

- **The local certificate authority**: its private key in `~/.dailies/ca`, the session certificates it signs, and trusting it in your login keychain or, on Linux, your browsers' NSS databases (`dailies trust` or Install certificate in Settings).
- **Clean URLs**: the background item that holds port 443 on loopback, and the `/etc/resolver/localhost` file it writes with your admin password.
- **The host's local endpoints**: the HTTPS proxy, the control endpoint the `dailies` command line talks to, and the DNS answers for `*.localhost`. Anything that lets another user or a web page reach or drive them is in scope.
- **Session database credentials**: the admin login Dailies uses to create, clone and drop session databases.
- **Running a repository's config**: the commands in `.dailies.toml` (processes, hooks, installs) and the files Dailies copies, links, rewrites or deletes. Dailies must never touch the main checkout's files or database beyond what its config says, and never anything outside it.

Out of scope:

- Vulnerabilities in the coding agents, stacks, package managers and services Dailies runs, which should go to their own projects.
- Commands a repository's `.dailies.toml` runs as written. Adding a project means trusting its config, just as running its dev server does.
