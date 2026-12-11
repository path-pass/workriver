#!/bin/bash
# The throwaway machine, made ready for the acceptance (docs/design/next/accept.md, C). Run once
# as root on a fresh Ubuntu 24.04 (arm64 or x86_64), from the unpacked bundle:
#
#   bash /opt/accept/machine/setup.sh
#
# What it does, and nothing more:
# - two users: `wrrig` runs the rig and the harnesses (no sudo, no group of root's); `wrproxy`
#   runs the proxy;
# - everything of the run under /opt/accept (the bundle's binaries; Node, the two harnesses at
#   their pinned versions, and a Python venv with boto3 and AWS's token generator, all there;
#   nothing installed system-wide but the distribution's python3-venv, curl, iptables, xz, procps);
# - the rule (iptables and ip6tables, by user): `wrrig` reaches its loopback on the rig's port
#   range (RIG_PORTS) and the proxy's port alone: no other local service, no name lookup (not
#   the resolver on 127.0.0.53, and the machine must not look names up through
#   systemd-resolved's socket, which no packet rule sees: checked), no metadata service, no
#   address outside; `wrproxy` reaches port 443 and DNS; root is unchanged (this setup and
#   run.sh need the network and the instance's role);
# - unprivileged user namespaces allowed (Ubuntu 24.04's AppArmor restriction lifted), which
#   Codex's sandbox needs, checked as the rig's user;
# - the proxy, started as `wrproxy`, allowing the Bedrock Mantle host of us-east-1 alone. The
#   Claude half's host is not opened: its key waits for the broker (accept-ec2.md, section 2.2).
# It fails at the first error and says where. Run again, it changes nothing that is there.
set -euo pipefail

NODE_VERSION=24.16.0
CODEX_VERSION=0.174.0
CLAUDE_VERSION=2.1.340
PROXY_PORT=8899
# The loopback ports the rig's listeners take (the daemon, a dry run's stand-in): run.sh gives
# the rig the same range (ACCEPT_PORTS).
RIG_PORTS=47900:47999
# The only host the proxy opens: the Bedrock Mantle endpoint of us-east-1 (gpt-6-luna is served
# there alone: its model card).
# ACCEPT_PROXY_HOST replaces it only for the bundle's proof in a container (accept-ec2.md section
# 7), so that proof reaches no AWS host; ec2.sh never sets it.
HOSTS="${ACCEPT_PROXY_HOST:-bedrock-mantle.us-east-1.api.aws}"
ROOT=/opt/accept

step() { echo "setup: $*"; }
[ "$(id -u)" = 0 ] || { echo "setup: run as root" >&2; exit 2; }
[ -x "$ROOT/bin/workriver-next" ] && [ -x "$ROOT/bin/accept_real" ] || { echo "setup: the bundle is not unpacked at $ROOT" >&2; exit 2; }

case "$(uname -m)" in
  aarch64) NODE_ARCH=arm64 ;;
  x86_64) NODE_ARCH=x64 ;;
  *) echo "setup: unknown machine $(uname -m)" >&2; exit 2 ;;
esac

step "packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq python3-venv curl iptables xz-utils procps >/dev/null

step "users"
id wrrig >/dev/null 2>&1 || useradd --create-home --shell /bin/bash wrrig
if id -nG wrrig | tr ' ' '\n' | grep -qxE 'sudo|admin|root|wheel'; then
  echo "setup: wrrig is in a privileged group" >&2; exit 2
fi
id wrproxy >/dev/null 2>&1 || useradd --system --no-create-home --shell /usr/sbin/nologin wrproxy

step "node $NODE_VERSION"
if [ ! -x "$ROOT/node/bin/node" ]; then
  tmp=$(mktemp -d)
  base="https://nodejs.org/dist/v$NODE_VERSION"
  file="node-v$NODE_VERSION-linux-$NODE_ARCH.tar.xz"
  curl -fsSL -o "$tmp/$file" "$base/$file"
  curl -fsSL -o "$tmp/SHASUMS256.txt" "$base/SHASUMS256.txt"
  (cd "$tmp" && grep " $file\$" SHASUMS256.txt | sha256sum -c -)
  mkdir -p "$ROOT/node"
  tar -xJf "$tmp/$file" -C "$ROOT/node" --strip-components=1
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

step "the rule"
uid_rig=$(id -u wrrig)
uid_proxy=$(id -u wrproxy)
for t in iptables ip6tables; do
  $t -N ACCEPT_RULE 2>/dev/null || $t -F ACCEPT_RULE
  $t -C OUTPUT -j ACCEPT_RULE 2>/dev/null || $t -I OUTPUT 1 -j ACCEPT_RULE
  # The rig's user: the rig's ports and the proxy's on loopback; anything else refused (curl
  # says 7; a name lookup fails).
  # (A reply on a connection the rule let open: a rig listener answering the rig's own client.)
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_rig" -o lo -m conntrack --ctstate ESTABLISHED -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_rig" -o lo -p tcp --dport "$RIG_PORTS" -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_rig" -o lo -p tcp --dport "$PROXY_PORT" -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_rig" -p tcp -j REJECT --reject-with tcp-reset
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_rig" -j REJECT
  # The proxy's user: DNS and 443, nothing else.
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -o lo -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -p udp --dport 53 -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -p tcp --dport 53 -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -p tcp --dport 443 -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -j REJECT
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

step "name lookups only through packets the rule sees"
# glibc's `resolve` module asks systemd-resolved over a Unix socket, which no packet rule stops:
# the hosts line must not name it (Ubuntu's default is `files dns`, through 127.0.0.53).
if grep -E '^hosts:' /etc/nsswitch.conf | grep -qw resolve; then
  echo "setup: /etc/nsswitch.conf looks names up through systemd-resolved's socket" >&2; exit 2
fi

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
