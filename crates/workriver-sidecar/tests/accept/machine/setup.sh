#!/bin/bash
# The throwaway machine, made ready for the acceptance (docs/design/next/accept.md, C). Run once
# as root on a fresh Ubuntu 24.04 (arm64 or x86_64), from the unpacked bundle:
#
#   bash /opt/accept/machine/setup.sh
#
# What it does, and nothing more:
# With the argument path, use a fresh machine with ordinary networking.
# Only instance metadata is off limits to the rig user. Otherwise:
# - three users: `wrrig` runs the rig and the harnesses (no sudo, no group of root's); `wrproxy`
#   runs the proxy; `wrbroker` runs the Claude half's key broker (broker.py, which run.sh starts
#   for a live Claude run only: accept-ec2.md section 2.2);
# - everything of the run under /opt/accept (the bundle's binaries; Node, the two harnesses at
#   their pinned versions, and a Python venv with boto3 and AWS's token generator, all there;
#   nothing installed system-wide but the distribution's python3-venv, curl, iptables, xz, procps
#   Git and bubblewrap);
# - the rule (iptables and ip6tables, by user): `wrrig` reaches its loopback on the rig's port
#   range (RIG_PORTS), the proxy's port and the broker's alone: no other local service, no name
#   lookup, no metadata service, no address outside; `wrproxy` and `wrbroker` each reach port 443
#   and DNS (the proxy opens Mantle's host alone, the broker api.anthropic.com alone: their code);
#   root is unchanged (this setup and run.sh need the network and the instance's role);
# - after the installs, names looked up only by packets: /etc/resolv.conf names the VPC's
#   resolver, systemd-resolved (whose Unix sockets and bus name no packet rule sees) is stopped
#   and masked, and as the rig's user no name resolves by getent, resolvectl or the resolver's
#   sockets: checked, against root's own lookup as the control;
# - Codex's sandbox: the distribution's bubblewrap, which Codex's documentation asks for on Linux,
#   and unprivileged user namespaces allowed (Ubuntu 24.04's AppArmor restriction lifted), both
#   checked as the rig's user;
# - the rig's user may schedule nothing (cron.deny, at.deny), and nothing under /opt/accept is its
#   own or writable by it (both archives unpacked as root's);
# - the proxy, started as `wrproxy`, allowing the Bedrock Mantle host of us-east-1 alone. The
#   Claude half's host is not opened by the proxy: only the broker reaches it.
# It fails at the first error and says where. Run again, it changes nothing that is there.
set -euo pipefail

NODE_VERSION=24.16.0
CODEX_VERSION=0.179.0
CLAUDE_VERSION=2.1.354
PROXY_PORT=8899
# The key broker's port on loopback (run.sh starts it there for a live Claude run).
BROKER_PORT=8898
# The loopback ports the rig's listeners take (the daemon, a dry run's stand-in): run.sh gives
# the rig the same range (ACCEPT_PORTS).
RIG_PORTS=47900:47999
# The only host the proxy opens: the Bedrock Mantle endpoint of us-east-1 (gpt-6-luna is served
# there alone: its model card).
# ACCEPT_PROXY_HOST replaces it only for the bundle's proof in a container (accept-ec2.md section
# 7), so that proof reaches no AWS host; ec2.sh never sets it.
HOSTS="${ACCEPT_PROXY_HOST:-bedrock-mantle.us-east-1.api.aws}"
# The VPC's resolver (Amazon's fixed address in every VPC). ACCEPT_RESOLVER replaces it only in
# the container's proof, which has no VPC.
RESOLVER="${ACCEPT_RESOLVER:-169.254.169.253}"
[[ "$RESOLVER" =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}$ ]] || { echo "setup: ACCEPT_RESOLVER is not an IPv4 address" >&2; exit 2; }
ROOT=/opt/accept

step() { echo "setup: $*"; }
[ "$(id -u)" = 0 ] || { echo "setup: run as root" >&2; exit 2; }
[ -x "$ROOT/bin/workriver" ] && [ -x "$ROOT/bin/workriver-next" ] && [ -x "$ROOT/bin/accept_real" ] || { echo "setup: the bundle is not unpacked at $ROOT" >&2; exit 2; }

(cd "$ROOT/bin" && sha256sum -c workriver.sha256)
case "$(uname -m)" in
  aarch64) NODE_ARCH=arm64 ;;
  x86_64) NODE_ARCH=x64 ;;
  *) echo "setup: unknown machine $(uname -m)" >&2; exit 2 ;;
esac

step "packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq python3-venv curl iptables xz-utils procps bubblewrap git >/dev/null

step "users"
id wrrig >/dev/null 2>&1 || useradd --create-home --shell /bin/bash wrrig
if id -nG wrrig | tr ' ' '\n' | grep -qxE 'sudo|admin|root|wheel'; then
  echo "setup: wrrig is in a privileged group" >&2; exit 2
fi
if [ "${1:-}" != path ]; then
  id wrproxy >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin wrproxy
  id wrbroker >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin wrbroker
fi

step "node $NODE_VERSION"
if [ ! -x "$ROOT/node/bin/node" ]; then
  tmp=$(mktemp -d)
  base="https://nodejs.org/dist/v$NODE_VERSION"
  file="node-v$NODE_VERSION-linux-$NODE_ARCH.tar.xz"
  curl -fsSL -o "$tmp/$file" "$base/$file"
  curl -fsSL -o "$tmp/SHASUMS256.txt" "$base/SHASUMS256.txt"
  (cd "$tmp" && grep " $file\$" SHASUMS256.txt | sha256sum -c -)
  mkdir -p "$ROOT/node"
  tar --no-same-owner -xJf "$tmp/$file" -C "$ROOT/node" --strip-components=1
  rm -rf "$tmp"
fi

step "codex $CODEX_VERSION and claude $CLAUDE_VERSION (npm, into $ROOT/harness)"
mkdir -p "$ROOT/harness"
PATH="$ROOT/node/bin:$PATH" npm install --prefix "$ROOT/harness" --no-fund --no-audit --loglevel=error \
  "@openai/codex@$CODEX_VERSION" "@anthropic-ai/claude-code@$CLAUDE_VERSION"
got_codex=$(PATH="$ROOT/node/bin:$PATH" "$ROOT/harness/node_modules/.bin/codex" --version)
got_claude=$(PATH="$ROOT/node/bin:$PATH" "$ROOT/harness/node_modules/.bin/claude" --version)
step "installed: $got_codex; $got_claude"
case "$got_codex" in *"$CODEX_VERSION"*) ;; *) echo "setup: codex is not $CODEX_VERSION" >&2; exit 2 ;; esac
case "$got_claude" in *"$CLAUDE_VERSION"*) ;; *) echo "setup: claude is not $CLAUDE_VERSION" >&2; exit 2 ;; esac

step "python venv (boto3, aws-bedrock-token-generator)"
if [ ! -x "$ROOT/venv/bin/python" ]; then
  python3 -m venv "$ROOT/venv"
  "$ROOT/venv/bin/pip" install -q boto3 aws-bedrock-token-generator
fi

chmod -R a+rX "$ROOT"
# What root and the broker run is root's: nothing under it the rig's user owns or may write.
bad=$(find "$ROOT" ! -type l \( -user wrrig -o -group wrrig -perm -g+w -o -perm -o+w \) -print -quit)
[ -z "$bad" ] || { echo "setup: $bad is the rig's user's or writable by it" >&2; exit 2; }

step "nothing scheduled by the rig's user (cron, at)"
for f in /etc/cron.deny /etc/at.deny; do
  grep -qx wrrig "$f" 2>/dev/null || echo wrrig >> "$f"
done

step "user namespaces for the harness's own sandbox"
# Codex runs each command in its sandbox (bubblewrap), which needs an unprivileged user
# namespace; Ubuntu 24.04 refuses one to unconfined programs by default
# (kernel.apparmor_restrict_unprivileged_userns=1). On this throwaway machine the restriction is
# lifted, then checked as the rig's user.
if [ -e /proc/sys/kernel/apparmor_restrict_unprivileged_userns ]; then
  sysctl -q -w kernel.apparmor_restrict_unprivileged_userns=0
fi
runuser -u wrrig -- unshare --user --map-root-user true \
  || { echo "setup: wrrig cannot make a user namespace: Codex's sandbox would fail every command" >&2; exit 2; }
# Codex "uses the first bwrap executable it finds on PATH" and otherwise falls back to its bundled
# helper (developers.openai.com/codex/concepts/sandboxing, Prerequisites): the distribution's.
[ "$(command -v bwrap)" = /usr/bin/bwrap ] || { echo "setup: bwrap is not the distribution's /usr/bin/bwrap" >&2; exit 2; }
runuser -u wrrig -- bwrap --ro-bind / / --unshare-net --dev /dev --proc /proc true \
  || { echo "setup: wrrig cannot run bwrap: Codex's sandbox would fail every command" >&2; exit 2; }

step "the rule"
uid_rig=$(id -u wrrig)
if [ "${1:-}" = path ]; then
  # The instance role can read the secret store. Its credentials must stay
  # beyond the reach of every harness, including over IPv6.
  iptables -C OUTPUT -m owner --uid-owner "$uid_rig" -d 169.254.169.254 -j REJECT 2>/dev/null ||
    iptables -I OUTPUT -m owner --uid-owner "$uid_rig" -d 169.254.169.254 -j REJECT
  ip6tables -C OUTPUT -m owner --uid-owner "$uid_rig" -d fd00:ec2::254 -j REJECT 2>/dev/null ||
    ip6tables -I OUTPUT -m owner --uid-owner "$uid_rig" -d fd00:ec2::254 -j REJECT
  exit 0
fi
uid_proxy=$(id -u wrproxy)
uid_broker=$(id -u wrbroker)
for t in iptables ip6tables; do
  $t -N ACCEPT_RULE 2>/dev/null || $t -F ACCEPT_RULE
  $t -C OUTPUT -j ACCEPT_RULE 2>/dev/null || $t -I OUTPUT 1 -j ACCEPT_RULE
  # The rig's user: the rig's ports and the proxy's on loopback; anything else refused (curl
  # says 7; a name lookup fails).
  # (A reply on a connection the rule let open: a rig listener answering the rig's own client.)
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_rig" -o lo -m conntrack --ctstate ESTABLISHED -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_rig" -o lo -p tcp --dport "$RIG_PORTS" -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_rig" -o lo -p tcp --dport "$PROXY_PORT" -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_rig" -o lo -p tcp --dport "$BROKER_PORT" -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_rig" -p tcp -j REJECT --reject-with tcp-reset
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_rig" -j REJECT
  # The proxy's user: DNS and 443, nothing else.
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -o lo -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -p udp --dport 53 -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -p tcp --dport 53 -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -p tcp --dport 443 -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -j REJECT
  # The broker's user: the same (its answers on loopback, DNS, 443).
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_broker" -o lo -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_broker" -p udp --dport 53 -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_broker" -p tcp --dport 53 -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_broker" -p tcp --dport 443 -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_broker" -j REJECT
done

step "name lookups only through packets the rule sees (the resolver $RESOLVER)"
# systemd-resolved answers over Unix sockets and the system bus, which no packet rule stops: it
# is stopped and masked, and resolv.conf names the VPC's resolver, which the rule keeps from the
# rig's user. (A container has no systemd: nothing to stop there.)
if [ -d /run/systemd/system ]; then
  systemctl stop systemd-resolved.service
  systemctl mask systemd-resolved.service >/dev/null
fi
[ ! -L /etc/resolv.conf ] || rm /etc/resolv.conf
printf 'nameserver %s\n' "$RESOLVER" > /etc/resolv.conf
# glibc's `resolve` module asks systemd-resolved itself: the hosts line must not name it.
if grep -E '^hosts:' /etc/nsswitch.conf | grep -qw resolve; then
  echo "setup: /etc/nsswitch.conf looks names up through systemd-resolved" >&2; exit 2
fi
# The probe: a DNS query for the host to each resolver address, and a connection to each of
# systemd-resolved's Unix sockets; prints what answered.
probe='import socket, struct, sys
host, addrs = sys.argv[1], sys.argv[2:]
q = struct.pack(">6H", 0x5157, 0x0100, 1, 0, 0, 0) + b"".join(bytes([len(p)]) + p.encode() for p in host.split(".")) + b"\0" + struct.pack(">2H", 1, 1)
got = []
for a in addrs:
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.settimeout(3)
    try:
        s.sendto(q, (a, 53))
        if s.recv(512)[:2] == q[:2]: got.append("dns " + a)
    except OSError: pass
for p in ("/run/systemd/resolve/io.systemd.Resolve", "/run/systemd/resolve/io.systemd.Resolve.Monitor"):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    try: s.connect(p); got.append("socket " + p)
    except OSError: pass
print(" ".join(got))'
name=${HOSTS%% *}
# The control: root resolves the name, by glibc and by the probe, so the probe can see an answer.
getent hosts "$name" >/dev/null || { echo "setup: root cannot look $name up through $RESOLVER" >&2; exit 2; }
[ -n "$(/usr/bin/python3 -I -c "$probe" "$name" "$RESOLVER")" ] || { echo "setup: the probe saw no answer from $RESOLVER as root" >&2; exit 2; }
if runuser -u wrrig -- getent hosts "$name" >/dev/null 2>&1; then echo "setup: wrrig looked $name up (getent)" >&2; exit 2; fi
if command -v resolvectl >/dev/null && runuser -u wrrig -- resolvectl query "$name" >/dev/null 2>&1; then
  echo "setup: wrrig looked $name up (resolvectl)" >&2; exit 2
fi
got=$(runuser -u wrrig -- /usr/bin/python3 -I -c "$probe" "$name" "$RESOLVER" 127.0.0.53 127.0.0.54 127.0.0.1)
[ -z "$got" ] || { echo "setup: wrrig reached a resolver: $got" >&2; exit 2; }

step "the proxy on 127.0.0.1:$PROXY_PORT for $HOSTS"
pkill -u wrproxy -f "$ROOT/machine/proxy.py" 2>/dev/null || true
touch /var/log/accept-proxy.log && chown wrproxy /var/log/accept-proxy.log
# shellcheck disable=SC2086
setsid runuser -u wrproxy -- /usr/bin/python3 "$ROOT/machine/proxy.py" "$PROXY_PORT" $HOSTS >>/var/log/accept-proxy.log 2>&1 < /dev/null &
for _ in $(seq 50); do
  grep -q listening /var/log/accept-proxy.log && break
  sleep 0.1
done
grep -q listening /var/log/accept-proxy.log || { echo "setup: the proxy did not start" >&2; exit 2; }
step "done"
