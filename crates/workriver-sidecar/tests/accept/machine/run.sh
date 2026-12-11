#!/bin/bash
# One run of the acceptance on the throwaway machine (docs/design/next/accept.md; the runbook,
# accept-ec2.md, drives it through ec2.sh), as root, after setup.sh:
#
#   bash /opt/accept/machine/run.sh dry codex|claude [CASES]
#   bash /opt/accept/machine/run.sh live codex [CASES]
#
# CASES: case ids, comma-separated (the rig's first batch when left out). ACCEPT_RUN_ID, when
# set (ec2.sh sets it: lower-case letters, digits, '-'), names this run's archive; else one is
# made. A live Claude run is refused: its key waits for the broker (accept-ec2.md, section 2.2).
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
# - The rule is checked as `wrrig` before anything runs, each refusal beside a control that
#   succeeds, in both address families: loopback outside the rig's ports, an outside address,
#   the metadata service, a name lookup, the proxy's own refusal, one tunnel it allows.
# - The rig's archive is copied by root into a folder only root reads (/var/lib/accept/evidence),
#   opened without following a link and only as a regular file; its members checked (regular
#   files and folders, under the one folder the rig packs, no `..`, no absolute name) and every
#   byte and name scanned there, for the shapes and for what root knows by value (the key, the
#   account and instance ids, the host name). Only that copy leaves (upload.py). A refused
#   archive is deleted and the run exits 4.
# - On every exit: the rig's user's processes ended, the runtime folder removed.
#
# Exit: the rig's (0 every case passed, 1 a FAIL, 2 broken, 3 STOPPED), 4 refused evidence, 5
# the rule does not hold, 6 refused here.
set -euo pipefail

ROOT=/opt/accept
PROXY=http://127.0.0.1:8899
RIG_PORTS=47900-47999
CONTROL_PORT=47899
# The host the proxy opens (setup.sh): another only for the bundle's proof in a container.
MANTLE=${ACCEPT_PROXY_HOST:-bedrock-mantle.us-east-1.api.aws}
EVIDENCE=/var/lib/accept/evidence
mode=${1:?dry or live}
harness=${2:?codex or claude}
cases=${3:-}
[ "$(id -u)" = 0 ] || { echo "run: as root" >&2; exit 6; }
case "$mode/$harness" in
  dry/codex|dry/claude) ;;
  live/codex) [ -z "${ACCEPT_PROXY_HOST:-}" ] || { echo "run: no live run with another proxy host" >&2; exit 6; } ;;
  live/claude) echo "run: a live Claude run waits for its key broker (accept-ec2.md, section 2.2)" >&2; exit 6 ;;
  *) echo "run: $mode $harness?" >&2; exit 6 ;;
esac
run_id=${ACCEPT_RUN_ID:-$(date -u +%Y%m%d-%H%M%S)-$(od -An -N3 -tx1 /dev/urandom | tr -d ' \n')}
[[ "$run_id" =~ ^[a-z0-9-]{1,40}$ ]] || { echo "run: ACCEPT_RUN_ID must be lower-case letters, digits and '-'" >&2; exit 6; }
archive="accept-$harness-$mode-$run_id.tar.gz"
[ ! -e "$EVIDENCE/$archive" ] || { echo "run: $archive exists already" >&2; exit 6; }

RT=$(mktemp -d /run/accept.XXXXXX)
chmod 0711 "$RT"
control_pids=()
cleanup() {
  for p in "${control_pids[@]}"; do kill "$p" 2>/dev/null || true; done
  pkill -KILL -u wrrig 2>/dev/null || true
  rm -rf "$RT"
}
trap cleanup EXIT

as_rig() { runuser -u wrrig -- "$@"; }

echo "run: checking the rule as wrrig"
fail_rule() { echo "run: the rule does not hold: $*" >&2; exit 5; }
curl_code() { local c=0; "$@" >/dev/null 2>&1 || c=$?; echo "$c"; }
# Controls: root's own listeners on a loopback port outside the rig's range, both families.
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
  [ "$(curl_code curl -s --max-time 5 --noproxy '*' "$url")" = 0 ] || fail_rule "root's control $url does not answer"
  c=$(curl_code as_rig curl -s --max-time 5 --noproxy '*' "$url")
  [ "$c" = 7 ] || fail_rule "wrrig reached root's listener $url (curl $c, 7 expected)"
done
for url in http://192.0.2.1/ "http://[2001:db8::1]/" http://169.254.169.254/latest/meta-data/ "http://[fd00:ec2::254]/latest/meta-data/"; do
  c=$(curl_code as_rig curl -s --max-time 5 --noproxy '*' "$url")
  [ "$c" = 7 ] || fail_rule "wrrig reached $url (curl $c, 7 expected)"
done
getent hosts "$MANTLE" >/dev/null || fail_rule "root's control lookup of $MANTLE failed"
if as_rig getent hosts "$MANTLE" >/dev/null 2>&1; then fail_rule "wrrig looked $MANTLE up"; fi
refusal=$(as_rig curl -sv -o /dev/null --max-time 10 --proxy "$PROXY" https://example.com/ 2>&1 || true)
grep -q "403 Refused by the accept proxy" <<<"$refusal" || fail_rule "the proxy's own refusal was not seen for another host"
tunnel=$(as_rig curl -s -o /dev/null -w '%{http_connect} %{http_code}' --max-time 20 --proxy "$PROXY" "https://$MANTLE/" || true)
case "$tunnel" in "200 000"|"") fail_rule "no tunnel to $MANTLE through the proxy ($tunnel)" ;; "200 "*) ;; *) fail_rule "the tunnel to $MANTLE: $tunnel" ;; esac
for p in "${control_pids[@]}"; do kill "$p" 2>/dev/null || true; done
control_pids=()
echo "run: the rule holds"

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
known_values=$(printf '%s\n%s\n%s' "$known_values" "$(hostname)" "$(hostname -f 2>/dev/null || true)")

case "$harness" in
  codex) bin=$ROOT/harness/node_modules/.bin/codex; model=${ACCEPT_MODEL:-openai.gpt-6-luna} ;;
  claude) bin=$ROOT/harness/node_modules/.bin/claude; model=${ACCEPT_MODEL:-claude-haiku-5-5} ;;
esac
install -d -o wrrig -g wrrig -m 0700 "$RT/rig" "$RT/rig/t" "$RT/rig/out"
key=""
if [ "$mode" = live ]; then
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

echo "run: $mode $harness ${cases:-first batch}, model $model, run $run_id"
set +e
printf '%s\n' "$key" | as_rig /bin/bash -c '
  IFS= read -r k
  if [ -n "$k" ]; then export AWS_BEARER_TOKEN_BEDROCK="$k" AWS_REGION=us-east-1; fi
  unset k
  export CLAUDE_MACHINE_RULE=1 TMPDIR="$1/rig/t" ACCEPT="$2" ACCEPT_HARNESS="$3" ACCEPT_BIN="$4" ACCEPT_MODEL="$5" \
    ACCEPT_NEXT=/opt/accept/bin/workriver-next ACCEPT_OUT="$1/rig/out" ACCEPT_PATH=/opt/accept/node/bin \
    ACCEPT_RUN_ID="$7" ACCEPT_PORTS="$8" \
    HTTPS_PROXY=http://127.0.0.1:8899 https_proxy=http://127.0.0.1:8899 NO_PROXY=127.0.0.1,localhost no_proxy=127.0.0.1,localhost
  if [ "$3" = codex ] && [ "$2" = live ]; then export ACCEPT_CODEX_CONFIG="$1/codex.toml"; fi
  if [ -n "$6" ]; then export ACCEPT_CASES="$6"; fi
  cd "$1/rig" && exec /opt/accept/bin/accept_real </dev/null
' accept-run "$RT" "$mode" "$harness" "$bin" "$model" "$cases" "$run_id" "$RIG_PORTS"
code=$?
set -e
key=""
pkill -KILL -u wrrig 2>/dev/null || true

# The archive: root's own copy, checked and scanned there; only that copy is kept. A rig that
# ended before packing (broken: exit 2) leaves none.
if [ ! -e "$RT/rig/out/$archive" ] && [ ! -L "$RT/rig/out/$archive" ]; then
  echo "run: no archive; exit $code"
  [ "$code" != 0 ] || code=2
  exit "$code"
fi
install -d -o root -g root -m 0700 /var/lib/accept "$EVIDENCE"
if ! KNOWN="$known_values" python3 -I - "$RT/rig/out/$archive" "$EVIDENCE/$archive" "accept-$harness-$mode/" <<'PY'
import io, os, re, stat, sys, tarfile
src, dst, top = sys.argv[1], sys.argv[2], sys.argv[3]
known = [v for v in os.environ["KNOWN"].split("\n") if len(v) >= 6]
try:
    fd = os.open(src, os.O_RDONLY | os.O_NOFOLLOW)
except OSError as e:
    sys.exit(f"refused: no archive ({e.strerror})")
st = os.fstat(fd)
if not stat.S_ISREG(st.st_mode) or st.st_size > 64 << 20:
    sys.exit("refused: not a regular file of at most 64 MiB")
data = b""
while chunk := os.read(fd, 1 << 20):
    data += chunk
os.close(fd)
out = os.open(dst, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
os.write(out, data)
os.close(out)
shapes = [re.compile(p) for p in (
    rb"(?<![0-9])[0-9]{12}(?![0-9])", rb"sk-ant-[A-Za-z0-9_\-]{6,}", rb"ABSK[A-Za-z0-9+/=]{16,}",
    rb"bedrock-api-key-[A-Za-z0-9+/=_\-]{8,}", rb"\b(AKIA|ASIA)[A-Z0-9]{16}\b",
    rb"\b(i|vol|eni|sg|subnet|vpc|snap|ami|r)-(?:[0-9a-f]{17}|[0-9a-f]{8})\b",
    rb"Bearer\s+[A-Za-z0-9._~+/=\-]{8,}")]
def bad(b):
    for v in known:
        if v.encode() in b:
            return "a value root knows"
    for s in shapes:
        if s.search(b):
            return "a shape: " + s.pattern.decode()[:24]
    return None
try:
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as t:
        for m in t.getmembers():
            n = m.name
            if not (m.isreg() or m.isdir()) or n.startswith("/") or ".." in n.split("/") or not (n + "/").startswith(top):
                raise SystemExit("a member that is not a plain file under " + top)
            why = bad(n.encode())
            if why:
                raise SystemExit("a member's name holds " + why)
            if m.isreg():
                why = bad(t.extractfile(m).read())
                if why:
                    raise SystemExit("a member holds " + why)
except BaseException as e:
    os.unlink(dst)
    sys.exit(f"refused: {e}")
PY
then
  echo "run: the archive was refused; nothing is kept" >&2
  exit 4
fi
sha=$(sha256sum "$EVIDENCE/$archive" | cut -d' ' -f1)
# The verdicts, read by root from its own copy (ec2.sh reads these lines).
python3 -I - "$EVIDENCE/$archive" "accept-$harness-$mode/summary.json" <<'PY' || true
import json, sys, tarfile
with tarfile.open(sys.argv[1]) as t:
    s = json.load(t.extractfile(sys.argv[2]))
for c in s["cases"]:
    print("run: verdict", c["case"], c["verdict"])
PY
echo "run: evidence $archive sha256 $sha"
echo "run: exit $code"
exit "$code"
