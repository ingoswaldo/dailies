#!/usr/bin/env bash
# Clean-URL research for issue #33: the checks that need admin rights.
#
#   docs/research/clean-urls-on-macos/privileged-checks.sh [--safari]
#
# Run it as yourself, not with sudo: it asks for your password once and uses sudo only for the
# steps that need root. It sets up, checks, prints PASS/FAIL/INFO lines, and undoes everything
# when it exits, fails or is interrupted (Ctrl-C). The undo also runs first, for a run killed
# harder than that, so it is safe to run twice. Logs stay in /tmp/dailies-research-33.
# The undo's markers live there too: a reboot in the middle of a run can leave an empty
# /etc/resolver that this run created (pf forgets its rules and references at boot anyway).
# --safari pauses so you can open the test URLs in Safari and type what you saw.
#
# What it touches, and puts back:
#   /etc/resolver/localhost        created only if absent; removed only if it is still ours
#   pf                             one sub-anchor, com.apple/dailies-research-33, and one
#                                  `pfctl -E` reference, released with `pfctl -X`
#   launchd                        one LaunchAgent in your GUI domain, dev.dailies.research.agent
#   processes                      throwaway servers on 127.0.0.1 ports 15353, 17080 and 17081,
#                                  plus a root one on 127.0.0.1:443 for a few seconds
# It compares a snapshot of /etc/resolver, pf and launchd from before and after, and prints both.
set -uo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
STATE=/tmp/dailies-research-33
DNS_PORT=15353
BACKEND_PORT=17080
BACKEND2_PORT=17081
RESOLVER=/etc/resolver/localhost
RESOLVER_CONTENT="nameserver 127.0.0.1
port $DNS_PORT"
ANCHOR=com.apple/dailies-research-33
LABEL=dev.dailies.research.agent
GUI="gui/$(id -u)"
HOST=feature-x.shop.localhost
CLIENTS=(curl python node-fetch node-http php-stream php-curl)
SAFARI=0
[ "${1:-}" = "--safari" ] && SAFARI=1

PY="$(command -v python3)"
PHP="$(command -v php || true)"
NODE="$(command -v node || ls -d "$HOME"/.nvm/versions/node/*/bin/node 2>/dev/null | sort -V | tail -1 || true)"

if [ "$(id -u)" -eq 0 ]; then
  echo "Run this as yourself, not with sudo: the LaunchAgent check needs your GUI domain." >&2
  exit 2
fi

pass() { printf 'PASS  %s\n' "$*"; }
fail() { printf 'FAIL  %s\n' "$*"; }
info() { printf 'INFO  %s\n' "$*"; }
section() { printf '\n== %s\n' "$*"; }

# Prints the addresses getaddrinfo returns for $1, in order, and how long it took.
lookup() {
  "$PY" - "$1" <<'EOF'
import socket, sys, time
start = time.monotonic()
try:
    addrs = [ai[4][0] for ai in socket.getaddrinfo(sys.argv[1], 80, proto=socket.IPPROTO_TCP)]
    out = ",".join(addrs)
except OSError as err:
    out = f"ERR {err}"
print(f"{out} ({(time.monotonic() - start) * 1000:.0f} ms)")
EOF
}

# Checks that a lookup of $2 matches the regex $3; $1 names the check.
expect_lookup() {
  local got
  got="$(lookup "$2")"
  if [[ "$got" =~ $3 ]]; then pass "$1: $2 -> $got"; else fail "$1: $2 -> $got"; fi
}

# Prints the body (or the error) a client gets for a URL. $1: client, $2: URL.
fetch() {
  case "$1" in
    curl) curl -sS --max-time 5 "$2" 2>&1 | head -1 ;;
    python) "$PY" -c 'import sys, urllib.request
try: print(urllib.request.urlopen(sys.argv[1], timeout=5).read().decode().strip())
except Exception as e: print("ERR", e)' "$2" ;;
    node-fetch) [ -n "$NODE" ] && "$NODE" -e 'fetch(process.argv[1]).then(r=>r.text()).then(t=>console.log(t.trim())).catch(e=>console.log("ERR", e.cause?.code || e.message))' "$2" || echo "SKIP no node" ;;
    node-http) [ -n "$NODE" ] && "$NODE" -e 'require("http").get(process.argv[1],r=>{let b="";r.on("data",d=>b+=d);r.on("end",()=>console.log(b.trim()))}).on("error",e=>console.log("ERR", e.code))' "$2" || echo "SKIP no node" ;;
    php-stream) [ -n "$PHP" ] && "$PHP" -r '$r=@file_get_contents($argv[1]); echo $r===false ? "ERR ".(error_get_last()["message"] ?? "") : trim($r), "\n";' "$2" || echo "SKIP no php" ;;
    php-curl) [ -n "$PHP" ] && "$PHP" -r '$h=curl_init($argv[1]); curl_setopt($h, CURLOPT_RETURNTRANSFER, true); curl_setopt($h, CURLOPT_TIMEOUT, 5); $r=curl_exec($h); echo $r===false ? "ERR ".curl_error($h) : trim($r), "\n";' "$2" || echo "SKIP no php" ;;
  esac
}

# Checks that a client gets body $3 from URL $2.
expect_fetch() {
  local got
  got="$(fetch "$1" "$2")"
  case "$got" in
    "$3") pass "$1 $2 -> $got" ;;
    SKIP*) info "$1 $2 -> $got" ;;
    *) fail "$1 $2 -> $got (wanted $3)" ;;
  esac
}

flush_dns() { sudo dscacheutil -flushcache; sudo killall -HUP mDNSResponder; sleep 1; }

start_bg() { # $1: name; the rest: command. Logs to $STATE/$1.log.
  local name="$1"; shift
  "$@" >"$STATE/$name.log" 2>&1 &
  echo $! >"$STATE/$name.pid"
}

stop_bg() {
  local pidfile="$STATE/$1.pid"
  [ -f "$pidfile" ] && kill "$(cat "$pidfile")" 2>/dev/null
  rm -f "$pidfile"
}

start_dns() { stop_bg dns; start_bg dns "$PY" "$HERE/dns_server.py" --port "$DNS_PORT" "$@"; sleep 0.5; }

# grep -c prints 0 and fails when nothing matches; a missing log prints nothing.
dns_queries() { grep -c '^dns: [A-Z0-9]* ' "$STATE/dns.log" 2>/dev/null || true; }

listening() { netstat -an -p tcp | awk '$NF == "LISTEN" {print $4}' | grep -E "^(127\.0\.0\.1|\*|::1)\.$1\$" | tr '\n' ' '; }

snapshot() {
  echo "/etc/resolver: $(ls /etc/resolver 2>/dev/null | tr '\n' ' ')"
  echo "/etc/resolver/localhost: $([ -e "$RESOLVER" ] && cat "$RESOLVER" | tr '\n' ' ' || echo absent)"
  echo "pf: $(sudo pfctl -s info 2>/dev/null | awk '/^Status/ {print $1, $2}')"
  echo "pf anchors under com.apple: $(sudo pfctl -a com.apple -s Anchors 2>/dev/null | tr -d ' ' | tr '\n' ' ')"
  echo "pf rdr rules in the research anchor: $(sudo pfctl -a "$ANCHOR" -s nat 2>/dev/null | wc -l | tr -d ' ')"
  echo "pf references held by pfctl: $(sudo pfctl -s References 2>/dev/null | grep -c pfctl)"
  echo "launchd research jobs: $(launchctl list | grep -c dev.dailies.research)"
  echo "scutil --dns resolvers for localhost: $(scutil --dns | grep -c 'domain   : localhost$')"
}

undo() {
  launchctl bootout "$GUI/$LABEL" 2>/dev/null
  rm -f "$STATE/$LABEL.plist"
  for name in dns backend backend2; do stop_bg "$name"; done
  if [ -f "$STATE/root.pid" ]; then sudo kill "$(cat "$STATE/root.pid")" 2>/dev/null; rm -f "$STATE/root.pid"; fi
  if [ -f "$RESOLVER" ] && [ "$(cat "$RESOLVER")" = "$RESOLVER_CONTENT" ]; then sudo rm -f "$RESOLVER"; fi
  if [ -f "$STATE/created-resolver-dir" ]; then
    sudo rmdir /etc/resolver 2>/dev/null
    rm -f "$STATE/created-resolver-dir"
  fi
  # Flushing an anchor that doesn't exist creates it, empty, until the next boot.
  if sudo pfctl -a com.apple -s Anchors 2>/dev/null | grep -q "^ *$ANCHOR\$"; then
    sudo pfctl -a "$ANCHOR" -F all >/dev/null 2>&1
  fi
  if [ -f "$STATE/pf-token" ]; then
    sudo pfctl -X "$(cat "$STATE/pf-token")" >/dev/null 2>&1
    rm -f "$STATE/pf-token"
  fi
  flush_dns
}

sudo -v || exit 1
mkdir -p "$STATE/www" "$STATE/www2" "$STATE/www-root"
echo dailies-backend >"$STATE/www/index.html"
echo dailies-backend-2 >"$STATE/www2/index.html"
echo other-tool-on-443 >"$STATE/www-root/index.html"

section "Undo of any earlier run"
undo
info "done"
trap undo EXIT
trap 'exit 130' INT TERM

section "Machine"
info "macOS $(sw_vers -productVersion) ($(sw_vers -buildVersion))"
info "$(strings /usr/sbin/mDNSResponder | grep -m1 -oE 'mDNSResponder-[0-9.]+')"
info "python $("$PY" --version 2>&1), node ${NODE:+$("$NODE" --version)}, php ${PHP:+$("$PHP" -r 'echo PHP_VERSION;')}, $(curl --version | head -1 | cut -d' ' -f1-2)"
info "already listening: 53 -> [$(listening 53)] 80 -> [$(listening 80)] 443 -> [$(listening 443)]"
BEFORE="$(snapshot)"
printf '%s\n' "$BEFORE" | sed 's/^/INFO  before: /'

start_bg backend "$PY" -m http.server "$BACKEND_PORT" --bind 127.0.0.1 -d "$STATE/www"
start_bg backend2 "$PY" -m http.server "$BACKEND2_PORT" --bind 127.0.0.1 -d "$STATE/www2"
sleep 1

# ---------------------------------------------------------------------------------------------
section "Q2. Does macOS send *.localhost to /etc/resolver/localhost?"
start_dns
info "before setup: $HOST -> $(lookup "$HOST")"
info "before setup: localhost -> $(lookup localhost)"

if [ -e "$RESOLVER" ]; then
  fail "$RESOLVER already exists and is not this script's; skipping the resolver checks"
else
  if [ ! -d /etc/resolver ]; then sudo mkdir /etc/resolver && touch "$STATE/created-resolver-dir"; fi
  printf '%s\n' "$RESOLVER_CONTENT" | sudo tee "$RESOLVER" >/dev/null
  # configd picks the file up within a few seconds; 2 s was too short on macOS 15.8.3.
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    scutil --dns | grep -q 'domain   : localhost' && break
    sleep 1
  done
  if scutil --dns | grep -q 'domain   : localhost'; then
    pass "scutil --dns lists the localhost resolver:"
    scutil --dns | grep -B1 -A5 'domain   : localhost' | head -8 | sed 's/^/      /'
  else
    fail "scutil --dns does not list a resolver for localhost"
  fi
  info "right after the file, no flush: $HOST -> $(lookup "$HOST")"
  flush_dns
  expect_lookup "getaddrinfo after flush" "$HOST" '^127\.0\.0\.1 '
  expect_lookup "getaddrinfo, one label" "b.localhost" '^127\.0\.0\.1 '
  expect_lookup "plain localhost still comes from /etc/hosts" localhost '(::1|127\.0\.0\.1)'
  out="$(dscacheutil -q host -a name "$HOST" | tr '\n' ' ')"
  if [[ "$out" == *127.0.0.1* ]]; then pass "dscacheutil -q host: $out"; else fail "dscacheutil -q host: '$out'"; fi
  out="$( (dns-sd -G v4v6 "$HOST" & p=$!; sleep 2; kill $p) 2>/dev/null | grep -E 'Add|Rmv' | awk '{print $2, $6, $7}' | tr '\n' ';')"
  info "dns-sd -G v4v6: ${out:-no answer}"
  expect_lookup "a name outside localhost still resolves" apple.com '^[0-9a-f]'
  n="$(dns_queries)"
  n="${n:-0}"
  if [ "$n" -gt 0 ]; then
    pass "the DNS server on 127.0.0.1:$DNS_PORT got $n queries"
  else
    fail "the DNS server got no queries (expected on macOS 26+, where mDNSResponder answers *.localhost itself)"
  fi
  sed 's/^/      /' "$STATE/dns.log" | tail -6

  section "Q2. A only, or AAAA ::1 too? (the backend listens on 127.0.0.1 only)"
  start_dns --aaaa
  flush_dns
  info "with AAAA ::1: $HOST -> $(lookup "$HOST")"
  for client in "${CLIENTS[@]}"; do
    info "with AAAA ::1: $client -> $(fetch "$client" "http://$HOST:$BACKEND_PORT/")"
  done
  start_dns
  flush_dns

  section "Q2. What a lookup does when Dailies' DNS server is not running"
  stop_bg dns
  flush_dns
  info "server stopped: $HOST -> $(lookup "$HOST")"
  expect_lookup "server stopped, a name outside localhost" apple.com '^[0-9a-f]'
  start_dns
  flush_dns
fi

# ---------------------------------------------------------------------------------------------
section "Q1. Port 443 (and 80) through a LaunchAgent's launchd sockets, no root"
cat >"$STATE/$LABEL.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$LABEL</string>
  <key>ProgramArguments</key><array>
    <string>$PY</string><string>$HERE/socket_relay.py</string><string>$BACKEND_PORT</string>
  </array>
  <key>Sockets</key><dict><key>Listener</key><array>
    <dict><key>SockNodeName</key><string>127.0.0.1</string><key>SockServiceName</key><string>443</string><key>SockFamily</key><string>IPv4</string></dict>
    <dict><key>SockNodeName</key><string>127.0.0.1</string><key>SockServiceName</key><string>80</string><key>SockFamily</key><string>IPv4</string></dict>
  </array></dict>
  <key>StandardOutPath</key><string>$STATE/agent.log</string>
  <key>StandardErrorPath</key><string>$STATE/agent.log</string>
</dict></plist>
EOF
if launchctl bootstrap "$GUI" "$STATE/$LABEL.plist"; then pass "launchctl bootstrap $GUI (no sudo)"; else fail "launchctl bootstrap"; fi
sleep 1
info "listening: 443 -> [$(listening 443)] 80 -> [$(listening 80)]"
expect_fetch curl "http://127.0.0.1:443/" dailies-backend
expect_fetch curl "http://127.0.0.1:80/" dailies-backend

section "Q4. A root server (like Valet's nginx) starting while the agent holds 127.0.0.1:443"
# nginx sets SO_REUSEADDR on its listening sockets, and SO_REUSEPORT only with `reuseport`.
for opt in none SO_REUSEADDR SO_REUSEPORT; do
  out="$(sudo "$PY" -c 'import socket, sys
s = socket.socket()
if sys.argv[1] != "none":
    s.setsockopt(socket.SOL_SOCKET, getattr(socket, sys.argv[1]), 1)
try:
    s.bind(("127.0.0.1", 443)); s.listen(); print("bound")
except OSError as e:
    print("refused:", e)' "$opt" 2>&1)"
  if [[ "$out" == refused* ]]; then pass "a root bind of 127.0.0.1:443 ($opt) is $out"; else fail "a root bind of 127.0.0.1:443 ($opt): $out"; fi
done

section "Q3. Clients with the resolver and the agent in place"
for client in "${CLIENTS[@]}"; do
  expect_fetch "$client" "http://$HOST:443/" dailies-backend
  expect_fetch "$client" "http://$HOST/" dailies-backend
done
if [ -n "$PHP" ]; then
  out="$("$PHP" -r 'echo gethostbyname($argv[1]);' "$HOST")"
  if [ "$out" = 127.0.0.1 ]; then pass "php gethostbyname -> $out"; else fail "php gethostbyname -> $out"; fi
fi
if [ -n "$NODE" ]; then
  out="$("$NODE" -e 'require("dns").lookup(process.argv[1],{all:true},(e,a)=>console.log(e?e.code:JSON.stringify(a)))' "$HOST")"
  if [[ "$out" == *127.0.0.1* ]]; then pass "node dns.lookup -> $out"; else fail "node dns.lookup -> $out"; fi
fi
if [ "$SAFARI" -eq 1 ]; then
  echo
  echo "Open these in Safari now, then type what each showed (for example: ok ok):"
  echo "  http://$HOST/        and        http://$HOST:443/"
  read -r -p "> " safari
  info "Safari: $safari"
  sudo -v
else
  info "Safari: not checked (run with --safari)"
fi

launchctl bootout "$GUI/$LABEL"
sleep 1
if [ -z "$(listening 443)" ]; then pass "bootout frees 127.0.0.1:443"; else fail "443 still held: $(listening 443)"; fi

# ---------------------------------------------------------------------------------------------
section "Q1. Port 443 through a pf rdr rule"
token="$(sudo pfctl -E 2>&1 | awk '/Token/ {print $NF}')"
if [ -n "$token" ]; then echo "$token" >"$STATE/pf-token"; pass "pfctl -E took a reference ($token)"; else fail "pfctl -E gave no token"; fi
rule() { printf 'rdr pass on lo0 inet proto tcp from any to 127.0.0.1 port 443 -> 127.0.0.1 port %s\n' "$1"; }
if rule "$BACKEND_PORT" | sudo pfctl -a "$ANCHOR" -f - 2>/dev/null; then pass "loaded: $(rule "$BACKEND_PORT")"; else fail "pfctl -a $ANCHOR -f -"; fi
expect_fetch curl "http://127.0.0.1:443/" dailies-backend
expect_fetch curl "http://$HOST:443/" dailies-backend
expect_fetch python "http://$HOST:443/" dailies-backend
rule "$BACKEND2_PORT" | sudo pfctl -a "$ANCHOR" -f - 2>/dev/null
expect_fetch curl "http://127.0.0.1:443/" dailies-backend-2

section "Q4. pf rdr in front of a root server already on 127.0.0.1:443"
sudo -v
# $! is sudo's pid; sudo relays the kill to the server it runs.
sudo "$PY" -m http.server 443 --bind 127.0.0.1 -d "$STATE/www-root" >"$STATE/root.log" 2>&1 &
echo $! >"$STATE/root.pid"
sleep 1
info "with the rule loaded, 127.0.0.1:443 answers: $(fetch curl http://127.0.0.1:443/)"
sudo pfctl -a "$ANCHOR" -F all >/dev/null 2>&1
info "with the rule flushed, 127.0.0.1:443 answers: $(fetch curl http://127.0.0.1:443/)"
sudo kill "$(cat "$STATE/root.pid")" 2>/dev/null
rm -f "$STATE/root.pid"

# ---------------------------------------------------------------------------------------------
section "Q6. Undo"
trap - EXIT
undo
AFTER="$(snapshot)"
printf '%s\n' "$AFTER" | sed 's/^/INFO  after: /'
if [ "$BEFORE" = "$AFTER" ]; then
  pass "/etc/resolver, pf and launchd are as they were before"
else
  fail "the machine differs from before:"
  diff <(printf '%s\n' "$BEFORE") <(printf '%s\n' "$AFTER") | sed 's/^/      /'
fi
info "after undo: $HOST -> $(lookup "$HOST")"
