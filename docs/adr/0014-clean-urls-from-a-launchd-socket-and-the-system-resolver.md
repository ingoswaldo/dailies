# Clean URLs take port 443 from a launchd socket and need a resolver file only before macOS 26

Clean URLs (EN-6) need two things on macOS: a listener on `127.0.0.1:443`, and a system resolver that answers `*.localhost`. ADR-0003 assumed both needed a one-time admin setup. Research for #33 ([findings](../research/clean-urls-on-macos.md)) showed that neither one, as a rule, does:

- **Port 443**: an unprivileged `bind(127.0.0.1:443)` is still refused on macOS 15, as ADR-0003 says. But a user LaunchAgent whose `Sockets` key names that address gets the socket: launchd binds it, as root, and hands it over. So the port needs no admin rights, which undermines ADR-0003's premise for the port.
- **Resolution**: macOS 26's mDNSResponder (2881 and later) answers every subdomain of `localhost` from `/etc/hosts`, following RFC 6761, and never asks a DNS server. On macOS 14 and 15 there is no such rule, so `*.localhost` goes to unicast DNS and fails.

So clean URLs are an app LaunchAgent, registered with `SMAppService.agent`, that holds `127.0.0.1:443` and `::1:443` and forwards to the proxy. On macOS 14 and 15 only, one admin prompt writes `/etc/resolver/localhost`, pointing at a small DNS server the host runs on a high loopback port (`proxy/resolver`, A `127.0.0.1` only). There is no privileged helper. Clean URLs stay one setting, and one domain rule still builds every URL. But resolution and the port succeed or fail separately: while another tool holds port 443, URLs keep `:7443` and resolution still works.

The privileged checks confirmed on macOS 15.8.3 that `/etc/resolver/localhost` works, and that Safari, Node, PHP and Python then reach the session URL through the agent. Still unverified: registering through `SMAppService` (a signed build, #34), and resolution on macOS 26 by experiment.

## Considered Options

- **A root helper registered with `SMAppService.daemon`, binding 443 and writing the resolver file.** This is what `architecture.md` assumed. It needs admin approval in Login Items, a team-signed build, and a resident root process. It gains nothing, because launchd already binds the port for an agent, and the resolver file is written once.
- **A `pf` `rdr` rule from `127.0.0.1:443` to the proxy's port.** pf is off by default and loses runtime anchors at every boot, so it needs a root daemon too. VPNs and firewalls that reload or disable pf can drop it. Worst, `rdr` takes port 443 from whoever already listens there, so a running Valet or Herd would silently lose its `.test` HTTPS.
- **`/etc/hosts` lines per session**, instead of a resolver file. No wildcards, so a root helper would rewrite a file users also edit, on every session create and cut.
- **A supplemental resolver in the SCDynamicStore**, the way VPN clients do it. Not persistent, so it needs root at every boot.
- **Requiring macOS 26 for clean URLs.** No admin step at all, but it leaves Safari, Node and PHP broken on 14 and 15, which the app supports.

## Consequences

- On macOS 26 and later, clean URLs need no admin rights. The user sees only the "Background Items Added" notification. On 14 and 15 they also see one admin password prompt, and another to turn clean URLs off.
- Port 443 is shared with tools like Valet and Herd, whose nginx listens on `127.0.0.1:443`. Whoever binds first wins, and launchd reports nothing when the agent loses. The agent loads at every login, so it can also win over a Valet started later, which then fails to start. So Dailies:
  - checks the port, and Valet's and Herd's config, before taking it;
  - probes again after registering and on each host start;
  - says in Settings that port 443 is its own while clean URLs are on.
- Port 80 (the plain-HTTP redirect) would cost one more socket in the same agent, but Valet's nginx always holds `127.0.0.1:80`. Not decided here.
- The proxy also listens on `::1`, since macOS 26 answers `*.localhost` with `::1` as well as `127.0.0.1`. This changes today's IPv4-only bind of `127.0.0.1`, but NF-7 asks only for loopback, and `::1` is loopback.
- The agent's plist is static inside the signed bundle. So the agent either reads the proxy's port at run time, or receives connections in a way that needs no port.
- An agent registered through `SMAppService` needs the app signed with its team ID, which ties testing to #35.
- `dailies serve` without the app can't register the agent. Clean URLs are an app feature.
- On macOS 14 and 15, while the resolver file is installed and the host isn't running, a `*.localhost` lookup through the system takes 30 seconds to fail. Chrome and Firefox aren't affected. #34 tries `resolver(5)`'s `timeout` option.
- If the app is deleted with clean URLs on, `/etc/resolver/localhost` stays on macOS 14 and 15, with those 30-second failures. The docs give the removal command.
