#!/bin/bash
# signin_state.sh against a hosts file and an iptables of its own (__fixtures__/iptables): no root,
# no firewall, nothing of this machine's. Run by the test accept_machine, or by hand:
#
#   bash crates/workriver-sidecar/tests/accept/machine/signin_state_test.sh
#
# It proves: what a killed run left (its tagged hosts line, its nat rules, twice) is found by its
# tag and removed at the next start, and nothing else is touched (the file's own lines, another's
# nat rule); add then clear leaves the file as it was; a failed list or delete is a failure, never
# "nothing there"; a mapping of the services on a line not ours is seen.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d "${TMPDIR:-/tmp}/signin_state_test.XXXXXX")
trap 'rm -rf "$t"' EXIT
fail() { echo "signin_state_test: FAIL: $*" >&2; exit 1; }
ok() { echo "signin_state_test: ok: $*"; }
cp "$here/__fixtures__/iptables" "$t/iptables"; chmod +x "$t/iptables"
export HOSTS=$t/hosts IPT=$t/iptables FAKE_IPT_STATE=$t/nat
# shellcheck source=signin_state.sh
. "$here/signin_state.sh"
original=$'127.0.0.1 localhost\n::1 localhost ip6-localhost\n10.0.0.5 builder'
other='-A OUTPUT -p tcp --dport 80 -m comment --comment someone-else -j REDIRECT --to-ports 8080'

# 1. What a killed run left: our line in the hosts file, our rule twice; another's rule.
printf '%s\n127.0.0.1 platform.claude.com api.anthropic.com # wr-accept-signin\n' "$original" > "$HOSTS"
chmod 0644 "$HOSTS"
nat_add 999 47943 >/dev/null 2>&1 || true
echo "-A OUTPUT -m owner --uid-owner 999 -d 127.0.0.1/32 -p tcp --dport 443 -m comment --comment wr-accept-signin -j REDIRECT --to-ports 47943" >> "$FAKE_IPT_STATE"
echo "$other" >> "$FAKE_IPT_STATE"
state_clear || fail "the start could not remove what a killed run left"
[ "$(cat "$HOSTS")" = "$original" ] || fail "the hosts file is not its own lines alone: $(cat "$HOSTS")"
[ "$(stat -c %a "$HOSTS" 2>/dev/null || stat -f %Lp "$HOSTS")" = 644 ] || fail "the hosts file's mode changed"
[ "$(cat "$FAKE_IPT_STATE")" = "$other" ] || fail "the nat rules left: $(cat "$FAKE_IPT_STATE")"
ok "a killed run's line and rules found by their tag and removed at the start; nothing else touched"

# 2. A run: added, there once, then cleared; the file as it was.
hosts_add && nat_add 999 47943 || fail "add"
[ "$(grep -c 'wr-accept-signin$' "$HOSTS")" = 1 ] && [ "$(nat_ours | grep -c .)" = 1 ] || fail "not added once"
hosts_foreign && fail "our own line was taken for another's"
state_clear || fail "clear"
[ "$(cat "$HOSTS")" = "$original" ] && [ "$(cat "$FAKE_IPT_STATE")" = "$other" ] || fail "not as it was after a run"
state_clear || fail "a second clear over nothing"
ok "add, clear, and clear again over nothing: the file and the rules as they were"

# 3. A failed read or delete is a failure, never "nothing there".
nat_add 999 47943
if FAKE_IPT_FAIL=list state_clear 2>/dev/null; then fail "a failed list passed for nothing there"; fi
if FAKE_IPT_FAIL=delete nat_clear 2>/dev/null; then fail "a failed delete passed"; fi
grep -q wr-accept-signin "$FAKE_IPT_STATE" || fail "the rule went though the delete failed"
nat_clear || fail "clear after the failures"
mv "$HOSTS" "$HOSTS.gone"
if hosts_clear 2>/dev/null; then fail "a hosts file that cannot be read passed"; fi
s=0; hosts_foreign 2>/dev/null || s=$?; [ "$s" = 2 ] || fail "an unreadable hosts file is not said ($s)"
mv "$HOSTS.gone" "$HOSTS"
ok "a failed list, a failed delete and an unreadable file are failures"

# 4. Another's mapping of a service is seen (the run refuses it); a longer name is not one.
printf '127.0.0.1 xplatform.claude.com\n' >> "$HOSTS"
hosts_foreign && fail "a longer name taken for the service"
printf '10.1.1.1 api.anthropic.com\n' >> "$HOSTS"
hosts_foreign || fail "another's mapping of api.anthropic.com not seen"
ok "a mapping of a service on a line not ours is seen"
echo "signin_state_test: all passed"
