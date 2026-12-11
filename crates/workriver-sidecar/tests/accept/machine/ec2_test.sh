#!/bin/bash
# ec2.sh against a stand-in AWS CLI (__fixtures__/aws): no AWS call, no machine. Run by the
# test accept_machine (cargo test -p workriver-sidecar --test accept_machine), or by hand:
#
#   bash crates/workriver-sidecar/tests/accept/machine/ec2_test.sh
#
# It walks one whole run (bundle files made here, create, every step in order, destroy, verify)
# and the refusals: a paid step out of order or twice, Claude's half, another account's role,
# an AWS refusal, a create that lost its answer.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d "${TMPDIR:-/tmp}/ec2_test.XXXXXX")
trap 'rm -rf "$t"' EXIT
mkdir -p "$t/bin"
cp "$here/__fixtures__/aws" "$t/bin/aws"
chmod +x "$t/bin/aws"
export PATH="$t/bin:$PATH" EC2_NAP=0 FAKE_AWS_LOG="$t/log"
unset AWS_PROFILE AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY AWS_SESSION_TOKEN

fail() { echo "ec2_test: FAIL: $*" >&2; exit 1; }
ok() { echo "ec2_test: ok: $*"; }
ec2() { bash "$here/ec2.sh" "$@"; }
refused() {  # refused WHAT ARGS...: ec2.sh must exit nonzero and say WHAT
  local what=$1; shift
  local out; if out=$(ec2 "$@" 2>&1); then fail "not refused: $*"; fi
  grep -q -- "$what" <<<"$out" || fail "refused without '$what': $out"
}
bundle() {  # a bundle of made-up bytes, where `bundle` would put one
  mkdir -p "$1/bundle"
  echo "made-up bundle" > "$1/bundle/accept-bundle-arm64.tar.gz"
  (cd "$1/bundle" && { command -v sha256sum >/dev/null && sha256sum accept-bundle-arm64.tar.gz || shasum -a 256 accept-bundle-arm64.tar.gz; } | cut -d' ' -f1 > accept-bundle-arm64.sha256)
}

# 1. A whole run.
W=$t/run1; export FAKE_AWS_STATE=$t/state1.json
bundle "$W"
refused "waits for its key broker" "$W" create claude
ec2 "$W" create codex >/dev/null
grep -q '^created=1$' "$W/manifest" || fail "no created mark"
grep -q '^instance=i-' "$W/manifest" && grep -q '^volume=vol-' "$W/manifest" && grep -q '^eni=eni-' "$W/manifest" || fail "the instance's parts are not recorded"
grep -q -- '--client-token' "$t/log" || fail "run-instances without a client token"
python3 -I - "$FAKE_AWS_STATE" <<'PY' || fail "the policy is not the decided one"
import json, sys
p = json.load(open(sys.argv[1]))["policy"]
acts = sorted(a for s in p["Statement"] for a in ([s["Action"]] if isinstance(s["Action"], str) else s["Action"]))
assert acts == ["bedrock-mantle:CallWithBearerToken", "bedrock-mantle:CreateInference", "s3:GetObject", "s3:PutObject"], acts
inf = [s for s in p["Statement"] if s["Action"] == "bedrock-mantle:CreateInference"][0]
assert inf["Condition"] == {"StringEquals": {"bedrock-mantle:Model": "openai.gpt-6-luna"}}
assert "secretsmanager" not in json.dumps(p) and "anthropic" not in json.dumps(p).lower()
get = [s for s in p["Statement"] if s["Action"] == "s3:GetObject"][0]
assert get["Resource"].endswith("/bundle/accept-bundle-arm64.tar.gz")
PY
ok "create: everything recorded, the client token, the policy (one model, no secret, no Get*/List*)"

refused "may not run" "$W" run paid-1
refused "may not run" "$W" run dry-codex
ec2 "$W" run setup >/dev/null
ec2 "$W" run dry-codex >/dev/null
ec2 "$W" run dry-claude >/dev/null
out=$(ec2 "$W" run paid-1)
grep -q "paid-1: passed" <<<"$out" || fail "paid-1 did not pass: $out"
grep -q "may run next: paid-2" <<<"$out" || fail "paid-2 is not offered next: $out"
refused "runs once" "$W" run paid-1
[ -f "$W/out/accept-codex-live-$(sed -n 's/^run=//p' "$W/manifest")-paid-1.tar.gz" ] || fail "paid-1's archive is not collected under its own name"
ok "steps: order enforced, a paid step once, its archive collected under its own name"

FAKE_VERDICTS=own_cli=FAIL ec2 "$W" run paid-2 >/dev/null || true
grep -q '^verdict.own_cli=FAIL$' "$W/steps/paid-2.rec" || fail "paid-2's FAIL is not recorded"
grep -q '^collected=yes$' "$W/steps/paid-2.rec" || fail "a failed step's archive is not collected"
ec2 "$W" run paid-3 >/dev/null
ec2 "$W" run paid-4 >/dev/null
ok "a FAIL in own_cli is a finding: collected, and paid-3 follows"

ec2 "$W" status | grep -q "paid-4: Success" || fail "status"
ec2 "$W" destroy >/dev/null
ec2 "$W" verify >/dev/null
grep -q '^verified=' "$W/manifest" || fail "not verified"
ec2 "$W" destroy >/dev/null
ok "destroy, verify, and destroy again over what is gone"

# 2. Nothing of another run is touched: a role of the same name, another run's tag.
W=$t/run2; export FAKE_AWS_STATE=$t/state2.json
bundle "$W"
ec2 "$W" create codex >/dev/null
run=$(sed -n 's/^run=//p' "$W/manifest")
python3 -I - "$FAKE_AWS_STATE" "wr-accept-$run" <<'PY'
import json, sys
s = json.load(open(sys.argv[1])); s["roles"][sys.argv[2]]["tag"] = "another-run"; json.dump(s, open(sys.argv[1], "w"))
PY
refused "does not carry wr-accept=$run: not touched" "$W" destroy
python3 -I - "$FAKE_AWS_STATE" "wr-accept-$run" <<'PY'
import json, sys
s = json.load(open(sys.argv[1])); assert sys.argv[2] in s["roles"], "the role was deleted"
PY
ok "a role without the run's tag is not touched"

# 3. An AWS refusal stops the script; a lost answer of run-instances is recovered by the token.
W=$t/run3; export FAKE_AWS_STATE=$t/state3.json
bundle "$W"
FAKE_FAIL="iam create-role=AccessDenied" refused "refused by AWS" "$W" create codex
ec2 "$W" create codex >/dev/null
grep -q '^created=1$' "$W/manifest" || fail "the create did not resume"
W=$t/run4; export FAKE_AWS_STATE=$t/state4.json
bundle "$W"
FAKE_FAIL="ec2 run-instances=InvalidParameterValue) Invalid IAM Instance Profile name" ec2 "$W" create codex >/dev/null
[ "$(grep -c '^ec2 run-instances' "$t/log")" -ge 3 ] || fail "run-instances was not tried again"
ok "a refusal stops; a create resumes from its manifest; the profile's delay is waited out"

# 4. Another account's credentials: refused before anything.
W=$t/run1
sed -i.bak 's/^account=.*/account=444455556666/' "$W/manifest"
refused "another account" "$W" status
ok "another account is refused"
echo "ec2_test: all passed"
