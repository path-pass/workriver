#!/bin/bash
# One run of the acceptance on the throwaway machine (docs/design/next/accept.md, B and C), as
# root, after setup.sh:
#
#   sudo bash /opt/accept/machine/run.sh dry codex|claude [CASES]
#   sudo bash /opt/accept/machine/run.sh live codex|claude [CASES]
#
# Only HTTPS_PROXY is set: both models are reached over https, and the daemon, its sidecars and
# the rig speak plain http on 127.0.0.1, which no proxy variable then touches.
#
# CASES: case ids, comma-separated (the rig's first batch when left out). A live run needs, in
# root's environment:
# - Claude: ACCEPT_SECRET_ID (the Secrets Manager secret holding the Anthropic key) and
#   ACCEPT_SECRET_REGION; ACCEPT_SECRET_FIELD when the secret is JSON (the key's field), else
#   its value is the key alone; ACCEPT_MODEL (default claude-haiku-5-5).
# - Codex: nothing: the short-term Bedrock key is made here from the instance's role, for
#   us-east-1; ACCEPT_MODEL (default openai.gpt-6-luna).
#
# Root reads the secret or makes the key (only root reaches the metadata service: the rule),
# writes it to a file only `accept` can read, which the rig's wrapper reads into its environment
# and removes before the rig starts. No key is ever an argument of a process or printed. The
# rule is checked as `accept` before anything runs: a direct connection refused, a name lookup
# failing, the metadata service refused, the proxy refusing another host. The evidence tarball
# is left in /home/accept/out (run.sh prints its path); the rig's exit code is this script's.
set -euo pipefail

ROOT=/opt/accept
PROXY=http://127.0.0.1:8899
mode=${1:?dry or live}
harness=${2:?codex or claude}
cases=${3:-}
[ "$(id -u)" = 0 ] || { echo "run: as root" >&2; exit 2; }
case "$mode/$harness" in dry/codex|dry/claude|live/codex|live/claude) ;; *) echo "run: $mode $harness?" >&2; exit 2 ;; esac

as_accept() { sudo -u accept -H -- "$@"; }

echo "run: checking the rule as accept"
code() { as_accept /usr/bin/curl -s -o /dev/null --max-time 5 --noproxy '*' "$1" || echo $?; }
direct=$(code http://192.0.2.1/); lookup=$(code http://wr-accept-rule.invalid/); meta=$(code http://169.254.169.254/latest/meta-data/)
[ "$direct" = 7 ] && [ "$lookup" = 6 ] && [ "$meta" = 7 ] || { echo "run: the rule does not hold: direct $direct (7), lookup $lookup (6), metadata $meta (7)" >&2; exit 2; }
other=$(as_accept /usr/bin/curl -s -o /dev/null -w '%{http_code}' --max-time 10 --proxy "$PROXY" https://example.com/ || true)
[ "$other" != 200 ] || { echo "run: the proxy let another host through" >&2; exit 2; }

if [ "$mode" = live ]; then
  case "$harness" in codex) host=bedrock-mantle.us-east-1.api.aws ;; claude) host=api.anthropic.com ;; esac
  through=$(as_accept /usr/bin/curl -s -o /dev/null -w '%{http_code}' --max-time 15 --proxy "$PROXY" "https://$host/" || true)
  case "$through" in ""|000) echo "run: the proxy does not reach $host" >&2; exit 2 ;; esac
fi

home=/home/accept
envfile=$home/.accept-env
rm -f "$envfile"
install -o accept -g accept -m 600 /dev/null "$envfile"
case "$harness" in
  codex) bin=$ROOT/harness/node_modules/.bin/codex; model=${ACCEPT_MODEL:-openai.gpt-6-luna} ;;
  claude) bin=$ROOT/harness/node_modules/.bin/claude; model=${ACCEPT_MODEL:-claude-haiku-5-5} ;;
esac
if [ "$mode" = live ]; then
  case "$harness" in
    claude)
      : "${ACCEPT_SECRET_ID:?the secret's id}" "${ACCEPT_SECRET_REGION:?the secret's region}"
      ACCEPT_SECRET_ID=$ACCEPT_SECRET_ID ACCEPT_SECRET_REGION=$ACCEPT_SECRET_REGION ACCEPT_SECRET_FIELD=${ACCEPT_SECRET_FIELD:-} \
        "$ROOT/venv/bin/python" - "$envfile" <<'PY'
import json, os, sys, boto3
v = boto3.client("secretsmanager", region_name=os.environ["ACCEPT_SECRET_REGION"]).get_secret_value(SecretId=os.environ["ACCEPT_SECRET_ID"])["SecretString"]
field = os.environ["ACCEPT_SECRET_FIELD"]
v = (json.loads(v)[field] if field else v).strip()
if not v or "\n" in v or "'" in v:
    sys.exit("run: the secret is not one key")
open(sys.argv[1], "w").write("ANTHROPIC_API_KEY='%s'\n" % v)
PY
      ;;
    codex)
      # AWS's documented way to a short-term key (api-keys-generate.html, Python):
      # `from aws_bedrock_token_generator import provide_token; token = provide_token()`, from
      # the default credential chain (here the instance's role), bound to the region it is made
      # for and valid for the shorter of 12 hours and the role's session.
      AWS_REGION=us-east-1 "$ROOT/venv/bin/python" - "$envfile" <<'PY'
import sys
from aws_bedrock_token_generator import provide_token
t = provide_token(region="us-east-1")
if not t or "'" in t:
    sys.exit("run: no token")
open(sys.argv[1], "w").write("AWS_BEARER_TOKEN_BEDROCK='%s'\nAWS_REGION='us-east-1'\n" % t)
PY
      cat > "$home/codex.toml" <<'TOML'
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
      chown accept "$home/codex.toml"
      ;;
  esac
fi

install -d -o accept -g accept -m 700 "$home/t" "$home/out"
echo "run: $mode $harness ${cases:-first batch}, model $model"
set +e
as_accept /bin/bash -c '
  set -a; . "$1"; set +a; rm -f "$1"
  export CLAUDE_MACHINE_RULE=1 TMPDIR="$2/t" ACCEPT="$3" ACCEPT_HARNESS="$4" ACCEPT_BIN="$5" ACCEPT_MODEL="$6" \
    ACCEPT_NEXT=/opt/accept/bin/workriver-next ACCEPT_OUT="$2/out" ACCEPT_PATH=/opt/accept/node/bin \
    HTTPS_PROXY=http://127.0.0.1:8899 https_proxy=http://127.0.0.1:8899 NO_PROXY=127.0.0.1,localhost no_proxy=127.0.0.1,localhost
  [ "$4" = codex ] && [ "$3" = live ] && export ACCEPT_CODEX_CONFIG="$2/codex.toml"
  [ -n "$7" ] && export ACCEPT_CASES="$7"
  exec /opt/accept/bin/accept_real
' accept-run "$envfile" "$home" "$mode" "$harness" "$bin" "$model" "$cases"
code=$?
set -e
rm -f "$envfile"
echo "run: exit $code; evidence in $home/out"
ls -l "$home/out"
exit $code
