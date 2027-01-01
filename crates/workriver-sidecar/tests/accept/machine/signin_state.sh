#!/bin/bash
# What the signin mode changes on the machine for a run, and how it is taken away again
# (docs/design/next/accept-ec2.md, section 9.3), sourced by signin.sh (root) and by
# signin_state_test.sh (a hosts file and an iptables of its own). Two things, each found by its own
# tag, never by a copy made before: so a run that was killed (no EXIT trap runs on SIGKILL) leaves
# nothing the next run's start does not find and remove.
#
#   HOSTS  the hosts file (/etc/hosts)       lines `127.0.0.1 <names> # wr-accept-signin`
#   IPT    the iptables command (iptables)   nat OUTPUT rules with `--comment wr-accept-signin`
#
# Every function returns nonzero, saying why on standard error, when it cannot do its part or
# cannot read back that it did: a failed read is a failure, never "nothing there".

: "${HOSTS:=/etc/hosts}"
: "${IPT:=iptables}"
SIGNIN_TAG=wr-accept-signin
SIGNIN_NAMES="platform.claude.com api.anthropic.com"

state_say() { echo "signin_state: $*" >&2; }

# The hosts file without our lines, written whole and renamed over it (its mode kept): a kill
# mid-way leaves the old file or the new one, never half of one.
hosts_clear() {
  local kept s tmp
  s=0; kept=$(grep -v -- "# $SIGNIN_TAG\$" "$HOSTS") || s=$?
  [ "$s" -le 1 ] || { state_say "cannot read $HOSTS"; return 1; }
  tmp=$(mktemp "$HOSTS.signin.XXXXXX") || { state_say "cannot write beside $HOSTS"; return 1; }
  if ! { cp -p "$HOSTS" "$tmp" && printf '%s\n' "$kept" > "$tmp" && mv -f "$tmp" "$HOSTS"; }; then
    rm -f "$tmp"; state_say "cannot rewrite $HOSTS"; return 1
  fi
  s=0; grep -q -- "# $SIGNIN_TAG\$" "$HOSTS" || s=$?
  case "$s" in 1) return 0 ;; 0) state_say "$HOSTS still holds our lines"; return 1 ;; *) state_say "cannot read $HOSTS back"; return 1 ;; esac
}

hosts_add() {
  printf '127.0.0.1 %s # %s\n' "$SIGNIN_NAMES" "$SIGNIN_TAG" >> "$HOSTS" || { state_say "cannot add to $HOSTS"; return 1; }
}

# Whether a line not ours names a service (someone else's mapping: the run refuses it).
hosts_foreign() {
  local other s
  s=0; other=$(grep -v -- "# $SIGNIN_TAG\$" "$HOSTS") || s=$?
  [ "$s" -le 1 ] || { state_say "cannot read $HOSTS"; return 2; }
  grep -qE '(^|[[:space:]])(platform\.claude\.com|api\.anthropic\.com)([[:space:]]|$)' <<<"$other"
}

# Our nat rules, as `iptables -S` prints them (one a line).
nat_ours() {
  local rules
  rules=$($IPT -t nat -S OUTPUT) || { state_say "cannot list the nat rules"; return 1; }
  grep -- "--comment $SIGNIN_TAG\( \|\$\)" <<<"$rules" || true
}

nat_clear() {
  local ours line words
  ours=$(nat_ours) || return 1
  while IFS= read -r line; do
    [ -n "$line" ] || continue
    read -ra words <<<"${line#-A }"
    $IPT -t nat -D "${words[@]}" || { state_say "cannot delete a nat rule of ours"; return 1; }
  done <<<"$ours"
  ours=$(nat_ours) || return 1
  [ -z "$ours" ] || { state_say "a nat rule of ours is still there"; return 1; }
}

# nat_add UID PORT: the user's connections to 127.0.0.1:443 led to PORT.
nat_add() {
  $IPT -t nat -A OUTPUT -m owner --uid-owner "$1" -d 127.0.0.1/32 -p tcp --dport 443 \
    -m comment --comment "$SIGNIN_TAG" -j REDIRECT --to-ports "$2" || { state_say "cannot add the nat rule"; return 1; }
  [ "$(nat_ours | grep -c .)" = 1 ] || { state_say "the nat rule is not there once"; return 1; }
}

# Both taken away and checked: at a run's start (what a killed run left) and at its end.
state_clear() {
  hosts_clear && nat_clear
}
