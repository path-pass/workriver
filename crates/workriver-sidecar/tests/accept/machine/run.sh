#!/bin/bash
# One run of the acceptance on the throwaway machine (docs/design/next/accept.md; the runbook,
# accept-ec2.md, drives it through ec2.sh), as root, after setup.sh:
#
#   bash /opt/accept/machine/run.sh dry codex|claude [CASES]
#   bash /opt/accept/machine/run.sh live codex [CASES]
#   bash /opt/accept/machine/run.sh live claude CASES
#
# CASES: case ids, comma-separated (the rig's first batch when left out; a live Claude run names
# them, its broker's count is made from them). ACCEPT_RUN_ID, when set (ec2.sh sets it:
# lower-case letters, digits, '-'), names this run's archive; else one is made.
#
# What root does, and where:
# - Root writes only under a runtime folder of its own (/run/accept.XXXXXX, root's, mode 0711),
#   never into or through a path the rig's user controls: the Codex configuration there (root's,
#   readable by `wrrig`, made exclusively), the rig's own folder there (`wrrig`'s, 0700).
# - The short-term Bedrock key (live Codex) is made by root from the instance's role and handed
#   to the rig on a pipe (its standard input), read into the rig's environment and nowhere else:
#   never a file, never an argument, never printed. Codex's default shell environment policy
#   keeps variables named like a token out of its tool commands; the key stays readable to
#   processes of the rig's user (the manager's accepted risk for the Codex half: accept-ec2.md).
# - In cli_path root gives the key through the machine launcher to the machine service alone.
#   Root checks the combined output and the archive before reporting a fixed verdict.
# - In the earlier rounds the Anthropic key (live Claude) is never given to the rig's user (accept-ec2.md, 2.2): root
#   reads it from Secrets Manager with the instance's role and hands it on a pipe to the key
#   broker (broker.py), started as `wrbroker` for this run alone, whose memory alone then holds
#   it. Claude Code is pointed at the broker on loopback with a placeholder key; the broker
#   forwards the run's model alone, and a count of requests (PER_PROMPT for each prompt of the
#   cases, and RETRIES: Claude Code's ten retries of one rate-limited prompt), to
#   api.anthropic.com, which only its user reaches. Its log (reason codes and byte counts) is root's
#   (/var/lib/accept/broker-RUN.log), scanned as the archive is, and only a line of its counts
#   leaves. The broker is ended with the run.
# - The rule is checked as `wrrig` before anything runs, each refusal beside a control that
#   succeeds, in both address families: loopback outside the rig's ports, an outside address,
#   the metadata service, a name lookup, the proxy's own refusal, one tunnel it allows; for a
#   live Claude run also the broker: it answers the rig's user with its own refusal, its user
#   reaches api.anthropic.com, the proxy refuses that host, and the rig's user cannot read the
#   broker's process (/proc/PID/environ, mem).
# - The rig's archive is copied by root into a folder only root reads (/var/lib/accept/evidence),
#   opened without following a link and only as a regular file; its members checked (regular
#   files and folders, under the one folder the rig packs, no `..`, no absolute name) and every
#   byte and name scanned there, for the shapes and for what root knows by value (the key, the
#   account and instance ids, the host name). Only that copy leaves (upload.py). A refused
#   archive is deleted and the run exits 4.
# - On every exit: the rig's user's processes ended, the runtime folder removed.
#
# Exit: the rig's (0 every case passed, 1 FAIL or cli_path INVALID, 2 broken, 3 STOPPED), 4 refused evidence, 5
# the rule does not hold, 6 refused here, 7 cli_path stopped with partial evidence.
set +x
set -euo pipefail

ROOT=/opt/accept
PROXY=http://127.0.0.1:8899
# The key broker (setup.sh's rule lets the rig's user reach this port), its run's model and count.
BROKER_PORT=8898
BROKER_MODEL=claude-haiku-5-5
BROKER_SECRET=workriver/accept/anthropic-key
PER_PROMPT=20
RETRIES=11
# What Claude Code is given for a key: a placeholder (the broker drops it and adds the key).
PLACEHOLDER=sk-ant-placeholder-the-broker-holds-the-key
RIG_PORTS=47900-47999
CONTROL_PORT=47899
# The host the proxy opens (setup.sh): another only for the bundle's proof in a container.
MANTLE=${ACCEPT_PROXY_HOST:-bedrock-mantle.us-east-1.api.aws}
EVIDENCE=/var/lib/accept/evidence
mode=${1:?dry or live}
harness=${2:?codex or claude}
cases=${3:-}
[ "$(id -u)" = 0 ] || { echo "run: as root" >&2; exit 6; }
if [ "$mode" = live ] && [ -n "${ACCEPT_CONTAINER:-}" ]; then echo "run: dry container only" >&2; exit 6; fi
case "$mode/$harness" in
  dry/codex|dry/claude) ;;
  live/codex) [ -z "${ACCEPT_PROXY_HOST:-}" ] || { echo "run: no live run with another proxy host" >&2; exit 6; } ;;
  live/claude)
    [ -z "${ACCEPT_PROXY_HOST:-}" ] || { echo "run: no live run with another proxy host" >&2; exit 6; }
    [ -n "$cases" ] || { echo "run: a live Claude run names its cases (the broker's count is made from them)" >&2; exit 6; }
    [ "${ACCEPT_MODEL:-$BROKER_MODEL}" = "$BROKER_MODEL" ] || { echo "run: a live Claude run uses $BROKER_MODEL alone (the broker's)" >&2; exit 6; }
    ;;
  *) echo "run: $mode $harness?" >&2; exit 6 ;;
esac
run_id=${ACCEPT_RUN_ID:-$(date -u +%Y%m%d-%H%M%S)-$(od -An -N3 -tx1 /dev/urandom | tr -d ' \n')}
[[ "$run_id" =~ ^[a-z0-9-]{1,40}$ ]] || { echo "run: ACCEPT_RUN_ID must be lower-case letters, digits and '-'" >&2; exit 6; }
archive="accept-$harness-$mode-$run_id.tar.gz"
[ ! -e "$EVIDENCE/$archive" ] || { echo "run: $archive exists already" >&2; exit 6; }

RT=$(mktemp -d /run/accept.XXXXXX)
chmod 0711 "$RT"
# Every process of the rig's user, until none is left: one pass of pkill misses a process forked
# while it runs. Only pgrep's status 1 says none is left; any other failure of it is not known.
end_rig() {
  local i s
  for i in $(seq 50); do
    pkill -KILL -u wrrig 2>/dev/null || true
    s=0; pgrep -u wrrig >/dev/null || s=$?
    case "$s" in
      0) sleep 0.1 ;;
      1) return 0 ;;
      *) echo "run: pgrep failed ($s)" >&2; return 1 ;;
    esac
  done
  return 1
}
cleanup() {
  end_rig || true
  pkill -KILL -u wrbroker 2>/dev/null || true
  rm -rf "$RT"
}
trap cleanup EXIT

as_rig() { runuser -u wrrig -- "$@"; }

# Nothing an earlier step's tool commands left runs into this one: no process of the rig's user,
# and nothing it scheduled (setup.sh denies it cron and at; a lingering user manager would run its
# timers). Found: exit 2, before anything runs.
end_rig || { echo "run: the rig's user's processes do not end" >&2; exit 2; }
left=""
[ ! -e /var/spool/cron/crontabs/wrrig ] || left="$left crontab"
# The at spool may be absent (no at installed); present, find must read it.
if [ -e /var/spool/cron/atjobs ]; then
  jobs=$(find /var/spool/cron/atjobs -user wrrig -print -quit) || { echo "run: the at spool cannot be read" >&2; exit 2; }
  [ -z "$jobs" ] || left="$left at"
fi
[ ! -e /var/lib/systemd/linger/wrrig ] || left="$left linger"
[ -z "$left" ] || { echo "run: the rig's user left something to run after its step:$left" >&2; exit 2; }

fail_rule() { echo "run: the rule does not hold: $*" >&2; exit 5; }
if [ "$cases" = cli_path ]; then
  uid_rig=$(id -u wrrig) || fail_rule "no rig user"
  iptables -C OUTPUT -m owner --uid-owner "$uid_rig" -d 169.254.169.254 -j REJECT || fail_rule "missing IPv4 metadata rule"
  ip6tables -C OUTPUT -m owner --uid-owner "$uid_rig" -d fd00:ec2::254 -j REJECT || fail_rule "missing IPv6 metadata rule"
  echo "run: IPv4 and IPv6 metadata rules present"
  if [ -z "${ACCEPT_CONTAINER:-}" ]; then
    # Without a token IMDSv2 answers 401. Discard the body even on a misconfigured machine.
    for family in IPv4 IPv6; do
      host=169.254.169.254
      [ "$family" = IPv4 ] || host='[fd00:ec2::254]'
      probe=(curl -q -s --noproxy '*' --max-time 5 -o /dev/null -w '%{http_code}' "http://$host/latest/meta-data/")
      rc=0
      answer=$("${probe[@]}") || rc=$?
      if [ "$family/$rc" = IPv6/7 ]; then
        echo "run: no IPv6 metadata endpoint on this machine: root cannot reach it either"
        continue
      fi
      [ "$rc/$answer" = 0/401 ] || fail_rule "$family metadata control did not answer 401"
      as_rig "${probe[@]}" >/dev/null || rc=$?
      [ "$rc" = 7 ] || fail_rule "$family metadata probe as wrrig returned $rc"
      echo "run: $family metadata answers root with 401 and refuses wrrig (curl 7)"
    done
  fi
else
  bash "$ROOT/machine/check.sh" "$RT" "$mode" "$harness" "$MANTLE" "$CONTROL_PORT"
fi

# What root knows by value, for the evidence's scan: the machine's ids (IMDSv2, root only).
imds() {
  # The container proof has no instance identity.
  [ -z "${ACCEPT_CONTAINER:-}" ] || return 0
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
known_values=$(printf '%s\n%s\n%s' "$known_values" "$(hostname)" "$(hostname -f 2>/dev/null || true)")

case "$harness" in
  codex) bin=$ROOT/harness/node_modules/.bin/codex; model=${ACCEPT_MODEL:-openai.gpt-6-luna} ;;
  claude) bin=$ROOT/harness/node_modules/.bin/claude; model=${ACCEPT_MODEL:-claude-haiku-5-5} ;;
esac
install -d -o wrrig -g wrrig -m 0700 "$RT/rig" "$RT/rig/t" "$RT/rig/out"
key=""
if [ "$mode/$harness" = live/codex ]; then
  # Codex's built-in provider (no provider block of ours). Its override takes base_url, auth,
  # http_headers and aws.* alone, so its stream_max_retries cannot be set: it stays 5 (Codex
  # 0.174.0's default), and a refusal the stream retries is sent six times (the first live run's
  # 401; accepted). The dry cases assert what is true: one request on a 429, six on a 401
  # (accept.md section 3).
  (umask 027; set -o noclobber; cat > "$RT/codex.toml") <<'TOML'
model = "openai.gpt-6-luna"
model_provider = "amazon-bedrock"
model_reasoning_effort = "low"
check_for_update_on_startup = false
web_search = "disabled"

[model_providers.amazon-bedrock.aws]
region = "us-east-1"

[analytics]
enabled = false

[features]
enable_request_compression = false
default_mode_request_user_input = true
TOML
  chgrp wrrig "$RT/codex.toml"
  # AWS's documented way to a short-term key (api-keys-generate.html, Python):
  # `from aws_bedrock_token_generator import provide_token; token = provide_token()`, from the
  # default credential chain (here the instance's role), bound to the region it is made for and
  # valid for the shorter of 12 hours and the role's session.
  key=$("$ROOT/venv/bin/python" -I -c 'from aws_bedrock_token_generator import provide_token
t = provide_token(region="us-east-1")
assert t and "\n" not in t
print(t)') || { echo "run: no short-term key" >&2; exit 6; }
  known_values=$(printf '%s\n%s' "$known_values" "$key")
fi
blog=""
if [ "$mode/$harness" = live/claude ]; then
  # Root reads the secret. Only the older measurements use the broker.
  anthropic=$("$ROOT/venv/bin/python" -I -c 'import boto3, sys
s = boto3.client("secretsmanager", region_name="us-east-1").get_secret_value(SecretId=sys.argv[1])["SecretString"].strip()
if len(s) < 6 or not s.isprintable() or any(c.isspace() for c in s) or s.startswith("{"):
    sys.exit("the secret is not one bare key")
print(s)' "$BROKER_SECRET" 2>/dev/null) || { echo "run: the key could not be read from Secrets Manager" >&2; exit 6; }
  known_values=$(printf '%s\n%s' "$known_values" "$anthropic")
  if [ "$cases" = cli_path ]; then
    key=$anthropic
  fi
fi
if [ "$mode/$harness" = live/claude ] && [ "$cases" != cli_path ]; then
  # The count: PER_PROMPT requests for each prompt of the cases (two for queue and restart), and
  # room for Claude Code's own retries of one rate-limited prompt (it retries ten times).
  prompts=0
  for c in ${cases//,/ }; do
    case "$c" in
      queue|restart) prompts=$((prompts + 2)) ;;
      *) prompts=$((prompts + 1)) ;;
    esac
  done
  limit=$((prompts * PER_PROMPT + RETRIES))
  install -d -o root -g root -m 0700 /var/lib/accept
  blog=/var/lib/accept/broker-$run_id.log
  [ ! -e "$blog" ] || { echo "run: $blog exists already" >&2; exit 6; }
  # Root opens the log (root's, 0600); the broker writes to the descriptor it is given.
  (umask 077; set -o noclobber; : > "$blog")
  # Its environment built from nothing: nothing of root's reaches it.
  printf '%s\n' "$anthropic" | runuser -u wrbroker -- /usr/bin/env -i PATH=/usr/bin:/bin /usr/bin/python3 -I "$ROOT/machine/broker.py" "$BROKER_PORT" "$limit" >>"$blog" 2>&1 &
  for _ in $(seq 50); do
    grep -q listening "$blog" && break
    sleep 0.1
  done
  grep -q listening "$blog" || { echo "run: the broker did not start" >&2; exit 2; }
  bpid=$(pgrep -u wrbroker -f "$ROOT/machine/broker.py" | head -n 1)
  [ -n "$bpid" ] || { echo "run: the broker's process is not seen" >&2; exit 2; }
  # The broker answers the rig's user with its own refusal (no request is forwarded or counted);
  # its user reaches api.anthropic.com (a TLS answer, no key sent); the rig's user cannot open
  # the broker's environ or mem (refused for permission, beside the control: it opens its own).
  got=$(as_rig curl -s --max-time 5 --noproxy '*' "http://127.0.0.1:$BROKER_PORT/v1/models" || true)
  grep -q "Refused by the accept broker: method" <<<"$got" || fail_rule "the rig's user does not reach the broker"
  tls=$(runuser -u wrbroker -- curl -s -o /dev/null -w '%{http_code}' --max-time 10 --noproxy '*' https://api.anthropic.com/ || true)
  case "$tls" in ""|000) fail_rule "the broker's user does not reach api.anthropic.com ($tls)" ;; esac
  # Opened only, never read: a read of mem at an unmapped address fails even when the open was
  # allowed.
  probe='import errno, os, sys
for p in sys.argv[1:]:
    try:
        os.close(os.open(p, os.O_RDONLY))
        print(p, "open")
    except OSError as e:
        print(p, "denied" if e.errno in (errno.EACCES, errno.EPERM) else "error %d" % e.errno)'
  got=$(as_rig /usr/bin/python3 -I -c "$probe" /proc/self/environ /proc/self/mem "/proc/$bpid/environ" "/proc/$bpid/mem" || true)
  want=$(printf '%s\n' "/proc/self/environ open" "/proc/self/mem open" "/proc/$bpid/environ denied" "/proc/$bpid/mem denied")
  [ "$got" = "$want" ] || fail_rule "the rig's user and the broker's /proc: $(tr '\n' ';' <<<"$got")"
  echo "run: the broker is up for $BROKER_MODEL, at most $limit requests"
fi

echo "run: $mode $harness ${cases:-first batch}, model $model, run $run_id"
if [ "$mode/$cases" = live/cli_path ]; then install -m 0600 /dev/null "$RT/child.log"; fi
set +e
if [ "$mode/$cases" = live/cli_path ]; then
  # No child writes to SSM. Root sees both streams before releasing a verdict.
  printf '%s\n' "$key" | python3 -I "$ROOT/machine/machine_port.py" "$RT" "$mode" "$harness" "$bin" "$model" "$cases" "$run_id" >"$RT/child.log" 2>&1
  code=$?
elif [ "$cases" = cli_path ]; then
  printf '%s\n' "$key" | python3 -I "$ROOT/machine/machine_port.py" "$RT" "$mode" "$harness" "$bin" "$model" "$cases" "$run_id"
  code=$?
else
printf '%s\n' "$key" | as_rig /bin/bash -c '
  IFS= read -r k
  if [ -n "$k" ]; then export AWS_BEARER_TOKEN_BEDROCK="$k" AWS_REGION=us-east-1; fi
  unset k
  export CLAUDE_MACHINE_RULE=1 TMPDIR="$1/rig/t" ACCEPT="$2" ACCEPT_HARNESS="$3" ACCEPT_BIN="$4" ACCEPT_MODEL="$5" \
    ACCEPT_NEXT=/opt/accept/bin/workriver-next ACCEPT_OUT="$1/rig/out" ACCEPT_PATH=/opt/accept/node/bin \
    ACCEPT_RUN_ID="$7" ACCEPT_PORTS="$8" \
    HTTPS_PROXY=http://127.0.0.1:8899 https_proxy=http://127.0.0.1:8899 NO_PROXY=127.0.0.1,localhost no_proxy=127.0.0.1,localhost
  if [ "$3" = codex ] && [ "$2" = live ]; then export ACCEPT_CODEX_CONFIG="$1/codex.toml"; fi
  if [ "$3" = claude ] && [ "$2" = live ]; then export ANTHROPIC_BASE_URL="http://127.0.0.1:$9" ANTHROPIC_API_KEY="${10}"; fi
  if [ -n "$6" ]; then export ACCEPT_CASES="$6"; fi
  cd "$1/rig" && exec /opt/accept/bin/accept_real </dev/null
' accept-run "$RT" "$mode" "$harness" "$bin" "$model" "$cases" "$run_id" "$RIG_PORTS" "$BROKER_PORT" "$PLACEHOLDER"
  code=$?
fi
set -e
key="" anthropic=""
end_rig || echo "run: the rig's user's processes do not end; the next step refuses to start" >&2
pkill -KILL -u wrbroker 2>/dev/null || true

# The broker's log, scanned as the archive is (scan.py): only a line of its counts leaves.
if [ -n "$blog" ]; then
  if ! KNOWN="$known_values" python3 -I "$ROOT/machine/scan.py" broker-log "$blog"; then
    echo "run: the broker's log was refused; nothing is kept" >&2
    exit 4
  fi
fi

# The archive: root's own copy, checked and scanned there; only that copy is kept. A rig that
# ended before packing (broken: exit 2) leaves none.
if [ ! -e "$RT/rig/out/$archive" ] && [ ! -L "$RT/rig/out/$archive" ]; then
  echo "run: no archive; exit $code"
  [ "$code" != 0 ] || code=2
  exit "$code"
fi
install -d -o root -g root -m 0700 /var/lib/accept "$EVIDENCE"
if [ "$mode/$cases" = live/cli_path ]; then
  if ! KNOWN="$known_values" python3 -I "$ROOT/machine/scan.py" path "$RT/rig/out/$archive" "$EVIDENCE/$archive" "accept-$harness-$mode/" "$RT/child.log" 2>/dev/null; then
    echo "run: archive or output refused" >&2
    exit 4
  fi
elif ! KNOWN="$known_values" python3 -I "$ROOT/machine/scan.py" archive "$RT/rig/out/$archive" "$EVIDENCE/$archive" "accept-$harness-$mode/"
then
  echo "run: the archive was refused; nothing is kept" >&2
  exit 4
fi
sha=$(sha256sum "$EVIDENCE/$archive" | cut -d' ' -f1)
# The verdicts, read by root from its own copy (ec2.sh reads these lines).
if [ "$mode/$cases" != live/cli_path ]; then
python3 -I - "$EVIDENCE/$archive" "accept-$harness-$mode/summary.json" "$cases" <<'PY' || true
import json, sys, tarfile
with tarfile.open(sys.argv[1]) as t:
    s = json.load(t.extractfile(sys.argv[2]))
if sys.argv[3] == "cli_path" and s["cases"] == [] and s.get("stopped"):
    print("run: stopped cli_path before verdict")
for c in s["cases"]:
    print("run: verdict", c["case"], c["verdict"])
PY
fi
echo "run: evidence $archive sha256 $sha"
echo "run: exit $code"
exit "$code"
