# Clean URLs on macOS: findings

Research for [#33](https://github.com/ingoswaldo/dailies/issues/33), which [#34](https://github.com/ingoswaldo/dailies/issues/34) builds from. The question: how can a session URL drop its port (port 443) and resolve on macOS for Safari, Node and PHP, behind at most one admin approval, and how can that be undone cleanly? The decision is recorded in [ADR-0014](../adr/0014-clean-urls-from-a-launchd-socket-and-the-system-resolver.md).

Each claim carries its source:

- **[experiment]**: run on the maintainer's Mac, macOS 15.8.3 (24H241), mDNSResponder-2600.140.3.705.1, with the command and output shown.
- **[source]**: read in Apple's open-source mDNSResponder ([apple-oss-distributions/mDNSResponder](https://github.com/apple-oss-distributions/mDNSResponder)). The `macos-*` tags of [apple-oss-distributions/distribution-macOS](https://github.com/apple-oss-distributions/distribution-macOS) say which version each macOS ships.
- **[docs]**: a man page on macOS 15 or a primary source, linked.
- **[script]**: checked by [`privileged-checks.sh`](clean-urls-on-macos/privileged-checks.sh), which needs root, on the same Mac on 2026-11-19 (see [The privileged checks](#the-privileged-checks), and its full [output](clean-urls-on-macos/privileged-checks-output.txt)).
- **[unverified]**: waits for a signed app build in #34/#35, a Mac on macOS 26, or a check nobody has run.

## Summary

1. **Port 443 needs no admin rights.** A user LaunchAgent whose `Sockets` key names `127.0.0.1:443` gets the socket: launchd binds it, as root, and hands it to the agent. A direct unprivileged `bind(127.0.0.1:443)` is still refused, as ADR-0003 says, but launchd gets around that. **[experiment]** This undermines ADR-0003's premise that port 443 needs a one-time admin setup.
2. **macOS 26 resolves `*.localhost` by itself.** mDNSResponder-2881 (macOS 26.0 onward) rewrites every subdomain of `localhost` to `localhost` and answers it from `/etc/hosts` (`127.0.0.1` and `::1`), and never sends it to a DNS server. **[source]** On macOS 26 nothing needs installing, and `/etc/resolver/localhost` would be ignored.
3. **macOS 14 and 15 have no such rule.** mDNSResponder-2600 (macOS 15) and earlier send `*.localhost` to unicast DNS like any name **[source]**, so today the lookup fails **[experiment]**. An `/etc/resolver/localhost` file pointing at a DNS server run by Dailies fixes it there: Safari, Node, PHP and Python all reach the session URL. **[script]** The file is the only step that needs admin rights. While nothing answers on its port, though, a `*.localhost` lookup takes 30 seconds to fail. **[script]**
4. **Port 443 has to be shared with Valet and Herd.** Whoever binds `127.0.0.1:443` first wins. launchd reports no error when the agent loses, and the agent's socket stays dead even after the other server stops. **[experiment]**

## 1. Port 443 on loopback

### An unprivileged bind is refused, except on the wildcard address **[experiment]**

```console
$ python3 -c '…bind each address, port 443 and 80…'
bind 127.0.0.1:443 -> [Errno 13] Permission denied
bind 127.0.0.1:80 -> [Errno 13] Permission denied
bind 0.0.0.0:443 -> OK
bind 0.0.0.0:80 -> OK
bind ::1:443 -> [Errno 13] Permission denied
bind ::1:80 -> [Errno 13] Permission denied
```

ADR-0003's claim holds on macOS 15.8.3. `0.0.0.0` stays rejected (NF-7).

### Option A: a LaunchAgent with launchd sockets (no root) **[experiment]**

`launchd.plist(5)`'s `Sockets` key makes launchd create the socket and hold it "on behalf of" the job until it runs; the job checks in with `launch_activate_socket(3)` to get the descriptors. **[docs]** launchd binds as root, even for a job in the user's GUI domain. Test, with [`socket_relay.py`](clean-urls-on-macos/socket_relay.py), which relays each connection to `127.0.0.1:<port>`:

```console
$ cat dev.dailies.research.agent443.plist   # abridged
  <key>Sockets</key><dict><key>Listener</key><dict>
    <key>SockNodeName</key><string>127.0.0.1</string>
    <key>SockServiceName</key><string>443</string>
    <key>SockFamily</key><string>IPv4</string>
  </dict></dict>
$ launchctl bootstrap gui/$(id -u) dev.dailies.research.agent443.plist; echo "bootstrap exit $?"
bootstrap exit 0
$ netstat -an -p tcp | grep LISTEN | grep '\.443 '
tcp4       0      0  127.0.0.1.443          *.*                    LISTEN
$ curl -sS http://127.0.0.1:443/        # a backend on 127.0.0.1:17080 answers "ok"
ok
$ launchctl bootout gui/$(id -u)/dev.dailies.research.agent443; netstat … | grep '\.443 ' || echo "443 free again"
443 free again
```

The same works for `::1` **[experiment]**:

```console
$ sed -e 's/127.0.0.1/::1/' -e 's/IPv4/IPv6/' … > v6.plist; launchctl bootstrap gui/$UID v6.plist; echo "v6 bootstrap $?"
v6 bootstrap 0
$ netstat -an -p tcp | grep LISTEN | grep '\.443 '
tcp6       0      0  ::1.443                *.*                    LISTEN
```

It also works for one agent holding both ports, with `Listener` as an array of two socket dictionaries (443 and 80) **[experiment]**. Every client reaches the backend through it by address; by name, only the clients that resolve `*.localhost` themselves do:

```console
$ launchctl bootstrap gui/$UID agent.plist && echo bootstrapped
bootstrapped
$ netstat -an -p tcp | awk '$NF=="LISTEN"{print $4}' | grep -E '127\.0\.0\.1\.(80|443)$'
127.0.0.1.443
127.0.0.1.80
$ for c in curl python node-fetch node-http php-stream php-curl; do …; done
curl :443 -> dailies-backend | :80 -> dailies-backend | name -> dailies-backend
python :443 -> dailies-backend | :80 -> dailies-backend | name -> ERR <urlopen error [Errno 8] nodename nor servname provided, or not known>
node-fetch :443 -> dailies-backend | :80 -> dailies-backend | name -> ERR ENOTFOUND
node-http :443 -> dailies-backend | :80 -> dailies-backend | name -> ERR ENOTFOUND
php-stream :443 -> dailies-backend | :80 -> dailies-backend | name -> ERR file_get_contents(…): Failed to open stream: php_network_getaddresses: getaddrinfo for feature-x.shop.localhost failed: …
php-curl :443 -> dailies-backend | :80 -> dailies-backend | name -> dailies-backend
$ cat agent.log
relay ('127.0.0.1', 80) -> 127.0.0.1:17080
relay ('127.0.0.1', 443) -> 127.0.0.1:17080
```

(`:443` is `http://127.0.0.1:443/`, `:80` is `http://127.0.0.1/`, and `name` is `http://feature-x.shop.localhost:443/`.)

[puma-dev](https://github.com/puma/puma-dev/blob/master/dev/setup_darwin.go) installs the same kind of LaunchAgent, with `Sockets` on `0.0.0.0`, and refuses to install it as root. **[docs]**

- **Same-Mac connections**: work. Nothing is rewritten; the agent really listens on `127.0.0.1:443`.
- **Reboot and macOS updates**: an agent registered with `SMAppService.agent(plistName:)` is loaded at every login, from the app bundle, so it doesn't depend on files macOS updates replace. **[docs]** ([SMAppService](https://developer.apple.com/documentation/servicemanagement/smappservice)) Not tested across a reboot: **[unverified]**.
- **Other `pf` users**: none involved.
- **A user-chosen proxy port**: the plist ships inside the signed bundle, so its `ProgramArguments` can't carry the port. The relay has to read it at run time (Dailies' settings, or a file the host writes), or receive connections in a way that needs no port (see [What #34 needs](#what-34-needs)).
- **Conflicts are silent** (see [Coexistence](#4-coexistence)).
- **Port 80** costs one more entry in the same `Sockets` array: no extra approval, no extra process. But Valet's nginx always holds `127.0.0.1:80` when it runs (see [Coexistence](#4-coexistence)), so port 80 collides more often than 443.

### Option B: a `pf` `rdr` rule

macOS loads `/etc/pf.conf` at boot (`com.apple.pfctl` runs `pfctl -f /etc/pf.conf`), but pf stays **disabled**. The stock `pf.conf` has `rdr-anchor "com.apple/*"`, so a rule can be loaded into a sub-anchor without editing `pf.conf`, and enabled with a counted reference (`pfctl -E`, released with `pfctl -X <token>`). **[experiment]** (`cat /etc/pf.conf`, `plutil -p /System/Library/LaunchDaemons/com.apple.pfctl.plist`) **[docs]** (`pfctl(8)`)

```
rdr pass on lo0 inet proto tcp from any to 127.0.0.1 port 443 -> 127.0.0.1 port 7443
```

- **Same-Mac connections**: work. A loopback packet passes `lo0` outbound, then inbound, and `rdr` acts on the inbound pass. **[script]**: `PASS  curl http://127.0.0.1:443/ -> dailies-backend` with `rdr pass on lo0 inet proto tcp from any to 127.0.0.1 port 443 -> 127.0.0.1 port 17080` loaded.
- **Reboot**: pf rules and enable references live in the kernel, and at boot `com.apple.pfctl` only reloads `/etc/pf.conf`, without enabling pf (see the plist above). So a runtime anchor and its reference are gone after every boot, and a root LaunchDaemon must load them again. That means an `SMAppService.daemon` (admin approval, signed helper) just for this. **[experiment]** for the plist; the loss at boot is **[unverified]**.
- **macOS updates**: nothing to rewrite if the rule lives in a `com.apple/` sub-anchor loaded at run time. Editing `/etc/pf.conf` instead would risk being undone by an update. **[unverified]**
- **Other `pf` users**: VPN clients and firewalls that run `pfctl -f` with their own main ruleset, or `pfctl -d`, could drop the anchor reference or disable pf under Dailies. Each tool behaves differently, and the script doesn't check any, since pf is rejected on the points below anyway. **[unverified]**
- **A user-chosen proxy port**: reload the anchor with the new port (root again). **[script]**: after reloading with 17081, `curl http://127.0.0.1:443/ -> dailies-backend-2`.
- **It takes 443 from whoever is listening there.** `rdr` rewrites the destination before any socket sees the packet, so with Valet's nginx on `127.0.0.1:443`, `*.test` HTTPS silently starts hitting Dailies, with no bind error anywhere. **[script]**, with a root server bound to `127.0.0.1:443`:

  ```
  INFO  with the rule loaded, 127.0.0.1:443 answers: dailies-backend-2
  INFO  with the rule flushed, 127.0.0.1:443 answers: other-tool-on-443
  ```
- It doesn't cover `::1` unless an `inet6` rule is added too.

**Conclusion**: Option A. It needs no root, survives reboots by design, touches no global state, and fails visibly to a probe rather than silently stealing traffic.

## 2. Resolving `*.localhost`

### Today it fails for the system resolver **[experiment]**

```console
$ python3 -c 'socket.getaddrinfo(…)'
localhost -> ['127.0.0.1', '::1']
a.b.localhost -> [Errno 8] nodename nor servname provided, or not known
$ dscacheutil -q host -a name a.b.localhost    # prints nothing
$ scutil --dns    # no resolver for "localhost"; the only scoped one is Valet's:
resolver #8
  domain   : test
  nameserver[0] : 127.0.0.1
```

### What mDNSResponder does with `localhost` **[source]**

[RFC 6761 §6.3](https://www.rfc-editor.org/rfc/rfc6761#section-6.3) says resolver APIs "SHOULD recognize localhost names as special and SHOULD always return the IP loopback address", and "SHOULD NOT send queries for localhost names" to DNS servers.

mDNSResponder-2881.0.25 (tag `macos-260`) adds exactly that, in `mDNSCore/mDNS.c`:

```c
// mDNS_StartQuery_internal
    // If subdomain of localhost, rewrite qname as localhost
    if (IsSubdomain(&question->qname, &localhostdomain))
    {
        AssignDomainName(&question->qname, &localhostdomain);
    }

// AnswerNewQuestion
    // If a localhost question was not answered with a LO record
    // return a negative result since we never send a localhost query to DNS resolvers
    // (https://datatracker.ietf.org/doc/html/rfc6761#section-6.3)
    if (SameDomainName(&q->qname, &localhostdomain))
    {
        GenerateNegativeResponse(m, q->InterfaceID, QC_suppressed);
```

The "LO records" are local-only records, chiefly `/etc/hosts`'s (`mDNS.c`: "Main use is to handle /etc/hosts records"). So on macOS 26, `a.b.localhost` gets `localhost`'s `/etc/hosts` answers (`127.0.0.1`, `::1`), and `/etc/resolver/localhost` is never consulted.

| macOS (tag) | mDNSResponder | rewrites `*.localhost` |
|---|---|---|
| 15.0 (`macos-150`) | 2559.1.1 | no |
| 15.6 (`macos-156`) | 2600.140.3 | no |
| 26.0 (`macos-260`) | 2881.0.25 | yes |
| 26.5 (`macos-265`) | 2881.120.11 | yes |

```console
$ for t in …; do git show $t:mDNSCore/mDNS.c | grep -c 'If subdomain of localhost, rewrite qname'; done
mDNSResponder-2559.1.1       rewrite=0
mDNSResponder-2600.140.3     rewrite=0
mDNSResponder-2881.0.25      rewrite=1
mDNSResponder-2881.120.11    rewrite=1
```

The app's minimum is macOS 14 (`apps/macos/Package.swift`), whose mDNSResponder (2200) has no rewrite either. Seeing it work on macOS 26 needs a Mac on 26: **[unverified]** by experiment. The script prints the macOS and mDNSResponder versions, and on 26 its "before setup" lookup should already succeed.

### macOS 14 and 15: `/etc/resolver/localhost` **[script]**

Without the rewrite, `*.localhost` is an ordinary name to mDNSResponder, so a resolver file should route it like `/etc/resolver/test` routes `.test` for Valet. `resolver(5)` documents a `port` option, so Dailies' DNS server can sit on a high port, and doesn't touch `:53`. **[docs]**

```
# /etc/resolver/localhost
nameserver 127.0.0.1
port 15353
```

[`dns_server.py`](clean-urls-on-macos/dns_server.py) answers it **[experiment]**:

```console
$ dig +short @127.0.0.1 -p 15353 feature-x.shop.localhost A
127.0.0.1
$ dig @127.0.0.1 -p 15353 feature-x.shop.localhost AAAA | grep -E 'status|ANSWER:'
;; ->>HEADER<<- opcode: QUERY, status: NOERROR, id: 7831
;; flags: qr aa rd ra; QUERY: 1, ANSWER: 0, AUTHORITY: 0, ADDITIONAL: 0
$ dig @127.0.0.1 -p 15353 example.com A | grep status
;; ->>HEADER<<- opcode: QUERY, status: REFUSED, id: 23975
```

With the file installed, macOS 15.8.3 sends `*.localhost` to it **[script]**:

```
PASS  getaddrinfo after flush: feature-x.shop.localhost -> 127.0.0.1 (7 ms)
PASS  getaddrinfo, one label: b.localhost -> 127.0.0.1 (8 ms)
PASS  plain localhost still comes from /etc/hosts: localhost -> ::1,127.0.0.1 (7 ms)
PASS  dscacheutil -q host: name: feature-x.shop.localhost ip_address: 127.0.0.1
PASS  a name outside localhost still resolves: apple.com -> 17.253.144.10 (14 ms)
PASS  the DNS server on 127.0.0.1:15353 got 7 queries
      dns: A feature-x.shop.localhost -> rcode 0, 1 record(s)
      dns: AAAA feature-x.shop.localhost -> rcode 0, 0 record(s)
      dns: 64 _dns.resolver.arpa -> rcode 5, 0 record(s)
```

- **`scutil --dns`**: the run's check failed, since it looked only 2 seconds after the file was written. Once the run was paused at the Safari step, `scutil --dns` listed one resolver for `localhost`. Name resolution itself worked at once. The script now waits up to 10 seconds.
- **The type-64 query**: mDNSResponder also asks the server for `_dns.resolver.arpa` (an SVCB query, RFC 9462 discovery of encrypted DNS). Refusing it is fine.
- **With the server stopped, the lookup fails after 30 seconds**, not at once:

  ```
  INFO  server stopped: feature-x.shop.localhost -> ERR [Errno 8] nodename nor servname provided, or not known (30008 ms)
  PASS  server stopped, a name outside localhost: apple.com -> 17.253.144.10 (11 ms)
  ```

  So while the file is installed and the host isn't running, any `*.localhost` lookup through the system hangs for 30 seconds. Chrome and Firefox don't ask the system for these names, so they're unaffected. `resolver(5)` documents a `timeout` option that may shorten this; it hasn't been tried. **[unverified]**

A [report on macOS 26](https://gist.github.com/adamamyl/81b78eced40feae50eae7c4f3bec1f5a) says resolver files for non-root-zone TLDs stopped working there for some setups. It didn't test `localhost`, and per the source above macOS 26 doesn't need the file anyway.

### Which records: A only

Dailies' proxy listens on `127.0.0.1` only. If the server also answered AAAA `::1`, clients would try `::1` first and get "connection refused" before falling back. Fallback is instant on loopback for clients that try every address (Happy Eyeballs in curl, Safari and Node ≥ 20's `autoSelectFamily`, per the [Node docs](https://nodejs.org/api/net.html#netgetdefaultautoselectfamily); address-by-address in Python and PHP). Older Node, and any client that tries only the first address, would fail. So: **A `127.0.0.1`; AAAA gets NOERROR with no records (NODATA), not NXDOMAIN**, which some resolvers would apply to the whole name. The script measured each client with AAAA `::1` too, against a backend on `127.0.0.1` only. `getaddrinfo` returned `::1,127.0.0.1`, and all six (curl, Python, Node `fetch` and `http`, PHP streams and curl) still reached the backend. **[script]** So `::1` costs nothing with today's clients; A-only stays the safer answer.

On macOS 26, though, the answer comes from `/etc/hosts` and includes `::1`, which Dailies can't change. So the proxy (and the agent's socket) should also listen on `::1`, which is loopback too and so within NF-7.

### Other options considered for 14/15

- **`/etc/hosts` entries per session**, written by a root helper on every session create and cut. No wildcards, so one line per session URL. Needs a privileged daemon (`SMAppService.daemon`, admin approval, signing), and Dailies would edit a file users also edit by hand.
- **A supplemental resolver in the SCDynamicStore** (`State:/Network/Service/<id>/DNS` with `SupplementalMatchDomains`), the way VPN clients do it. Root on every boot (it isn't persistent), so a daemon again.
- **Require macOS 26 for clean URLs.** No admin step at all. Users on 14/15 keep `:7443` with Chrome and Firefox.

## 3. Clients afterwards

### Without any setup, today, on macOS 15 **[experiment]**

| Client | `*.localhost` | How |
|---|---|---|
| Chrome, Firefox | works | they resolve `*.localhost` to loopback themselves (ADR-0003, M0 spike) |
| Safari | fails | system resolver |
| curl 8.7.1 (macOS) | **works** | curl resolves `*.localhost` itself: `* Host a.b.localhost:7443 was resolved.`, then `Trying [::1]:7443`, `Trying 127.0.0.1:7443` |
| PHP 8.4 curl extension (libcurl 8.23.0) | **works** | same libcurl rule: `php curl: 'ok' ip=127.0.0.1`. Laravel's `Http::` goes through Guzzle's curl handler, so it works too. |
| PHP `gethostbyname`, streams (`file_get_contents`) | fails | `getaddrinfo for a.b.localhost failed: nodename nor servname provided` |
| Node 25 `dns.lookup`, `fetch` | fails | `ENOTFOUND` |
| Python `getaddrinfo` | fails | `[Errno 8]` |

### With the resolver file and the agent in place **[script]**

Every client reached the backend through the agent, at `http://feature-x.shop.localhost:443/` and at `http://feature-x.shop.localhost/`. The check uses plain HTTP: TLS under the session URL already works (M0), and this is about the name and the port.

```
PASS  curl http://feature-x.shop.localhost:443/ -> dailies-backend
PASS  curl http://feature-x.shop.localhost/ -> dailies-backend
PASS  python …, node-fetch …, node-http …, php-stream …, php-curl … (both URLs) -> dailies-backend
PASS  php gethostbyname -> 127.0.0.1
PASS  node dns.lookup -> [{"address":"127.0.0.1","family":4}]
INFO  Safari: dailies-backend
```

Safari loaded the page; the maintainer's answer, `dailies-backend`, doesn't say whether it was for one URL or both. Laravel's `Http::` wasn't run; it goes through PHP's curl extension, which passed.

### Caches

- **mDNSResponder** caches answers, including negative ones. A `*.localhost` lookup that failed before setup could stay cached after the file is installed. In the run it didn't: a lookup that failed before setup succeeded right after the file was written, before any flush (`right after the file, no flush: feature-x.shop.localhost -> 127.0.0.1`). **[script]** The install step should still flush (`dscacheutil -flushcache; killall -HUP mDNSResponder`, as root; `dscacheutil(1)` documents `-flushcache`), since it's cheap and in the same privileged command. Dailies' server answers with TTL 0, so its own answers aren't cached.
- **Chrome and Firefox** never ask the system for `*.localhost`, so their DNS caches don't matter here.
- **Safari** may keep a failed lookup in its own process for a short time; reloading after the flush is enough in practice. **[unverified]**
- **Node and PHP** don't cache lookups across processes.

## 4. Coexistence

On the maintainer's Mac **[experiment]**: Valet is installed (`~/.config/valet/config.json`: `"tld": "test"`, `"loopback": "127.0.0.1"`), with `/etc/resolver/test` (`nameserver 127.0.0.1`), dnsmasq (`listen-address=127.0.0.1`, `address=/.test/127.0.0.1`), and nginx. Valet's stubs bind `listen 127.0.0.1:80` for every site and `listen 127.0.0.1:443 ssl` for each secured site (`cli/stubs/site.valet.conf`, `secure.valet.conf`). Herd uses the same dnsmasq setup (Valet's `DnsMasq.php`: "As Laravel Herd uses the same DnsMasq resolver…"); Herd's nginx ports are **[unverified]**.

- **DNS**: no conflict. Dailies writes `/etc/resolver/localhost`, a different file, and its server uses a high port, not `:53`. Valet's dnsmasq answers only `.test`. On macOS 26 Dailies writes nothing.
- **Port 443 and 80**: a real conflict, on one address. Two `launchd` jobs naming the same `127.0.0.1:443` **[experiment]**:

  ```console
  $ launchctl bootstrap gui/$UID holder443.plist; launchctl bootstrap gui/$UID agent443.plist
  # both exit 0; netstat shows a single 127.0.0.1.443 LISTEN
  $ curl http://127.0.0.1:443/    # three times
  holder
  holder
  holder
  $ launchctl bootout gui/$UID/dev.dailies.research.holder443
  $ netstat … | grep '\.443 ' || echo "nobody listens on 443"
  nobody listens on 443           # the second agent never takes over
  ```

  A plain process can't take it either while launchd holds it: `bind 0.0.0.0:443 -> [Errno 48] Address already in use`. A root bind of `127.0.0.1:443` is refused too, plain, with `SO_REUSEADDR` (as nginx sets it), and with `SO_REUSEPORT` (`refused: [Errno 48] Address already in use`, all three). **[script]**

  So if Valet's nginx starts first (it is a LaunchDaemon, so it usually does), Dailies' agent gets a dead socket and no error. If Dailies' agent gets there first, Valet's nginx fails to start. That happens, for example, when Valet is stopped at login and started later, since `SMAppService` loads the agent at every login. Clean URLs must therefore:
  1. probe `127.0.0.1:443` before turning the port on, and not take it when something else answers there, saying which tool holds it;
  2. also not take it when Valet's or Herd's config claims 443 while their nginx is stopped (for Valet: any `listen 127.0.0.1:443` under `~/.config/valet/Nginx/`). A probe can't see a server that isn't running;
  3. probe it again after registering and on each host start, since a lost race is silent;
  4. say plainly, in Settings, that the port is Dailies' while clean URLs are on, and that turning the port off frees it for the other tool;
  5. keep the mode one setting, but let the port fail without resolution failing, so a Valet user still gets Safari, Node and PHP working on `:7443`.
- **Port 80**: Valet's nginx holds `127.0.0.1:80` whenever it runs, with or without secured sites. Taking port 80 for the redirect would conflict with every running Valet. Its cost is otherwise nil (one more socket in the same agent).
- **pf** would hijack the other tool's 443 instead of conflicting (see [Option B](#option-b-a-pf-rdr-rule)).

## 5. One admin approval

With option A and the system resolver:

- **macOS 26+: no admin approval.**
  - `SMAppService.agent(plistName:)` and `register()` are documented to register a LaunchAgent from the app bundle, subject to user approval. **[docs]** ([`SMAppService`](https://developer.apple.com/documentation/servicemanagement/smappservice), [`register()`](https://developer.apple.com/documentation/servicemanagement/smappservice/register()))
  - What the user then sees, and that agents (unlike daemons) need no administrator, comes only from developer reports ([Apple forums](https://developer.apple.com/forums/thread/761249), [DEV write-up](https://dev.to/brysontyrrell/macos-apps-with-embedded-daemons-333a)), not from Apple's documentation: a "Background Items Added" notification, and an entry, on by default, under System Settings › General › Login Items & Extensions › Allow in the Background, where the user can turn it off. **[unverified]** until a signed build registers one.
- **macOS 14–15: one admin password prompt**, the standard macOS authentication dialog, to write `/etc/resolver/localhost` and flush the DNS cache. It needs no resident helper: the file is static and the DNS server runs unprivileged inside the host. The prompt can come from `do shell script "…" with administrator privileges` (`NSAppleScript`), or from Authorization Services. The same kind of prompt removes it. One approval covers resolution; the port needs none.
- **The rejected alternative**, a root `SMAppService.daemon` doing both, needs the user to find and turn it on in Login Items with an admin password, and needs the app signed with a team ID. It gains nothing, because launchd already binds the port for an agent.

**Signing** (#35): an `SMAppService` agent lives in `Contents/Library/LaunchAgents/<label>.plist` with a `BundleProgram` path inside the bundle. Its executable must be signed with the app's team ID, with hardened runtime, for notarization. An unsigned or ad-hoc build may fail to register, or show up oddly in Login Items ([Apple forums](https://developer.apple.com/forums/thread/757463)), so #34 needs a development-signed build to test it. No entitlement is needed for `SMAppService` itself in a non-sandboxed app. The `NSAppleScript` prompt needs no signing. **[docs]**, **[unverified]**

`dailies serve` in a terminal has no app bundle, so it can't register an `SMAppService` agent. Clean URLs are an app feature (M1).

## 6. Clean undo

- **The agent**: `SMAppService.agent(plistName:).unregister()`. launchd closes the socket at once (`bootout` freed `127.0.0.1:443` **[experiment]**).
- **The resolver file** (14/15): one admin prompt for `rm /etc/resolver/localhost; dscacheutil -flushcache; killall -HUP mDNSResponder`. configd drops the resolver from `scutil --dns` when the file goes, and the lookup fails again at once, as before setup (232 ms). **[script]**
- **pf** (if it were used): `pfctl -a <anchor> -F all`, then `pfctl -X <token>`.

The script snapshots these before and after, and reports any difference:
- `/etc/resolver`;
- the resolvers for `localhost` that `scutil --dns` lists;
- pf: its status, the `com.apple` anchors, the rules in its own anchor, and pfctl's references;
- launchd.

It undoes on exit, on failure and on Ctrl-C, and again at the start of the next run. In the run, the before and after snapshots matched (`PASS  /etc/resolver, pf and launchd are as they were before`), with pf disabled and holding no references. One thing was left behind that the snapshot couldn't see: an empty `com.apple/dailies-research-33` anchor. The run's opening undo created it by flushing an anchor that didn't exist yet, before the "before" snapshot. It holds no rules, pf is off, and it goes at the next boot. The script now flushes the anchor only if it exists. **[script]**

**If the user deletes the app without turning clean URLs off:**

- The agent's `BundleProgram` is gone. Background Task Management is reported to keep stale entries in Login Items for a while ([Apple forums](https://developer.apple.com/forums/thread/707482)); whether launchd keeps holding `127.0.0.1:443` until the next login is **[unverified]**.
- `/etc/resolver/localhost` stays. `*.localhost` lookups then go to a port nobody listens on, and each one takes 30 seconds to fail (see [Q2](#macos-14-and-15-etcresolverlocalhost-script)). **[script]** Chrome and Firefox don't notice. After an upgrade to macOS 26 the file is ignored. Dailies' docs should give the one-line removal.

## The privileged checks

`sudo` asks for a password on the maintainer's Mac, so an unattended agent can't run the root steps. [`privileged-checks.sh`](clean-urls-on-macos/privileged-checks.sh) does them:

```console
$ docs/research/clean-urls-on-macos/privileged-checks.sh --safari
```

Run it as yourself (it calls `sudo` for the root steps). It undoes any earlier run first, then checks:

1. the resolver file (Q2);
2. AAAA `::1` against an IPv4-only backend;
3. a lookup with the DNS server stopped;
4. the LaunchAgent on 443 and 80;
5. a root bind against it, plain and with `SO_REUSEADDR` or `SO_REUSEPORT`;
6. every client through both (Q3, plus Safari with `--safari`);
7. the pf `rdr` rule, port changes, and pf in front of a root server already on 443;
8. finally, the undo and the before/after snapshot.

Its throwaway tools ([`dns_server.py`](clean-urls-on-macos/dns_server.py), [`socket_relay.py`](clean-urls-on-macos/socket_relay.py)) need only Python 3 and stay out of the Cargo workspace.

**Output**: run on 2026-11-19 on the maintainer's Mac (macOS 15.8.3, Valet installed but stopped): [output](clean-urls-on-macos/privileged-checks-output.txt). Every check passed except the `scutil --dns` timing noted in [Q2](#macos-14-and-15-etcresolverlocalhost-script).

## What #34 needs

**The agent** (no admin rights):
- A LaunchAgent in the app bundle, registered with `SMAppService.agent(plistName:)` when the user turns clean URLs on and unregistered when they turn them off.
- Its `Sockets` key names `127.0.0.1:443` and `::1:443`; add port 80 only if that is decided later.
- It forwards each connection to the proxy, either:
  - as a small relay (simplest: it reads the proxy port at run time, since the plist is static and signed), or
  - by passing the listening descriptors to the host (no extra hop, no port to read; needs the agent to stay running while the host holds them, over XPC or a Unix socket).

**Probing port 443:**
- Before turning the port on, connect to `127.0.0.1:443`. If anything answers, or Valet's or Herd's nginx config claims 443 while it is stopped, don't register; say what holds it.
- After registering and on each host start, check that Dailies answers there, for example by a TLS handshake that presents Dailies' certificate. If not, fall back to `:7443` URLs and say why.
- Settings says that port 443 is Dailies' while clean URLs are on, so a tool that starts later and fails can be traced to it.

**The proxy** also listens on `::1`, since macOS 26 answers `*.localhost` with `::1` too. This changes today's "IPv4 `127.0.0.1` only" bind, but stays within NF-7, which asks for loopback only.

**Resolution:**
- On macOS 26+, nothing; check with `getaddrinfo` once.
- On macOS 14–15:
  - one admin prompt writes `/etc/resolver/localhost` (`nameserver 127.0.0.1`, `port <resolver port>`) and flushes the cache;
  - a lookup takes 30 seconds to fail while nothing answers on that port. So try `resolver(5)`'s `timeout` option in the file, and if it doesn't help, remove the file whenever clean URLs are off, and say in Settings that `*.localhost` lookups hang while Dailies is quit;
  - `proxy/resolver` answers A `127.0.0.1` with TTL 0 and NODATA for AAAA, and refuses other names;
  - it listens, unprivileged, on `127.0.0.1:<resolver port>` UDP (a fixed high port such as 7053, configurable like 7443).

**One setting, two parts:** clean URLs stay one setting, but resolution and port 443 succeed or fail separately. One domain rule still builds every URL: while Dailies holds the port, the URL drops `:7443`.

**Undo:** unregister the agent; on 14–15, one admin prompt removes the file and flushes the cache.

**What the user sees:**
- on macOS 26, a "Background Items Added" notification and nothing else;
- on 14–15, also one admin password prompt, with text saying what it writes.
