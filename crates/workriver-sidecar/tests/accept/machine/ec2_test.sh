#!/bin/bash
# ec2.sh against a stand-in AWS CLI (__fixtures__/aws): no AWS call, no machine. Run by the
# test accept_machine (cargo test -p workriver-sidecar --features rig-tests --test accept_machine), or by hand:
#
#   bash crates/workriver-sidecar/tests/accept/machine/ec2_test.sh
#
# It walks one whole run of each mode (bundle files made here, create, every step in order,
# destroy, verify) and the refusals: a paid step out of order or twice, another mode's step,
# another account's role, an AWS refusal, a create that lost its answer, a secret that is not the
# one (another region, a key of its own, none); and the signin mode's run.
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
  if grep -q '^remote exit:' <<<"$out"; then fail "remote exit on refusal: $out"; fi
  grep -q -- "$what" <<<"$out" || fail "refused without '$what': $out"
}
bundle() {  # a bundle of made-up bytes, where `bundle` would put one
  mkdir -p "$1/bundle"
  echo "made-up bundle" > "$1/bundle/accept-bundle-arm64.tar.gz"
  (cd "$1/bundle" && if command -v sha256sum >/dev/null; then sha256sum accept-bundle-arm64.tar.gz; else shasum -a 256 accept-bundle-arm64.tar.gz; fi | cut -d' ' -f1 > accept-bundle-arm64.sha256)
  # As container.sh leaves it when the proof passed (unproved: give a second argument; the
  # signin mode's proof alone: `signin`).
  case "${2:-}" in
    "") cp "$1/bundle/accept-bundle-arm64.sha256" "$1/bundle/accept-bundle-arm64.proved" ;;
    signin) cp "$1/bundle/accept-bundle-arm64.sha256" "$1/bundle/accept-bundle-arm64.proved-signin" ;;
  esac
}

# The whole path uses the same proof and role, with its own setup and steps.
whole_path() (
  h=$1 result=$2
  W=$t/path-$h-$result
  export FAKE_AWS_STATE=$W.json FAKE_AWS_LOG=$W.log
  bundle "$W" signin
  refused "has not passed its proof" "$W" create "path-$h"
  bundle "$W"
  ec2 "$W" create "path-$h" >/dev/null
  run=$(sed -n 's/^run=//p' "$W/manifest")
  if [ "$h" = claude ]; then
    grep -q '^secretsmanager describe-secret ' "$W.log" || fail "no secret description"
    grep -q 'secretsmanager:GetSecretValue' "$W.log" || fail "no key in the role"
    if grep -q 'bedrock-mantle:' "$W.log"; then fail "Bedrock on the Claude role"; fi
  else
    grep -q 'bedrock-mantle:CreateInference' "$W.log" || fail "no inference grant"
    if grep -q secretsmanager "$W.log"; then fail "Codex touched the secret"; fi
  fi
  refused "no step" "$W" run paid-1
  refused "may not run" "$W" run rehearse
  ec2 "$W" run setup >/dev/null
  refused "may not run" "$W" run live
  grep -F -- "--comment wr-accept $run setup " "$W.log" | grep -Fq '"bash /opt/accept/machine/setup.sh path"' || fail "wrong setup"
  steps="rehearse live"
  if [ "$result" = FAIL ]; then steps=rehearse; fi
  for step in $steps; do
    mode=dry verdict=PASS
    if [ "$step" = live ]; then mode=live; verdict=$result; fi
    if [ "$result" = FAIL ]; then verdict=FAIL; fi
    if [ "$verdict" = interrupt ]; then
      FAKE_FAIL='ssm get-command-invocation=Interrupt' refused 'cannot be read' "$W" run live
      grep -q '^command=' "$W/steps/live.rec" || fail "lost the command id on interrupt"
    else
      out=$(FAKE_VERDICTS="cli_path=$verdict" ec2 "$W" run "$step")
      rec=$W/steps/$step.rec
      grep -qx "verdict.cli_path=$verdict" "$rec" || fail "$out"
      if grep -q '^broken=' "$rec"; then fail "$out"; fi
      if [ "$verdict" = PASS ]; then
        grep -q "$step: passed" <<<"$out" || fail "$out"
      else
        grep -q "$step: not passed" <<<"$out" || fail "$out"
        grep -qx 'code=1' "$rec" || fail "$out"
      fi
      archive=accept-$h-$mode-$run-$step.tar.gz
      grep -F -- "--comment wr-accept $run collect-$step " "$W.log" | grep -Eq "upload.py wr-accept-$run-[0-9a-f]{32} $run $archive " || fail "wrong upload"
      grep '^s3api get-object ' "$W.log" | grep -Fq -- "--key out/$run/$archive " || fail "wrong download"
      [ -f "$W/out/$archive" ] || fail "missing $archive"
    fi
    grep -F -- "--comment wr-accept $run $step " "$W.log" | grep -Fq "ACCEPT_RUN_ID=$run-$step bash /opt/accept/machine/run.sh $mode $h cli_path " || fail "wrong $step"
  done
  if [ "$result" = FAIL ]; then
    refused "PASS needed" "$W" run live
  else
    refused "runs once" "$W" run live
  fi
  ec2 "$W" destroy >/dev/null
  ec2 "$W" verify >/dev/null
  ok "path-$h: $result, destroy and verify"
)
whole_path claude PASS
whole_path codex INVALID
whole_path claude FAIL
whole_path codex interrupt

# Build a branch that exists only here. The staged, unstaged and untracked bytes stay here.
build_test() {
  local W FAKE_AWS_STATE FAKE_AWS_LOG
  unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY
  export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
  W=$t/build; export FAKE_AWS_STATE=$t/build.json FAKE_AWS_LOG=$t/build.log
  unset ACCEPT_PAGE ACCEPT_BROWSER ACCEPT_INSTANCE_TYPE ACCEPT_MAX_MIN ACCEPT_SECONDS
  mkdir "$t/repo"; cd "$t/repo"
  git init -q
  printf '%s\n' '[tools]' 'rust = "1.100.0"' 'node = "24"' 'pnpm = "12.18.0"' >mise.toml
  echo committed >file
  # Made-up tracked files, including one at the root, must never enter the archive.
  mkdir nested
  echo skip >.env.example
  echo skip >nested/.env.example
  git add file mise.toml .env.example nested/.env.example
  git -c user.name=test -c user.email=test@example.invalid commit -qm example
  git branch local-only
  for tool in rust node pnpm; do
    git switch -qc "wrong-$tool" local-only
    sed -i.bak "s/^$tool = .*/$tool = \"0\"/" mise.toml
    git -c user.name=test -c user.email=test@example.invalid commit -qm "$tool" mise.toml
  done
  git switch -q local-only
  echo staged >file; git add file; echo changed >file; echo ignored >extra
  # The script lives below the source root. Invoke it from a different repository.
  mkdir rig
  cp "$here/ec2.sh" "$here/proxy.py" rig/
  local here=$PWD/rig
  git init -q "$t/other-repo"
  cd "$t/other-repo"
  ACCEPT_INSTANCE_TYPE=t4g.medium refused ACCEPT_INSTANCE_TYPE "$W" create build
  ACCEPT_PAGE=2 refused ACCEPT_PAGE "$W" create build
  ACCEPT_BROWSER=1 refused ACCEPT_PAGE "$W" create build
  ACCEPT_PAGE=1 ACCEPT_BROWSER=2 refused ACCEPT_BROWSER "$W" create build
  for minutes in 0 29 1441; do ACCEPT_MAX_MIN=$minutes refused ACCEPT_MAX_MIN "$W" create build; done
  [ ! -e "$FAKE_AWS_LOG" ] || fail "invalid launch reached AWS"
  ec2 "$W" create build >/dev/null
  python3 -I - "$FAKE_AWS_STATE" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
a = s["launch"]
assert len(s["instances"]) == 1 and a["instance-type"] == "c7g.xlarge" and a["user-data"].endswith("+240")
assert json.loads(a["block-device-mappings"])[0]["Ebs"] == dict(VolumeSize=64, VolumeType="gp3", Encrypted=True, DeleteOnTermination=True)
assert "key-name" not in a and len(a["tag-specifications"]) == 3
assert "nodejs.org" not in s["scripts"][0] and "pnpm" not in s["scripts"][0]
assert " -p ProtectHome=read-only " in s["scripts"][0], "build unit missing -p ProtectHome=read-only"
assert 'tempfile.TemporaryFile(dir="/home/wrbuild")' in s["scripts"][0], "setup must probe the build home itself"
assert 'sys.exit("home writable")' in s["scripts"][0]
p = {r["Sid"]: r for r in s["policy"]["Statement"]}
assert set(p) == {"TheAgent", "TheBundle", "TheEvidence"}
assert p["TheBundle"]["Resource"] == "arn:aws:s3:::" + next(iter(s["buckets"])) + "/source.tar.gz"
assert p["TheBundle"]["Action"] == "s3:GetObject" and p["TheEvidence"]["Action"] == "s3:PutObject"
PY
  refused "put a commit" "$W" run -- true
  refused "no such commit" "$W" put unknown
  refused "rust 1.100.0" "$W" put wrong-rust
  n=$(wc -l <"$FAKE_AWS_LOG")
  ec2 "$W" put local-only >/dev/null
  [ "$(tar -xOzf "$W/source.tar.gz" file)" = committed ] || fail "not the commit"
  [ "$(tar -tzf "$W/source.tar.gz" | grep -v '/$')" = $'file\nmise.toml' ] || fail "unexpected archive contents"
  refused "run --" "$W" run setup
  for seconds in 0 86401; do ACCEPT_SECONDS=$seconds refused ACCEPT_SECONDS "$W" run -- true; done
  refused relative "$W" fetch ""
  refused relative "$W" fetch file other
  ACCEPT_SECONDS=16000 refused "ends before" "$W" run -- true
  refused relative "$W" fetch ../other
  refused relative "$W" fetch /absolute
  arg=$'a b\\c\n"quote" $HOME ;&'
  rc=0
  out=$(FAKE_EXIT=2 ACCEPT_SECONDS=19 ec2 "$W" run -- printf '%s' "$arg" "") || rc=$?
  [ "$rc" = 2 ] || fail "remote exit code: $rc"
  grep -qx 'remote exit: 2' <<<"$out" || fail "remote exit 2: $rc, $out"
  python3 -I -c 'import sys,json; assert json.load(open(sys.argv[1])) == ["printf", "%s", sys.argv[2], ""]' "$W"/out/*.log "$arg"
  out=$(ec2 "$W" run -- cargo test --locked -p workriver-sidecar)
  grep -qx 'remote exit: 0' <<<"$out" || fail "remote success: $out"
  [ "$(find "$W/out" -name '*.log' | wc -l)" -eq 2 ] || fail "lost a run"
  FAKE_STATUS=Failed refused "incomplete result" "$W" run -- true
  FAKE_STATUS=Success FAKE_EXIT=1 refused "incomplete result" "$W" run -- false
  FAKE_STATUS=Cancelled FAKE_EXIT=1 refused "incomplete result" "$W" run -- false
  FAKE_EXIT=01 refused "incomplete result" "$W" run -- false
  FAKE_BAD_SHA=1 refused "incomplete result" "$W" run -- true
  FAKE_EXIT=256 refused "incomplete result" "$W" run -- false
  ec2 "$W" fetch results >/dev/null
  grep -qx 'tar: socket ignored' "$W"/steps/fetch-*.out || fail "no tar warning in step output"
  if tail -n +"$((n + 1))" "$FAKE_AWS_LOG" | grep -E '^(iam list-.*-tags|ec2 describe-(instances|security-groups)|s3api get-bucket-tagging) '; then
    fail "put, run or fetch read tags"
  fi
  ec2 "$W" fetch result.txt >/dev/null
  [ "$(cat "$W"/open/*/results/one)" = ok ] && [ "$(cat "$W"/open/*/result.txt)" = ok ] || fail "fetch"
  FAKE_CORRUPT=1 refused "digest mismatch" "$W" fetch changed
  FAKE_PUT_FAIL=1 refused "put failed" "$W" put HEAD
  refused "put a commit" "$W" run -- true
  ec2 "$W" destroy >/dev/null
  ec2 "$W" verify >/dev/null
  refused "create build first" "$W" put HEAD
  grep -Eq 'secretsmanager|bedrock|authorize-security-group-ingress|attach-role-policy' "$FAKE_AWS_LOG" && fail "unexpected grant"
  ok "build: commit only, no page, argv, separate logs, remote exit distinct from refusal, fetch file and tree, bad digest, failed put, destroy and verify"

  W=$t/page; export FAKE_AWS_STATE=$t/page.json
  mkdir -p "$W"; echo mode=codex >"$W/manifest"
  echo created=1 >>"$W/manifest"
  refused "create build first" "$W" put HEAD
  rm "$W/manifest"
  ACCEPT_PAGE=1 ACCEPT_INSTANCE_TYPE=c7g.2xlarge ACCEPT_MAX_MIN=90 FAKE_BEHAVIOUR=stop refused "not terminate" "$W" create build
  FAKE_TIMER='USEC=1' refused "wrong shutdown timer" "$W" create build
  FAKE_TIMER=$'USEC=1999999999000000\nMODE=poweroff\nnow 1900000000' refused "wrong shutdown timer" "$W" create build
  [ ! -e "$W/steps/build-setup.rec" ] || fail "setup before timer check"
  refused "create build first" "$W" put HEAD
  FAKE_SETUP_FAIL=1 refused "build setup failed: .*destroy now" "$W" create build
  ec2 "$W" create build >/dev/null
  refused "different pnpm pin" "$W" put wrong-pnpm
  refused "different node pin" "$W" put wrong-node
  ec2 "$W" put HEAD >/dev/null
  python3 -I - "$FAKE_AWS_STATE" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
assert s["launch"]["user-data"].endswith("+90") and s["launch"]["instance-type"] == "c7g.2xlarge"
assert "node-v24.16.0" in s["scripts"][0] and "pnpm@12.18.0" in s["scripts"][0]
assert "pnpm install --frozen-lockfile" in s["scripts"][-1]
assert all("browser.sha256" not in cmd and "playwright" not in cmd.lower() and "storage.googleapis.com" not in cmd for cmd in s["scripts"])
PY
  ok "build: terminate and timer checked, resumed type and lifetime, optional page pins"
  W=$t/browser; export FAKE_AWS_STATE=$t/browser.json
  ACCEPT_PAGE=1 ACCEPT_BROWSER=1 FAKE_BEHAVIOUR=stop refused "not terminate" "$W" create build
  ec2 "$W" create build >/dev/null
  ec2 "$W" put HEAD >/dev/null
  ec2 "$W" run -- true >/dev/null
  python3 -I - "$FAKE_AWS_STATE" <<'PY'
import json, sys
setup, put, run = json.load(open(sys.argv[1]))["scripts"]
hosts = next(l.split("8899 ")[1] for l in setup.splitlines() if "wr-proxy.py 8899 " in l)
assert hosts.split()[5:] == ["cdn.playwright.dev", "storage.googleapis.com", "playwright.download.prss.microsoft.com"]
assert "libasound2t64" in setup and "fonts-liberation" in setup
install, probe = put.split("</root/source.tar.gz\n")
assert install.index("--uid=wrbuild") < install.index("HTTPS_PROXY=") < install.index("pnpm install") < install.index("node_modules/.bin/playwright install chromium")
assert "--with-deps" not in put and "chromium.launch" in probe and "newPage()" in probe
git_probe = next(l for l in setup.splitlines() if l.endswith(" git --no-lazy-fetch version"))
unit = git_probe.split(" git --")[0]
assert probe.startswith(unit + " bash -ec ") and ("\n" + unit + " node -e ") in probe
assert "sha256sum " in probe and "cat .local/perf/approvals/browser.sha256" in probe
for path in ("chrome-headless-shell-linux-arm64/chrome-headless-shell", "chrome-linux-arm64/chrome", "ffmpeg-linux"):
    assert path in probe
assert all("PLAYWRIGHT_BROWSERS_PATH=/home/wrbuild/pw-browsers" in cmd for cmd in (install, probe, run))
PY
  ok "build: resumed browser option, proxy, packages, install, executable hashes, offline launch and run"
  if [ -n "${EC2_TEST_RECORD:-}" ]; then
    sed "s|$t|DRY|g" "$FAKE_AWS_LOG" >"$EC2_TEST_RECORD"
  fi
}
(build_test)

# 1. A whole run.
W=$t/run0; export FAKE_AWS_STATE=$t/state0.json
bundle "$W" unproved
refused "has not passed its proof" "$W" create codex
[ ! -s "$t/log" ] || fail "an unproved bundle reached AWS"
ok "an unproved bundle is refused before any AWS call"

W=$t/run1; export FAKE_AWS_STATE=$t/state1.json
bundle "$W"
ec2 "$W" create codex >/dev/null
grep -q secretsmanager "$t/log" && fail "the Codex half touched Secrets Manager"
grep -q '^created=1$' "$W/manifest" || fail "no created mark"
{ grep -q '^instance=i-' "$W/manifest" && grep -q '^volume=vol-' "$W/manifest" && grep -q '^eni=eni-' "$W/manifest"; } || fail "the instance's parts are not recorded"
grep -q -- '--client-token' "$t/log" || fail "run-instances without a client token"
python3 -I - "$FAKE_AWS_STATE" <<'PY' || fail "the policy is not the decided one"
import json, sys
p = json.load(open(sys.argv[1]))["policy"]
AGENT = sorted(["ssm:UpdateInstanceInformation", "ssmmessages:CreateControlChannel", "ssmmessages:CreateDataChannel",
  "ssmmessages:OpenControlChannel", "ssmmessages:OpenDataChannel", "ec2messages:AcknowledgeMessage", "ec2messages:DeleteMessage",
  "ec2messages:FailMessage", "ec2messages:GetEndpoint", "ec2messages:GetMessages", "ec2messages:SendReply"])
agent = [s for s in p["Statement"] if s.get("Sid") == "TheAgent"]
assert len(agent) == 1 and sorted(agent[0]["Action"]) == AGENT and agent[0]["Resource"] == "*" and "Condition" not in agent[0], agent
p["Statement"] = [s for s in p["Statement"] if s.get("Sid") != "TheAgent"]
assert not any(a.startswith(("ssm:Get", "ssm:Describe", "ssm:List", "ssm:Put")) or a.endswith("*") for a in AGENT)
acts = sorted(a for s in p["Statement"] for a in ([s["Action"]] if isinstance(s["Action"], str) else s["Action"]))
assert acts == ["bedrock-mantle:CallWithBearerToken", "bedrock-mantle:CreateInference", "s3:GetObject", "s3:PutObject"], acts
inf = [s for s in p["Statement"] if s["Action"] == "bedrock-mantle:CreateInference"][0]
assert inf["Condition"] == {"StringEquals": {"bedrock-mantle:Model": ["openai.gpt-6-luna", "openai.gpt-5.6-luna"]}}, inf
assert "secretsmanager" not in json.dumps(p) and "anthropic" not in json.dumps(p).lower()
get = [s for s in p["Statement"] if s["Action"] == "s3:GetObject"][0]
assert get["Resource"].endswith("/bundle/accept-bundle-arm64.tar.gz")
PY
grep -q '^iam attach-role-policy' "$t/log" && fail "a managed policy was attached to the role"
python3 -I - "$FAKE_AWS_STATE" <<'PY' || fail "the role carries a managed policy"
import json, sys
assert not any(r["ssm"] for r in json.load(open(sys.argv[1]))["roles"].values())
PY
ok "create: everything recorded, the client token, the whole of what the role may do (the run's model and its review's, SSM's agent alone, no managed policy, no secret, no Get*/List*)"

refused "may not run" "$W" run paid-1
refused "may not run" "$W" run dry-codex
out=$(ec2 "$W" run setup)
grep -q "setup: done; next: .* run dry-codex$" <<<"$out" || fail "codex's setup does not name dry-codex next: $out"
# Root unpacks the bundle (built on another machine, its files that machine's users') as root's.
grep -q 'tar --no-same-owner -xzf /root/accept-bundle-arm64.tar.gz' "$t/log" || fail "the bundle is unpacked with its archive's owners"
ec2 "$W" run dry-codex >/dev/null
ec2 "$W" run dry-claude >/dev/null
out=$(ec2 "$W" run paid-1)
grep -q "paid-1: passed" <<<"$out" || fail "paid-1 did not pass: $out"
grep -q "may run next: paid-2" <<<"$out" || fail "paid-2 is not offered next: $out"
refused "runs once" "$W" run paid-1
# open: the one way an archive is opened here; a link or a parent path is refused, nothing is
# extracted then.
a1="$W/out/accept-codex-live-$(sed -n 's/^run=//p' "$W/manifest")-paid-1.tar.gz"
python3 -I - "$a1" good <<'PY'
import io, sys, tarfile
with tarfile.open(sys.argv[1], "w:gz") as t:
    for n, b in (("accept-codex-live/summary.json", b"{}"),):
        i = tarfile.TarInfo(n); i.size = len(b); t.addfile(i, io.BytesIO(b))
PY
ec2 "$W" open paid-1 | grep -q "open: 1 members" || fail "a plain archive did not open"
[ -f "$W/open/paid-1/accept-codex-live/summary.json" ] || fail "nothing extracted"
refused "exists already" "$W" open paid-1
for bad in link parent; do
  rm -rf "$W/open/paid-1"
  python3 -I - "$a1" "$bad" <<'PY'
import io, sys, tarfile
with tarfile.open(sys.argv[1], "w:gz") as t:
    i = tarfile.TarInfo("accept-codex-live/a.json"); i.size = 2; t.addfile(i, io.BytesIO(b"{}"))
    if sys.argv[2] == "link":
        i = tarfile.TarInfo("accept-codex-live/l"); i.type = tarfile.SYMTYPE; i.linkname = "/etc/passwd"; t.addfile(i)
    else:
        i = tarfile.TarInfo("../outside.txt"); i.size = 1; t.addfile(i, io.BytesIO(b"x"))
PY
  refused "refused" "$W" open paid-1
  [ ! -e "$W/open/paid-1" ] && [ ! -e "$W/outside.txt" ] && [ ! -e "$W/open/outside.txt" ] || fail "a refused archive left something ($bad)"
done
refused "no step" "$W" open ../x
ok "open extracts a plain archive; a link or a parent path is refused and nothing is left"
[ -f "$W/out/accept-codex-live-$(sed -n 's/^run=//p' "$W/manifest")-paid-1.tar.gz" ] || fail "paid-1's archive is not collected under its own name"
ok "steps: order enforced, a paid step once, its archive collected under its own name"


# The machine's output is not trusted: a forged evidence line (another name, a path) or a
# verdict of a case not asked marks the step broken, and nothing of it reaches a command.
W=$t/run7; export FAKE_AWS_STATE=$t/state7.json
bundle "$W"
ec2 "$W" create codex >/dev/null
ec2 "$W" run setup >/dev/null
# shellcheck disable=SC2016 # The literal dollar sign is part of the test data.
FAKE_EXTRA='run: evidence ../../x;touch$IFS/tmp/p.tar.gz sha256 0000000000000000000000000000000000000000000000000000000000000000|run: verdict escalate PASS' \
  ec2 "$W" run dry-codex >/dev/null 2>&1 || true
grep -q '^broken=' "$W/steps/dry-codex.rec" || fail "a forged line did not mark the step broken"
grep -q 'touch' "$t/log" && fail "a forged value reached a command"
refused "may not run" "$W" run paid-1
refused "no step" "$W" collect ../x
refused "setup has no archive" "$W" collect setup
ok "forged lines mark the step broken and reach no command; collect takes known steps only"
W=$t/run1; export FAKE_AWS_STATE=$t/state1.json

FAKE_VERDICTS=own_cli=FAIL ec2 "$W" run paid-2 >/dev/null || true
grep -q '^verdict.own_cli=FAIL$' "$W/steps/paid-2.rec" || fail "paid-2's FAIL is not recorded"
grep -q '^collected=yes$' "$W/steps/paid-2.rec" || fail "a failed step's archive is not collected"
ec2 "$W" run paid-3 >/dev/null
ec2 "$W" run paid-4 >/dev/null
ok "a FAIL in own_cli is a finding: collected, and paid-3 follows"

out=$(ec2 "$W" status)
grep -q "paid-4: Success" <<<"$out" || fail "status: $out"
grep -q '^command=c' "$W/steps/paid-1.rec" || fail "the command id is not in the step's record"
n=$(wc -l < "$t/log")
ec2 "$W" destroy >/dev/null
first=$(tail -n +"$((n + 1))" "$t/log" | grep -v -e '^sts ' -e ' list-' -e ' get-' -e ' describe-' -e ' head-' | head -n 1)
case "$first" in "iam delete-role-policy "*) ;; *) fail "destroy's first change is not the role's policy: $first" ;; esac
ec2 "$W" verify >/dev/null
grep -q '^verified=' "$W/manifest" || fail "not verified"
ec2 "$W" destroy >/dev/null
ok "destroy, verify, and destroy again over what is gone"

# 2. Nothing of another run is touched: a role of the same name, another run's tag.
W=$t/run2; export FAKE_AWS_STATE=$t/state2.json
bundle "$W"
ec2 "$W" create codex >/dev/null
run=$(sed -n 's/^run=//p' "$W/manifest")
python3 -I - "$FAKE_AWS_STATE" "$(sed -n 's/^name=//p' "$W/manifest")" <<'PY'
import json, sys
s = json.load(open(sys.argv[1])); s["roles"][sys.argv[2]]["tag"] = "another-run"; json.dump(s, open(sys.argv[1], "w"))
PY
refused "does not carry wr-accept=$run\.[0-9a-f]\{32\}: not touched" "$W" destroy
python3 -I - "$FAKE_AWS_STATE" "$(sed -n 's/^name=//p' "$W/manifest")" <<'PY'
import json, sys
s = json.load(open(sys.argv[1])); assert sys.argv[2] in s["roles"], "the role was deleted"
PY
ok "a role without the run's tag is not touched"

# 2b. Two runs of the same number on one day. The number is fixed by a python3 that stands before
# the real one; the marks are their own.
real=$(command -v python3)
printf '#!/bin/bash\ncase "$*" in *"token_hex(3)"*) echo c0ffee ;; *) exec %q "$@" ;; esac\n' "$real" > "$t/bin/python3"
chmod +x "$t/bin/python3"
export FAKE_AWS_STATE=$t/same.json
A=$t/same1 B=$t/same2 C=$t/same3
of() { sed -n "s/^$2=//p" "$1/manifest" | tail -n 1; }
# As close as they can come: each has made its bucket and neither has written a tag; then both go on.
FAKE_FAIL="s3api put-bucket-tagging=Interrupt" refused "put-bucket-tagging" "$A" create build
python3 -I - "$FAKE_AWS_STATE" <<'PY'
import json, sys
s = json.load(open(sys.argv[1])); s["failed"] = []; json.dump(s, open(sys.argv[1], "w"))
PY
FAKE_FAIL="s3api put-bucket-tagging=Interrupt" refused "put-bucket-tagging" "$B" create build
python3 -I - "$FAKE_AWS_STATE" <<'PY' || fail "not two buckets without a tag"
import json, sys
b = json.load(open(sys.argv[1]))["buckets"]; assert len(b) == 2 and all(x["tag"] is None for x in b.values()), b
PY
ec2 "$A" create build >/dev/null
ec2 "$B" create build >/dev/null
[ "$(of "$A" run)" = "$(date -u +%Y%m%d)-c0ffee" ] && [ "$(of "$A" run)" = "$(of "$B" run)" ] || fail "the numbers are not the same"
for k in name bucket creation instance sg; do [ "$(of "$A" $k)" != "$(of "$B" $k)" ] || fail "the two runs share a $k"; done
case "$(of "$A" bucket)" in *"-$(of "$A" creation)") ;; *) fail "the mark is not in the bucket's name" ;; esac
[ "$(of "$A" bucket | tr -d '\n' | wc -c)" -le 63 ] || fail "the name is too long for a bucket"
cp "$FAKE_AWS_STATE" "$t/same.before"
ec2 "$A" destroy >/dev/null
ec2 "$A" verify >/dev/null
python3 -I - "$FAKE_AWS_STATE" "$t/same.before" "$(of "$B" name)" "$(of "$B" sg)" "$(of "$B" instance)" <<'PY' || fail "the other run's things were changed"
import json, sys
a, b = (json.load(open(x)) for x in sys.argv[1:3])
name, sg, i = sys.argv[3:]
for k, x in (("buckets", name), ("roles", name), ("profiles", name), ("groups", sg), ("instances", i)): assert a[k][x] == b[k][x], k
assert len(a["buckets"]) == len(a["roles"]) == len(a["groups"]) == 1
PY
# The very same mark given again: the name is there, nothing is asked for and nothing is destroyed.
cp "$FAKE_AWS_STATE" "$t/same.before"
ACCEPT_CREATION=$(of "$B" creation) refused "exists already: not known to be this run's" "$C" create build
grep -qx 'bucket.refused=exists' "$C/manifest" || fail "the refusal is not on record"
grep -q '^bucket.asked=' "$C/manifest" && fail "a refused bucket was asked for"
refused "the name was another's.*nothing touched" "$C" destroy
cmp -s "$FAKE_AWS_STATE" "$t/same.before" || fail "a refused run changed something"
ec2 "$B" destroy >/dev/null
ec2 "$B" verify >/dev/null
rm "$t/bin/python3"
hash -r
ACCEPT_CREATION=short refused "ACCEPT_CREATION: 32 hex digits" "$t/short" create build
ok "a run number met twice, both buckets there before either tag: two sets of names, and neither run touches the other's"

# 2c. Cut off half-way: a group whose id was never kept, a bucket nobody can tell the owner of.
W=$t/cut1; export FAKE_AWS_STATE=$t/cut1.json
FAKE_LOST="ec2 create-security-group" refused "ConnectionClosed" "$W" create build
grep -q '^sg=' "$W/manifest" && fail "the group's id was kept"
refused "LEFT: describe-security-groups" "$W" verify
out=$(ec2 "$W" inventory)
grep -q "groups by Name=tag:wr-accept: sg-" <<<"$out" || fail "the inventory misses the group: $out"
grep -q 'CreateBucket' <<<"$out" || fail "the inventory has no creation event: $out"
out=$(ec2 "$W" destroy)
grep -q "written back" <<<"$out" || fail "the group was not written back"
ec2 "$W" verify >/dev/null
W=$t/cut2; export FAKE_AWS_STATE=$t/cut2.json
FAKE_LOST="s3api create-bucket" refused "ConnectionClosed" "$W" create build
grep -qx 'bucket.asked=1' "$W/manifest" || fail "the asking is not on record"
refused "whose it is, is unknown.*nothing touched" "$W" destroy
refused "LEFT: bucket" "$W" verify
out=$(ec2 "$W" inventory)
grep -q "bucket .*, tags: (none)" <<<"$out" || fail "the inventory does not say that the bucket has no tag"
W=$t/cut3; export FAKE_AWS_STATE=$t/cut3.json
FAKE_FAIL="s3api put-bucket-tagging=Interrupt" refused "put-bucket-tagging" "$W" create build
grep -qx 'bucket.made=1' "$W/manifest" || fail "the bucket is not on record"
refused "the bucket .* does not carry .*: not touched" "$W" destroy
n=$(wc -l < "$t/log")
FAKE_FAIL="iam get-role=Throttling" refused "role .* COULD NOT BE READ: .*Throttling" "$W" inventory
tail -n +"$((n + 1))" "$t/log" | grep -v -e '^sts ' -e ' list-' -e ' get-' -e ' describe-' -e ' lookup-' && fail "the inventory changed something"
ok "cut off half-way: a lost group is found by its tag; a bucket without one is left, shown, and named"

# 3. A create resumes in its own mode. Only a missing instance is retried after launch.
W=$t/run3; export FAKE_AWS_STATE=$t/state3.json
bundle "$W"
FAKE_FAIL="iam create-role=AccessDenied" refused "refused by AWS" "$W" create codex
refused "this run's mode is codex" "$W" create build
FAKE_FAIL="ec2 describe-instances=InvalidInstanceID.NotFound" ec2 "$W" create codex >/dev/null
grep -q '^created=1$' "$W/manifest" || fail "the create did not resume"
W=$t/run4; export FAKE_AWS_STATE=$t/state4.json
bundle "$W"
n=$(wc -l < "$t/log")
FAKE_FAIL="ec2 run-instances=InvalidParameterValue) Invalid IAM Instance Profile name,ec2 describe-instances=Throttling" \
  refused "Throttling" "$W" create codex
[ "$(tail -n +"$((n + 1))" "$t/log" | grep -c '^ec2 run-instances')" = 2 ] || fail "run-instances was not tried again"
python3 -I - "$FAKE_AWS_STATE" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
next(iter(s["instances"].values()))["tag"] = "another"
json.dump(s, open(sys.argv[1], "w"))
PY
refused "does not carry wr-accept=.*: not used" "$W" create codex
# If destroy skips the recorded id, fail immediately instead of retrying the busy group.
FAKE_FAIL="ec2 delete-security-group=AccessDenied" refused "does not carry wr-accept=.*: not touched" "$W" destroy
tail -n +"$((n + 1))" "$t/log" | grep -Eq '^ec2 terminate-instances|^ssm send-command' && fail "used another run's instance"
ok "create resumes in its own mode, retries profile delay and instance visibility, stops on other errors or another run's tag"

W=$t/timer; export FAKE_AWS_STATE=$t/timer.json
bundle "$W"
FAKE_TIMER=$'USEC=1900000001000000\nMODE=reboot\nnow 1900000000' refused "wrong shutdown timer" "$W" create codex
FAKE_TIMER=$'USEC=1899999999000000\nMODE=poweroff\nnow 1900000000' refused "wrong shutdown timer" "$W" create codex
FAKE_TIMER=$'USEC=1900010802000000\nMODE=poweroff\nnow 1900000000' refused "wrong shutdown timer" "$W" create codex
FAKE_TIMER=$'USEC=+1900000001000000\nMODE=poweroff\nnow 1900000000' refused "wrong shutdown timer" "$W" create codex
FAKE_TIMER=$'USEC=1900000001000000\nMODE=poweroff\nnow +1900000000' refused "wrong shutdown timer" "$W" create codex
FAKE_TIMER=$'USEC=1900000000000000\nMODE=poweroff\nnow 1900000000' refused "wrong shutdown timer" "$W" create codex
grep -q '^created=' "$W/manifest" && fail "created with a bad shutdown timer"
ok "bundle mode requires a poweroff timer with valid timestamps in the run's lifetime"

# 5. The review's control: a manifest with the run's identity and no flags (a create that died
# after its first calls: the bucket is on record), a tagged role and a named bucket left: verify must not pass, and
# destroy deletes them by name, after the tag. Lost launch replies left no instance ids.
# An untagged bucket of the name stops both.
# 4. A manifest from before the mark, of a run refused for its number: the first run's things carry
# that very name and tag. Never destroyed from, whatever it says, nor gone on with; it can be read.
export FAKE_AWS_STATE=$t/old.json
python3 -I - "$FAKE_AWS_STATE" <<'PY'
import json, sys
n, r = "wr-accept-20261211-c0ffee", "20261211-c0ffee"
json.dump({"buckets": {n: {"tag": r, "objects": {}}}, "roles": {n: {"tag": r, "inline": True, "ssm": False}},
     "profiles": {n: {"tag": r, "role": n}}, "groups": {"sg-1": {"name": n, "tag": r}}, "commands": {}, "archives": {}, "failed": [], "n": 0,
     "instances": {"i-1": {"state": "running", "tag": r, "volume": "vol-1", "eni": "eni-1", "sg": "sg-1", "token": r}}}, open(sys.argv[1], "w"))
PY
cp "$FAKE_AWS_STATE" "$t/old.before"
for made in "" "bucket.made=1"; do
  W=$t/old$made; mkdir -p "$W"
  printf '%s\n' "account=111122223333" "region=us-east-1" "run=20261211-c0ffee" "mode=build" "type=c7g.xlarge" "minutes=60" "page=0" "browser=0" \
    "name=wr-accept-20261211-c0ffee" "bucket=wr-accept-20261211-c0ffee" ${made:+"$made"} > "$W/manifest"
  refused "no creation mark.*nothing touched" "$W" destroy
  refused "no creation mark: not gone on with" "$W" create build
  ec2 "$W" inventory >/dev/null
done
cmp -s "$FAKE_AWS_STATE" "$t/old.before" || fail "an old manifest changed something"
ok "a manifest without a creation mark: read, never destroyed from, never gone on with"

mark=0123456789abcdef0123456789abcdef
W=$t/run5; export FAKE_AWS_STATE=$t/state5.json
mkdir -p "$W"
printf '%s\n' "account=111122223333" "region=us-east-1" "run=20261211-c0ffee" "mode=codex" \
  "creation=$mark" "name=wr-accept-20261211-c0ffee" "bucket=wr-accept-20261211-c0ffee" bucket.made=1 > "$W/manifest"
python3 -I - "$FAKE_AWS_STATE" <<'PY'
import json, sys
s = {"buckets": {"wr-accept-20261211-c0ffee": {"tag": "20261211-c0ffee.0123456789abcdef0123456789abcdef", "objects": {}}},
     "roles": {"wr-accept-20261211-c0ffee": {"tag": "20261211-c0ffee.0123456789abcdef0123456789abcdef", "inline": True, "ssm": False}},
     "profiles": {}, "groups": {}, "instances": {}, "commands": {}, "archives": {}, "failed": [], "n": 0}
for i, state in enumerate(("running", "stopped")):
    s["instances"][f"i-{i}"] = {"state": state, "tag": "20261211-c0ffee.0123456789abcdef0123456789abcdef", "volume": f"vol-{i}", "eni": f"eni-{i}"}
json.dump(s, open(sys.argv[1], "w"))
PY
refused "LEFT: describe-instances" "$W" verify
grep -q '^verified=' "$W/manifest" && fail "a run with a role and a bucket left was verified"
FAKE_FAIL="ec2 describe-instances=Throttling" refused "Throttling" "$W" destroy
ec2 "$W" destroy >/dev/null
ec2 "$W" verify >/dev/null
python3 -I - "$FAKE_AWS_STATE" <<'PY' || fail "destroy left the role or the bucket"
import json, sys
s = json.load(open(sys.argv[1])); assert not s["roles"] and not s["buckets"], s
PY
W=$t/run6; export FAKE_AWS_STATE=$t/state6.json
mkdir -p "$W"
printf '%s\n' "account=111122223333" "region=us-east-1" "run=20261211-c0ffe1" "mode=codex" \
  "creation=$mark" bucket.made=1 "name=wr-accept-20261211-c0ffe1" "bucket=wr-accept-20261211-c0ffe1" > "$W/manifest"
python3 -I - "$FAKE_AWS_STATE" <<'PY'
import json, sys
s = {"buckets": {"wr-accept-20261211-c0ffe1": {"tag": None, "objects": {}}}, "roles": {}, "profiles": {},
     "groups": {}, "instances": {}, "commands": {}, "archives": {}, "failed": [], "n": 0}
json.dump(s, open(sys.argv[1], "w"))
PY
refused "not touched" "$W" destroy
refused "LEFT" "$W" verify
ok "destroy finds tagged instances without recorded ids, probes role and bucket by name and refuses an untagged bucket"

# 6. The Claude half: the role reads the one secret, by its exact ARN, and nothing of Bedrock;
# the secret's value is never asked for here; its own steps, in their order.
W=$t/claude; export FAKE_AWS_STATE=$t/stateC.json
bundle "$W"
n=$(wc -l < "$t/log")
ec2 "$W" create claude >/dev/null
arn="arn:aws:secretsmanager:us-east-1:111122223333:secret:workriver/accept/anthropic-key-Ab12Cd"
grep -qx "secret=$arn" "$W/manifest" || fail "the secret's ARN is not recorded"
tail -n +"$((n + 1))" "$t/log" | grep -q '^secretsmanager describe-secret --secret-id workriver/accept/anthropic-key ' || fail "the secret was not looked up by its name"
grep '^secretsmanager ' "$t/log" | grep -qv '^secretsmanager describe-secret ' && fail "ec2.sh made a Secrets Manager call other than describe-secret"
python3 -I - "$FAKE_AWS_STATE" "$arn" <<'PY2' || fail "the Claude half's policy is not the decided one"
import json, sys
p, arn = json.load(open(sys.argv[1]))["policy"], sys.argv[2]
AGENT = sorted(["ssm:UpdateInstanceInformation", "ssmmessages:CreateControlChannel", "ssmmessages:CreateDataChannel",
  "ssmmessages:OpenControlChannel", "ssmmessages:OpenDataChannel", "ec2messages:AcknowledgeMessage", "ec2messages:DeleteMessage",
  "ec2messages:FailMessage", "ec2messages:GetEndpoint", "ec2messages:GetMessages", "ec2messages:SendReply"])
agent = [s for s in p["Statement"] if s.get("Sid") == "TheAgent"]
assert len(agent) == 1 and sorted(agent[0]["Action"]) == AGENT and agent[0]["Resource"] == "*" and "Condition" not in agent[0], agent
p["Statement"] = [s for s in p["Statement"] if s.get("Sid") != "TheAgent"]
assert not any(a.startswith(("ssm:Get", "ssm:Describe", "ssm:List", "ssm:Put")) or a.endswith("*") for a in AGENT)
acts = sorted(s["Action"] for s in p["Statement"])
assert acts == ["s3:GetObject", "s3:PutObject", "secretsmanager:GetSecretValue"], acts
key = [s for s in p["Statement"] if s["Action"] == "secretsmanager:GetSecretValue"][0]
assert key["Resource"] == arn and "Condition" not in key, key
assert "bedrock" not in json.dumps(p) and "*" not in json.dumps([s["Resource"] for s in p["Statement"] if s["Action"] != "s3:PutObject"])
PY2
grep -q '^iam attach-role-policy' "$t/log" && fail "a managed policy was attached to the Claude half's role"
ok "create claude: the one secret by its exact ARN, its value never asked for, nothing of Bedrock, SSM's agent alone"

refused "no step" "$W" run dry-codex
[ "$(ec2 "$W" status | sed -n 's/^ec2: \([a-z0-9-]*\): may.*/\1/p' | tr '\n' ' ')" = "setup dry-claude paid-1 paid-2 paid-3 " ] \
  || fail "claude's status does not list its own steps alone: $(ec2 "$W" status)"
refused "no step" "$W" run paid-4
refused "may not run" "$W" run paid-1
out=$(ec2 "$W" run setup)
grep -q "setup: done; next: .* run dry-claude$" <<<"$out" || fail "claude's setup does not name dry-claude next: $out"
refused "may not run" "$W" run paid-1
ec2 "$W" run dry-claude >/dev/null
out=$(ec2 "$W" run paid-1)
{ grep -q "paid-1: passed" <<<"$out" && grep -q "may run next: paid-2" <<<"$out"; } || fail "claude's paid-1: $out"
grep -q 'run.sh live claude tool' "$t/log" || fail "paid-1 is not a live Claude run of tool"
refused "runs once" "$W" run paid-1
FAKE_VERDICTS=own_cli=FAIL ec2 "$W" run paid-2 >/dev/null || true
grep -q '^verdict.own_cli=FAIL$' "$W/steps/paid-2.rec" || fail "claude's paid-2 FAIL is not recorded"
out=$(ec2 "$W" run paid-3)
grep -q 'run.sh live claude approve,question,stop,decline,cancel,file' "$t/log" || fail "paid-3 is not the rest of Claude's first batch"
grep -q "no further step may run" <<<"$out" || fail "a step after claude's paid-3: $out"
[ -f "$W/out/accept-claude-live-$(sed -n 's/^run=//p' "$W/manifest")-paid-3.tar.gz" ] || fail "claude's paid-3 archive is not collected under its own name"
n=$(wc -l < "$t/log")
ec2 "$W" destroy >/dev/null
first=$(tail -n +"$((n + 1))" "$t/log" | grep -v -e '^sts ' -e ' list-' -e ' get-' -e ' describe-' -e ' head-' | head -n 1)
case "$first" in "iam delete-role-policy "*) ;; *) fail "claude's destroy: the first change is not the role's policy: $first" ;; esac
ec2 "$W" verify >/dev/null
ok "claude: setup, dry-claude, paid-1 to paid-3 in order and once; destroy removes the grant first; verify"

for bad in "arn:aws:secretsmanager:us-west-2:111122223333:secret:workriver/accept/anthropic-key-Ab12Cd	None" \
           "arn:aws:secretsmanager:us-east-1:444455556666:secret:workriver/accept/anthropic-key-Ab12Cd	None" \
           "arn:aws:secretsmanager:us-east-1:111122223333:secret:workriver/accept/anthropic-key-other-Ab12Cd	None" \
           "arn:aws:secretsmanager:us-east-1:111122223333:secret:workriver/accept/anthropic-key-Ab12Cd	arn:aws:kms:us-east-1:111122223333:key/made-up"; do
  W=$t/claude-bad; rm -rf "$W"; export FAKE_AWS_STATE=$t/stateCB.json; rm -f "$FAKE_AWS_STATE"
  bundle "$W"
  FAKE_SECRET="$bad" refused "secret" "$W" create claude
  python3 -I - "$FAKE_AWS_STATE" <<'PY2' || fail "a refused secret still made a role policy: $bad"
import json, sys
assert "policy" not in json.load(open(sys.argv[1]))
PY2
done
W=$t/claude-none; export FAKE_AWS_STATE=$t/stateCN.json
bundle "$W"
FAKE_FAIL="secretsmanager describe-secret=ResourceNotFoundException" refused "describe-secret" "$W" create claude
ok "a secret of another region, account or name, under a key of its own, or none: refused before the role's policy"

# 7. The signin mode: no secret, nothing of Bedrock; setup adds the second CLI version; one free
# step, measure, whose one verdict is the controls'; its archive collected under its own name.
W=$t/signin; export FAKE_AWS_STATE=$t/stateS.json
bundle "$W"
n=$(wc -l < "$t/log")
ec2 "$W" create signin >/dev/null
tail -n +"$((n + 1))" "$t/log" | grep -q '^secretsmanager ' && fail "the signin mode touched Secrets Manager"
grep -q '^secret=' "$W/manifest" && fail "the signin mode recorded a secret"
python3 -I - "$FAKE_AWS_STATE" <<'PY3' || fail "the signin mode's policy is not the bundle and the evidence alone"
import json, sys
p = json.load(open(sys.argv[1]))["policy"]
AGENT = sorted(["ssm:UpdateInstanceInformation", "ssmmessages:CreateControlChannel", "ssmmessages:CreateDataChannel",
  "ssmmessages:OpenControlChannel", "ssmmessages:OpenDataChannel", "ec2messages:AcknowledgeMessage", "ec2messages:DeleteMessage",
  "ec2messages:FailMessage", "ec2messages:GetEndpoint", "ec2messages:GetMessages", "ec2messages:SendReply"])
agent = [s for s in p["Statement"] if s.get("Sid") == "TheAgent"]
assert len(agent) == 1 and sorted(agent[0]["Action"]) == AGENT and agent[0]["Resource"] == "*" and "Condition" not in agent[0], agent
p["Statement"] = [s for s in p["Statement"] if s.get("Sid") != "TheAgent"]
assert not any(a.startswith(("ssm:Get", "ssm:Describe", "ssm:List", "ssm:Put")) or a.endswith("*") for a in AGENT)
assert sorted(s["Action"] for s in p["Statement"]) == ["s3:GetObject", "s3:PutObject"], p
assert "bedrock" not in json.dumps(p) and "secretsmanager" not in json.dumps(p)
PY3
grep -q '^iam attach-role-policy' "$t/log" && fail "a managed policy was attached to the signin role"
ok "create signin: the role reads the bundle, writes the evidence and lets SSM's agent work, nothing else; no secret looked up"
[ "$(ec2 "$W" status | sed -n 's/^ec2: \([a-z0-9-]*\): may.*/\1/p' | tr '\n' ' ')" = "setup measure " ] \
  || fail "signin's status does not list its own steps alone: $(ec2 "$W" status)"
for s in dry-claude dry-codex paid-1; do refused "no step" "$W" run "$s"; done
refused "may not run" "$W" run measure
out=$(ec2 "$W" run setup)
grep -q "setup: done; next: .* run measure$" <<<"$out" || fail "signin's setup does not name measure next: $out"
grep -q 'bash /opt/accept/machine/signin.sh setup' "$t/log" || fail "signin's setup does not install the second version"
out=$(ec2 "$W" run measure)
{ grep -q "measure: passed" <<<"$out" && grep -q "no further step may run" <<<"$out"; } || fail "signin's measure: $out"
grep -q 'bash /opt/accept/machine/signin.sh measure' "$t/log" || fail "measure did not run signin.sh"
grep -q 'run.sh .*signin\|signin.sh measure.*run.sh' "$t/log" && fail "measure ran the rig"
[ -f "$W/out/accept-claude-signin-$(sed -n 's/^run=//p' "$W/manifest")-measure.tar.gz" ] || fail "measure's archive is not collected under its own name"
n=$(wc -l < "$t/log")
ec2 "$W" destroy >/dev/null
first=$(tail -n +"$((n + 1))" "$t/log" | grep -v -e '^sts ' -e ' list-' -e ' get-' -e ' describe-' -e ' head-' | head -n 1)
case "$first" in "iam delete-role-policy "*) ;; *) fail "signin's destroy: the first change is not the role's policy: $first" ;; esac
ec2 "$W" verify >/dev/null
# The signin mode's own proof (a fake CLI, no real harness) is enough for it, and for it alone.
W=$t/signin2; export FAKE_AWS_STATE=$t/stateS2.json
bundle "$W" signin
n=$(wc -l < "$t/log")
refused "has not passed its proof" "$W" create claude
refused "has not passed its proof" "$W" create codex
[ "$(wc -l < "$t/log")" = "$n" ] || fail "a signin-proved bundle reached AWS for another mode"
refused "has a proved bundle already" "$W" bundle signin
refused "bundle, or bundle signin" "$t/other" bundle dry
ec2 "$W" create signin >/dev/null
ec2 "$W" run setup >/dev/null
out=$(FAKE_VERDICTS=controls=STOPPED ec2 "$W" run measure || true)
{ grep -q '^verdict.controls=STOPPED$' "$W/steps/measure.rec" && grep -q "measure: not passed" <<<"$out"; } || fail "a fixture not believed is not said: $out"
ok "signin: setup (with the second version), measure (free, its verdict the controls'), collected; destroy, verify; its own proof serves it alone"

# 8. A role that carries a managed policy (the shape before accept-ec2.md 2.5): no machine is
# launched for it and no step runs on it; only destroy detaches it.
attach() {  # the run's role made to carry the managed policy, as the code before 2.5 left it
  python3 -I - "$FAKE_AWS_STATE" "$(sed -n 's/^name=//p' "$1/manifest")" <<'PY'
import json, sys
st = json.load(open(sys.argv[1])); st["roles"][sys.argv[2]]["ssm"] = True; json.dump(st, open(sys.argv[1], "w"))
PY
}
W=$t/legacy1; export FAKE_AWS_STATE=$t/stateL1.json
bundle "$W"
FAKE_FAIL="ec2 describe-vpcs=Throttling" refused "describe-vpcs" "$W" create signin
attach "$W"
n=$(wc -l < "$t/log")
refused "carries a managed policy (1 attached): destroy first" "$W" create signin
tail -n +"$((n + 1))" "$t/log" | grep -q '^ec2 run-instances' && fail "a machine was launched for a role with a managed policy"
tail -n +"$((n + 1))" "$t/log" | grep -q '^iam detach-role-policy' && fail "create detached the managed policy"
ec2 "$W" destroy >/dev/null
grep -q '^iam detach-role-policy' "$t/log" || fail "destroy did not detach the managed policy"
ec2 "$W" verify >/dev/null
W=$t/legacy2; export FAKE_AWS_STATE=$t/stateL2.json
bundle "$W"
ec2 "$W" create signin >/dev/null
attach "$W"
n=$(wc -l < "$t/log")
refused "destroy first" "$W" run setup
for e in ServiceFailure AccessDenied; do
  # The fake fails an operation once per state: forget that it did.
  python3 -I -c 'import json, sys; p = sys.argv[1]; st = json.load(open(p)); st["failed"] = []; json.dump(st, open(p, "w"))' "$FAKE_AWS_STATE"
  out=$(FAKE_FAIL="iam list-attached-role-policies=$e" ec2 "$W" run setup 2>&1) && fail "a failed read was not refused"
  grep -q "the role wr-accept-.*'s managed policies could not be read (.*$e.*): destroy first, then create again" <<<"$out" \
    || fail "a failed read ($e) does not say destroy first: $out"
done
tail -n +"$((n + 1))" "$t/log" | grep -q -e '^ssm send-command' -e '^iam detach-role-policy' && fail "a step was sent, or the policy detached, for a role with a managed policy"
[ ! -f "$W/steps/setup.rec" ] || fail "a refused step left a record"
ec2 "$W" destroy >/dev/null && ec2 "$W" verify >/dev/null
# A collection interrupted, then the policy found: collect, status and open refused too (every
# subcommand but destroy and verify reads it, in load).
W=$t/legacy3; export FAKE_AWS_STATE=$t/stateL3.json
bundle "$W"
ec2 "$W" create signin >/dev/null
ec2 "$W" run setup >/dev/null
FAKE_FAIL="s3api get-object=ServiceFailure" ec2 "$W" run measure >/dev/null 2>&1 && fail "the interrupted collection passed"
grep -q '^collected=yes$' "$W/steps/measure.rec" && fail "measure collected though its get-object failed"
attach "$W"
n=$(wc -l < "$t/log")
for v in "collect measure" "status" "open measure"; do
  # shellcheck disable=SC2086
  refused "carries a managed policy (1 attached): destroy first" "$W" $v
done
tail -n +"$((n + 1))" "$t/log" | grep -q -e '^ssm send-command' -e '^s3api get-object' && fail "a refused collect reached the machine or the bucket"
ACCEPT_DESTROY_UNCOLLECTED=1 ec2 "$W" destroy >/dev/null
ec2 "$W" verify >/dev/null
ok "a role with a managed policy: no launch on a resumed create, no step, no collect, status or open; a failed read says destroy first; destroy alone detaches it"

# 4. Another account's credentials: refused before anything.
W=$t/run1
sed -i.bak 's/^account=.*/account=444455556666/' "$W/manifest"
refused "another account" "$W" status
ok "another account is refused"
python3 -I -B "$here/drill_test.py"
echo "ec2_test: all passed"
