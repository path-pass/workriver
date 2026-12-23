#!/bin/bash
# The signin mode of the acceptance machine (docs/design/next/accept-ec2.md, section 9): what the
# Claude CLI does when its subscription sign-in has expired, and when it is back, measured against
# a local fixture with made-up logins. No key, no secret, no account, no model. As root, after
# setup.sh:
#
#   bash /opt/accept/machine/signin.sh setup     the second CLI version beside setup.sh's pinned
#                                                one (needs the network: root's, at setup)
#   bash /opt/accept/machine/signin.sh measure   one measurement (ACCEPT_RUN_ID names its archive)
#
# What `measure` does, and where:
# - Root writes only under a runtime folder of its own (/run/accept.XXXXXX, 0711) and, for the
#   run alone, two things (signin_state.sh): a line added to /etc/hosts (the two names at
#   127.0.0.1) and one nat rule (the rig's user's connections to 127.0.0.1:443 redirected to the
#   fixture's port, in the rig's range). Each carries its own tag and is found by it: what a killed
#   run left is removed at the next run's start, and both are removed and checked gone at the end
#   (and on every exit). A failed read of either is a failure (exit 2), never "nothing there".
# - A throwaway CA is made here, signs one certificate for the two names, and its key is deleted
#   at once. The CLI is given the CA only through NODE_EXTRA_CA_CERTS; the system's trust is not
#   touched.
# - The way out is closed for the rig's user, who runs the fixture and the CLI: the proxy and the
#   broker are stopped, and the rule (setup.sh) keeps that user from every address but its
#   loopback ports and from every name lookup. Checked as that user before anything runs, each
#   refusal beside a control that succeeds; a failed check stops the run (exit 5). Root keeps its
#   own way (SSM, which carries this command, and S3, which carries the evidence): the machine
#   holds no secret, and its role reads none.
# - The driver (signin_cases.py) runs as the rig's user, its environment built from nothing:
#   the probe, the controls, the cases, the report and its archive. Root then copies the archive
#   into its own folder, checks and scans it (scan.py) as run.sh does, and prints the verdict of
#   the controls, one line a case (fixed words) and the evidence line.
#
# Exit: the driver's (0 every group believed and every case complete, 1 a group not believed, 2
# incomplete: a case broken or cut by the deadline, or the deadline before a case; 3 no group
# believed, 5 its probe failed), 2 the machine is not as it must
# be, 4 refused evidence, 5 the cut does not hold, 6 refused here.
set -euo pipefail

ROOT=/opt/accept
PINNED=$(sed -n 's/^CLAUDE_VERSION=//p' "$(dirname "$0")/setup.sh")
[[ "$PINNED" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "signin: no CLAUDE_VERSION=X.Y.Z line in setup.sh" >&2; exit 2; }
# The second version was npm's latest on 2026-12-13.
SECOND=2.1.346
# The fixture's port, in the rig's range (setup.sh's rule lets the rig's user reach it).
FIXTURE_PORT=47943
CONTROL_PORT=47899
EVIDENCE=/var/lib/accept/evidence

verb=${1:?setup or measure}
[ "$(id -u)" = 0 ] || { echo "signin: as root" >&2; exit 6; }
[ -x "$ROOT/harness/node_modules/.bin/claude" ] || { echo "signin: setup.sh has not run" >&2; exit 2; }

# --- setup ------------------------------------------------------------------------------------
if [ "$verb" = setup ]; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get install -y -qq openssl >/dev/null
  if [ ! -x "$ROOT/harness-$SECOND/node_modules/.bin/claude" ]; then
    mkdir -p "$ROOT/harness-$SECOND"
    PATH="$ROOT/node/bin:$PATH" npm install --prefix "$ROOT/harness-$SECOND" --no-fund --no-audit --loglevel=error \
      "@anthropic-ai/claude-code@$SECOND"
  fi
  for v in "$PINNED:$ROOT/harness" "$SECOND:$ROOT/harness-$SECOND"; do
    got=$(PATH="$ROOT/node/bin:$PATH" "${v#*:}/node_modules/.bin/claude" --version)
    case "$got" in *"${v%%:*}"*) echo "signin: claude ${v%%:*}: $got" ;; *) echo "signin: ${v#*:} is not ${v%%:*} ($got)" >&2; exit 2 ;; esac
  done
  chmod -R a+rX "$ROOT"
  bad=$(find "$ROOT" ! -type l \( -user wrrig -o -group wrrig -perm -g+w -o -perm -o+w \) -print -quit)
  [ -z "$bad" ] || { echo "signin: $bad is the rig's user's or writable by it" >&2; exit 2; }
  echo "setup: signin: done"
  exit 0
fi
[ "$verb" = measure ] || { echo "signin: setup or measure" >&2; exit 6; }

# --- measure ----------------------------------------------------------------------------------
[ -x "$ROOT/harness-$SECOND/node_modules/.bin/claude" ] || { echo "signin: 'signin.sh setup' has not run" >&2; exit 2; }
command -v openssl >/dev/null || { echo "signin: no openssl" >&2; exit 2; }
run_id=${ACCEPT_RUN_ID:-$(date -u +%Y%m%d-%H%M%S)-$(od -An -N3 -tx1 /dev/urandom | tr -d ' \n')}
[[ "$run_id" =~ ^[a-z0-9-]{1,40}$ ]] || { echo "signin: ACCEPT_RUN_ID must be lower-case letters, digits and '-'" >&2; exit 6; }
archive="accept-claude-signin-$run_id.tar.gz"
[ ! -e "$EVIDENCE/$archive" ] || { echo "signin: $archive exists already" >&2; exit 6; }
# shellcheck source=signin_state.sh
. "$ROOT/machine/signin_state.sh"
# What a killed run left (its tagged hosts line, its nat rule): removed, and checked gone.
state_clear || { echo "signin: what a run before left could not be removed" >&2; exit 2; }
s=0; hosts_foreign || s=$?
case "$s" in
  1) ;;
  0) echo "signin: /etc/hosts maps a service on a line not of this mode's" >&2; exit 2 ;;
  *) echo "signin: /etc/hosts cannot be read" >&2; exit 2 ;;
esac

RT=$(mktemp -d /run/accept.XXXXXX)
chmod 0711 "$RT"
control_pids=()
end_rig() {
  local i s
  for i in $(seq 50); do
    pkill -KILL -u wrrig 2>/dev/null || true
    s=0; pgrep -u wrrig >/dev/null || s=$?
    case "$s" in 0) sleep 0.1 ;; 1) return 0 ;; *) echo "signin: pgrep failed ($s)" >&2; return 1 ;; esac
  done
  return 1
}
cleanup() {
  for p in "${control_pids[@]}"; do kill "$p" 2>/dev/null || true; done
  end_rig || true
  state_clear || echo "signin: /etc/hosts or the nat rule could not be restored: the next run's start removes them" >&2
  rm -rf "$RT"
}
trap cleanup EXIT
as_rig() { runuser -u wrrig -- "$@"; }

end_rig || { echo "signin: the rig's user's processes do not end" >&2; exit 2; }
left=""
[ ! -e /var/spool/cron/crontabs/wrrig ] || left="$left crontab"
if [ -e /var/spool/cron/atjobs ]; then
  jobs=$(find /var/spool/cron/atjobs -user wrrig -print -quit) || { echo "signin: the at spool cannot be read" >&2; exit 2; }
  [ -z "$jobs" ] || left="$left at"
fi
[ ! -e /var/lib/systemd/linger/wrrig ] || left="$left linger"
[ -z "$left" ] || { echo "signin: the rig's user left something to run:$left" >&2; exit 2; }

echo "run: signin: stopping the proxy and the broker (no way out but root's for this run)"
pkill -KILL -u wrproxy 2>/dev/null || true
pkill -KILL -u wrbroker 2>/dev/null || true

# The throwaway CA and the one certificate for both names; the CA's key gone once it signed.
install -d -m 0700 "$RT/tls"
install -d -m 0755 "$RT/pub"
install -d -o wrrig -g wrrig -m 0700 "$RT/rig" "$RT/rig/t" "$RT/rig/out" "$RT/rig/tls" "$RT/rig/home"
(cd "$RT/tls"
  openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout ca.key -out ca.pem -days 1 \
    -subj "/CN=wr-accept signin throwaway CA" -addext "basicConstraints=critical,CA:TRUE" \
    -addext "keyUsage=critical,keyCertSign,cRLSign" 2>/dev/null
  openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout leaf.key -out leaf.csr \
    -subj "/CN=platform.claude.com" 2>/dev/null
  printf '%s\n' "basicConstraints=critical,CA:FALSE" "keyUsage=critical,digitalSignature" "extendedKeyUsage=serverAuth" \
    "subjectAltName=DNS:platform.claude.com,DNS:api.anthropic.com" "authorityKeyIdentifier=keyid" "subjectKeyIdentifier=hash" > leaf.ext
  openssl x509 -req -in leaf.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 1 -out leaf.pem -extfile leaf.ext 2>/dev/null
  rm -f ca.key)
install -m 0644 "$RT/tls/ca.pem" "$RT/pub/ca.pem"
install -o wrrig -g wrrig -m 0600 "$RT/tls/leaf.pem" "$RT/tls/leaf.key" "$RT/rig/tls/"

# The two names at 127.0.0.1, and the rig's user's 443 there led to the fixture's port.
hosts_add || exit 2
nat_add "$(id -u wrrig)" "$FIXTURE_PORT" || exit 2

echo "run: signin: checking the cut as wrrig"
fail_cut() { echo "run: signin: the cut does not hold: $*" >&2; exit 5; }
curl_code() { local c=0; "$@" >/dev/null 2>&1 || c=$?; echo "$c"; }
mkdir -m 0700 "$RT/control"
for addr in 127.0.0.1 ::1; do
  (cd "$RT/control" && exec python3 -I -m http.server --bind "$addr" "$CONTROL_PORT" >/dev/null 2>&1) &
  control_pids+=($!)
done
for _ in $(seq 50); do
  [ "$(curl_code curl -s --max-time 2 --noproxy '*' "http://127.0.0.1:$CONTROL_PORT/")" = 0 ] && break
  sleep 0.1
done
for url in "http://127.0.0.1:$CONTROL_PORT/" "http://[::1]:$CONTROL_PORT/"; do
  [ "$(curl_code curl -s --max-time 5 --noproxy '*' "$url")" = 0 ] || fail_cut "root's control $url does not answer"
  c=$(curl_code as_rig curl -s --max-time 5 --noproxy '*' "$url")
  [ "$c" = 7 ] || fail_cut "wrrig reached root's listener $url (curl $c, 7 expected)"
done
for url in http://192.0.2.1/ "http://[2001:db8::1]/" http://169.254.169.254/latest/meta-data/ "http://[fd00:ec2::254]/latest/meta-data/" \
           http://127.0.0.1:8899/ http://127.0.0.1:8898/; do
  c=$(curl_code as_rig curl -s --max-time 5 --noproxy '*' "$url")
  [ "$c" = 7 ] || fail_cut "wrrig reached $url (curl $c, 7 expected)"
done
getent hosts example.com >/dev/null || fail_cut "root's control lookup of example.com failed"
for n in example.com claude.ai console.anthropic.com statsig.anthropic.com downloads.claude.ai registry.npmjs.org; do
  if as_rig getent hosts "$n" >/dev/null 2>&1; then fail_cut "wrrig looked $n up"; fi
done
for n in $SIGNIN_NAMES; do
  got=$(as_rig getent ahosts "$n" | awk '{print $1}' | sort -u | tr '\n' ' ')
  [ "$got" = "127.0.0.1 " ] || fail_cut "$n is not 127.0.0.1 alone for wrrig ($got)"
done
for p in "${control_pids[@]}"; do kill "$p" 2>/dev/null || true; done
control_pids=()
echo "run: signin: the cut holds (wrrig: loopback alone; the two names at 127.0.0.1)"

# What root knows by value, for the evidence's scan: the machine's ids (IMDSv2, root only).
imds() {
  local t
  t=$(curl -s --max-time 2 -X PUT -H 'X-aws-ec2-metadata-token-ttl-seconds: 60' http://169.254.169.254/latest/api/token) || return 0
  curl -s --max-time 2 -H "X-aws-ec2-metadata-token: $t" "http://169.254.169.254/latest/$1" || true
}
identity=$(imds dynamic/instance-identity/document)
known_values=$(python3 -I -c 'import json,sys
try:
    d = json.loads(sys.argv[1])
except ValueError:
    d = {}
print("\n".join(v for v in (d.get("accountId", ""), d.get("instanceId", "")) if v))' "$identity")
host_fqdn=$(hostname -f 2>/dev/null || true)
known_values=$(printf '%s\n%s\n%s' "$known_values" "$(hostname)" "$host_fqdn")

echo "run: signin: measuring claude $PINNED and $SECOND, run $run_id"
set +e
as_rig /usr/bin/env -i PATH=/usr/bin:/bin HOME="$RT/rig/home" LANG=C.UTF-8 SIGNIN_HOST_FQDN="$host_fqdn" \
  /usr/bin/python3 -I "$ROOT/machine/signin_cases.py" \
  --claude "$PINNED=$ROOT/harness/node_modules/.bin/claude" --claude "$SECOND=$ROOT/harness-$SECOND/node_modules/.bin/claude" \
  --out "$RT/rig/out" --tmp "$RT/rig/t" --ca "$RT/pub/ca.pem" --cert "$RT/rig/tls/leaf.pem" --key "$RT/rig/tls/leaf.key" \
  --listen "$FIXTURE_PORT" --connect 127.0.0.1:443 --hosts-check --extra-path "$ROOT/node/bin" \
  --run-id "$run_id" --deadline-s 3000 </dev/null
code=$?
set -e
end_rig || echo "signin: the rig's user's processes do not end" >&2
state_clear || { echo "signin: /etc/hosts or the nat rule could not be restored" >&2; exit 2; }
echo "run: signin: /etc/hosts and the nat rule restored (checked)"

if [ ! -e "$RT/rig/out/$archive" ] && [ ! -L "$RT/rig/out/$archive" ]; then
  echo "run: no archive; exit $code"
  [ "$code" != 0 ] || code=2
  exit "$code"
fi
install -d -o root -g root -m 0700 /var/lib/accept "$EVIDENCE"
if ! KNOWN="$known_values" python3 -I "$ROOT/machine/scan.py" archive "$RT/rig/out/$archive" "$EVIDENCE/$archive" "accept-claude-signin/"; then
  echo "run: the archive was refused; nothing is kept" >&2
  exit 4
fi
sha=$(sha256sum "$EVIDENCE/$archive" | cut -d' ' -f1)
# --- report -----------------------------------------------------------------------------------
# ec2.sh returns only the last 80 run lines. Keep evidence and verdicts after
# the cases, and report the archive even if its summary cannot be read.
python3 -I - "$EVIDENCE/$archive" "$sha" "$code" <<'PY' || true
import json, re, sys, tarfile
path, sha, code = sys.argv[1:]
word = lambda v: re.sub(r"[^a-z0-9_.:/-]+", "_", str(v).lower())[:40]
try:
    with tarfile.open(path) as t:
        s = json.load(t.extractfile("accept-claude-signin/summary.json"))
    for r in s["rows"]:
        print("run: signin", word(r["group"]), word(r["case"]), "alive=" + word(r["alive"]), "next=" + word(r["next"]))
    print("run: signin unexpected routes", int(s["unexpected_routes"]))
    print("run: signin incomplete", len(s.get("incomplete") or []), "deadline_hit=" + word(s.get("deadline_hit")))
finally:
    print("run: evidence", path.rsplit("/", 1)[-1], "sha256", sha)
    print("run: exit", code)
for c in s["cases"]:
    print("run: verdict", c["case"], c["verdict"])
PY
exit "$code"
