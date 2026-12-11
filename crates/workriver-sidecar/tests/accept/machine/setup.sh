#!/bin/bash
# The throwaway machine, made ready for the acceptance (docs/design/next/accept.md, C). Run once
# as root on a fresh Ubuntu 24.04 (arm64 or x86_64), from the unpacked bundle:
#
#   sudo bash /opt/accept/machine/setup.sh
#
# What it does, and nothing more:
# - two users: `accept` runs the rig and the harnesses; `wrproxy` runs the proxy;
# - everything of the run under /opt/accept (the bundle's binaries; Node, the two harnesses at
#   their pinned versions, and a Python venv with boto3 and AWS's token generator, all there;
#   nothing installed system-wide but python3-venv from the distribution);
# - the rule (iptables and ip6tables, by user): `accept` reaches 127.0.0.1 only (no name
#   lookup, no metadata service, no address outside: refused); `wrproxy` reaches port 443 and
#   DNS; root is unchanged (this setup and run.sh need the network and the instance role);
# - the proxy, started as `wrproxy`, allowing the two model hosts alone.
# It fails at the first error and says where. Run again, it changes nothing that is there.
set -euo pipefail

NODE_VERSION=24.16.0
CODEX_VERSION=0.174.0
CLAUDE_VERSION=2.1.340
PROXY_PORT=8899
# The only hosts the proxy opens: Claude's API and the Bedrock Mantle endpoint of us-east-1
# (gpt-6-luna is served there alone: its model card).
HOSTS="api.anthropic.com bedrock-mantle.us-east-1.api.aws"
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
apt-get install -y -qq python3-venv curl iptables xz-utils >/dev/null

step "users"
id accept >/dev/null 2>&1 || useradd --create-home --shell /bin/bash accept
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
uid_accept=$(id -u accept)
uid_proxy=$(id -u wrproxy)
for t in iptables ip6tables; do
  $t -N ACCEPT_RULE 2>/dev/null || $t -F ACCEPT_RULE
  $t -C OUTPUT -j ACCEPT_RULE 2>/dev/null || $t -I OUTPUT 1 -j ACCEPT_RULE
  # The rig's user: this machine's loopback only; anything else refused (curl says 7, a name
  # lookup fails: 6).
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_accept" -o lo -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_accept" -p tcp -j REJECT --reject-with tcp-reset
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_accept" -j REJECT
  # The proxy's user: DNS and 443, nothing else.
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -o lo -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -p udp --dport 53 -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -p tcp --dport 53 -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -p tcp --dport 443 -j RETURN
  $t -A ACCEPT_RULE -m owner --uid-owner "$uid_proxy" -j REJECT
done

step "the proxy on 127.0.0.1:$PROXY_PORT for $HOSTS"
pkill -u wrproxy -f "$ROOT/machine/proxy.py" 2>/dev/null || true
touch /var/log/accept-proxy.log && chown wrproxy /var/log/accept-proxy.log
# shellcheck disable=SC2086
setsid sudo -u wrproxy /usr/bin/python3 "$ROOT/machine/proxy.py" "$PROXY_PORT" $HOSTS >>/var/log/accept-proxy.log 2>&1 < /dev/null &
for _ in $(seq 50); do
  grep -q listening /var/log/accept-proxy.log && break
  sleep 0.1
done
grep -q listening /var/log/accept-proxy.log || { echo "setup: the proxy did not start" >&2; exit 2; }
step "done"
