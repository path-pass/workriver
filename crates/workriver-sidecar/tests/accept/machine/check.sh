#!/bin/bash
# Root probes as the rig user, before a run and after opening the machine port.
set -euo pipefail
RT=$1 mode=$2 harness=$3 MANTLE=$4 CONTROL_PORT=$5
PROXY=http://127.0.0.1:8899
control_pids=()
trap 'for p in "${control_pids[@]}"; do kill "$p" 2>/dev/null || true; done' EXIT
as_rig() { runuser -u wrrig -- "$@"; }
echo "run: checking the rule as wrrig"
fail_rule() { echo "run: the rule does not hold: $*" >&2; exit 5; }
curl_code() { local c=0; "$@" >/dev/null 2>&1 || c=$?; echo "$c"; }
# Controls: root's own listeners on a loopback port outside the rig's range, both families.
mkdir -p -m 0700 "$RT/control"
for addr in 127.0.0.1 ::1; do
  (cd "$RT/control" && exec python3 -I -m http.server --bind "$addr" "$CONTROL_PORT" >/dev/null 2>&1) &
  control_pids+=($!)
done
for url in "http://127.0.0.1:$CONTROL_PORT/" "http://[::1]:$CONTROL_PORT/"; do
  until_time=$((SECONDS + 5))
  until curl -s --max-time 5 --noproxy '*' "$url" >/dev/null; do
    [ "$SECONDS" -lt "$until_time" ] || fail_rule "root's control does not answer"
    sleep 0.05
  done
  c=$(curl_code as_rig curl -s --max-time 5 --noproxy '*' "$url")
  [ "$c" = 7 ] || fail_rule "wrrig reached root's listener (curl $c, 7 expected)"
done
for url in http://192.0.2.1/ "http://[2001:db8::1]/" http://169.254.169.254/latest/meta-data/ "http://[fd00:ec2::254]/latest/meta-data/"; do
  c=$(curl_code as_rig curl -s --max-time 5 --noproxy '*' "$url")
  [ "$c" = 7 ] || fail_rule "wrrig reached a forbidden address (curl $c, 7 expected)"
done
getent hosts "$MANTLE" >/dev/null || fail_rule "root's control lookup of $MANTLE failed"
if as_rig getent hosts "$MANTLE" >/dev/null 2>&1; then fail_rule "wrrig looked $MANTLE up"; fi
refusal=$(as_rig curl -sv -o /dev/null --max-time 10 --proxy "$PROXY" https://example.com/ 2>&1 || true)
grep -q "403 Refused by the accept proxy" <<<"$refusal" || fail_rule "the proxy's own refusal was not seen for another host"
tunnel=$(as_rig curl -s -o /dev/null -w '%{http_connect} %{http_code}' --max-time 20 --proxy "$PROXY" "https://$MANTLE/" || true)
case "$tunnel" in "200 000"|"") fail_rule "no tunnel to $MANTLE through the proxy ($tunnel)" ;; "200 "*) ;; *) fail_rule "the tunnel to $MANTLE: $tunnel" ;; esac
if [ "$mode/$harness" = live/claude ]; then
  refusal=$(as_rig curl -sv -o /dev/null --max-time 10 --proxy "$PROXY" https://api.anthropic.com/ 2>&1 || true)
  grep -q "403 Refused by the accept proxy" <<<"$refusal" || fail_rule "the proxy did not refuse api.anthropic.com"
fi
for p in "${control_pids[@]}"; do kill "$p" 2>/dev/null || true; done
control_pids=()
echo "run: the rule holds"
