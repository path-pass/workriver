#!/bin/bash
# The acceptance machine on EC2, for the manager alone, step by step (docs/design/next/
# accept-ec2.md): every AWS call of a run is in here, so no command is typed by hand.
#
#   ec2.sh WORK bundle                 build the Linux arm64 bundle into WORK/bundle and prove it
#                                      in a container (container.sh; no AWS call): setup.sh and
#                                      both harnesses dry, the real Claude Code CLI included
#   ec2.sh WORK bundle signin          the same bundle, its proof the signin mode's alone: the
#                                      driver, the fixture and the state code against a fake CLI;
#                                      no setup.sh, no real harness (for `create signin` only)
#   ec2.sh WORK create codex|claude|path-codex|path-claude|signin|build   make the bucket, role, profile, group and instance
#   ec2.sh WORK put COMMIT             build mode: a local commit and its locked dependencies
#   ec2.sh WORK run -- COMMAND...      build mode: ACCEPT_SECONDS bounds the command
#   ec2.sh WORK fetch PATH             build mode: a file or tree relative to the checkout
#   ec2.sh WORK run STEP               run one step on the machine, then collect its archive
#   ec2.sh WORK collect STEP           collect a step's archive again (when that part failed)
#   ec2.sh WORK open STEP              list a collected archive and extract it, safely (the only
#                                      way to open one: accept-ec2.md section 3)
#   ec2.sh WORK status                 what the manifest holds, and which step may run next
#   ec2.sh WORK destroy                delete what the manifest names, checking the tag first
#   ec2.sh WORK verify                 check that each recorded thing is gone
#   ec2.sh WORK inventory              read only: what there is of the run's names and tag, with
#                                      ids, tags, times and creation events (accept-ec2.md section 5.1)
#
# WORK: the manager's scratch folder for this one run (missing or empty before `bundle`). It
# holds the manifest (WORK/manifest: each thing recorded as it is made), each step's record
# (WORK/steps/), its output (WORK/steps/STEP.out) and the evidence (WORK/out/). Keep it until
# `verify` has passed; the evidence is to be kept where it belongs before WORK is deleted.
#
# A run has one mode, given to `create` and kept in the manifest:
# - `codex`: the Codex half, Codex on Bedrock Mantle with a short-term key the instance makes
#   from its role. It needs no secret: no secret is read, the role can read none.
# - `claude`: the Claude half, Claude Code on Anthropic's API through the key broker
#   (accept-ec2.md section 2.2). The role may read one secret, the Anthropic key's
#   (workriver/accept/anthropic-key, its ARN looked up by `create` and granted exactly), and
#   nothing of Bedrock. This script never reads the secret's value: root on the machine does, for
#   a live Claude step, and hands it to the broker.
# - `path-codex`, `path-claude`: the same role as each half, direct network. For live Claude
#   root hands the key to the machine service alone. No proxy or broker on either path.
# - `signin`: what the Claude CLI does when its subscription sign-in expires and comes back,
#   measured against a local fixture with made-up logins (accept-ec2.md section 9). No key, no
#   secret, no model: the role reads the bundle and writes the evidence, nothing else.
# In the first two the proxy opens Mantle's host alone; `signin` stops it for its run.
#
# Steps, in order (each needs the ones it names; `status` says which may run). codex:
#   setup      the bundle fetched by the role, its SHA-256 checked, unpacked, setup.sh  (free)
#   dry-codex  the rig against the stand-ins, Codex; must pass                          (free)
#   dry-claude the rig against the stand-ins, Claude Code (no key: stand-ins only)      (free)
#   paid-1     ONE prompt: does gpt-6-luna call a tool through Mantle (case tool)       (paid)
#   paid-2     the agent's own workriver command, the guide as it is (case own_cli)     (paid)
#   paid-3     the same with the one added sentence (case own_cli_hint)                 (paid)
#   paid-4     the rest of the first batch (escalate, question, stop, file)             (paid)
# claude:
#   setup      as above                                                                 (free)
#   dry-claude the rig against the stand-ins, Claude Code; must pass                    (free)
#   paid-1     ONE prompt: does claude-haiku-5-5 call a tool through the broker (tool)  (paid)
#   paid-2     the agent's own workriver command, the guide as it is (case own_cli)     (paid)
#   paid-3     the rest of the first batch (approve, question, stop, decline, cancel,
#              file)                                                                    (paid)
# path-codex and path-claude:
#   setup      setup.sh path, blocking only instance metadata for the rig user
#   rehearse   cli_path with the scripted model, must pass before live
#   live       cli_path once with the chosen real model (paid)
# signin:
#   setup      as above, and the second CLI version (signin.sh setup)                   (free)
#   measure    the controls, then the cases, both versions, offline (signin.sh measure) (free)
# A paid step runs once. Before it, every earlier step's archive must be collected and its
# needs met: paid-1 needs the mode's dry step passed; paid-2 needs paid-1's tool PASS; paid-3
# needs paid-2 ended with a verdict (a FAIL there is the finding); codex's paid-4 needs paid-3
# ended the same way. "Passed" is: SSM's status Success, exit 0, and every asked case PASS.
#
# Needs: bash, the AWS CLI v2 signed in as the manager (AWS_PROFILE as usual), python3, and for
# `bundle` docker. Everything is made in us-east-1.
set -euo pipefail

export AWS_REGION=us-east-1 AWS_DEFAULT_REGION=us-east-1 AWS_PAGER=""
HERE=$(cd "$(dirname "$0")" && pwd)
MODEL_ID=openai.gpt-6-luna
# The model Codex 0.174.0's automatic approval review calls on Mantle: the built-in provider's
# approval_review_preferred_model() (accept-ec2.md section 2.1). No setting chooses another.
REVIEW_MODEL_ID=openai.gpt-5.6-luna
LIFETIME_MIN=180
# AWS's managed policy for SSM, which no role of a run carries any more (it allows
# ssm:GetParameter(s) on every parameter of the account: accept-ec2.md section 2.5). Named only so
# that destroy detaches it from a role made before that change; create and run refuse such a role.
ROLE_SSM=arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore
BUNDLE=accept-bundle-arm64.tar.gz
AMI_PARAM=/aws/service/canonical/ubuntu/server/24.04/stable/current/arm64/hvm/ebs-gp3/ami-id
# The Claude half: the one secret its role may read (the Anthropic key, read on the machine by
# root alone; accept-ec2.md section 2.2).
SECRET_NAME=workriver/accept/anthropic-key

say() { echo "ec2: $*"; }
# A wait between polls (EC2_NAP shortens it, for the script's own test against a fake aws).
nap() { sleep "${EC2_NAP:-$1}"; }
die() { echo "ec2: $*" >&2; exit 2; }

WORK=${1:?the run\'s scratch folder}
verb=${2:?bundle, create, put, run, fetch, collect, open, status, destroy, verify or inventory}
M=$WORK/manifest

# --- the manifest: key=value lines, appended as things are made; the last value counts -------
m() { [ -f "$M" ] && sed -n "s/^$1=//p" "$M" | tail -n 1 || true; }
rec() { printf '%s=%s\n' "$1" "$2" >> "$M"; }
# The run's steps, by its mode (a run without a manifest has none yet).
case "$(m mode)" in
  path-claude|path-codex) STEPS="setup rehearse live" ;;
  claude) STEPS="setup dry-claude paid-1 paid-2 paid-3" ;;
  build) STEPS="" ;;
  signin) STEPS="setup measure" ;;
  *) STEPS="setup dry-codex dry-claude paid-1 paid-2 paid-3 paid-4" ;;
esac

# --- AWS calls: out in $OUT, the error's text in $ERR; gone/denied tell them apart -----------
OUT="" ERR=""
call() {
  local e; e=$(mktemp "${TMPDIR:-/tmp}/ec2.XXXXXX")
  if OUT=$(aws "$@" 2>"$e"); then ERR=""; rm -f "$e"; return 0; fi
  ERR=$(cat "$e"); rm -f "$e"
  case "$ERR" in
    *AccessDenied*|*UnauthorizedOperation*|*AuthFailure*|*ExpiredToken*|*InvalidClientTokenId*)
      die "refused by AWS (not a missing thing): ${ERR:0:300}" ;;
  esac
  return 1
}
gone() {
  case "$ERR" in
    *NoSuchEntity*|*NoSuchBucket*|*"Not Found"*|*"(404)"*|*InvalidGroup.NotFound*|*InvalidInstanceID.NotFound*|*InvalidVolume.NotFound*|*InvalidNetworkInterfaceID.NotFound*) return 0 ;;
  esac
  return 1
}
must() { call "$@" || die "aws $1 $2: ${ERR:0:300}"; }

# The role carries no managed policy (accept-ec2.md 2.5), read in one place: `load`, which every
# subcommand that reads a manifest passes through; destroy, verify and inventory alone skip it. One there (a
# role of the shape before 2.5, resumed) is a refusal, never detached here: destroy removes it
# with the role. A failed read is the same refusal, whatever AWS answered (a refusal included).
# A run that has not made its role yet has nothing to read: create makes it with none.
no_managed() {
  [ -n "$(m role.made)" ] || return 0
  local e n s=0
  e=$(mktemp "${TMPDIR:-/tmp}/ec2.XXXXXX")
  n=$(aws iam list-attached-role-policies --role-name "$NAME" --query 'length(AttachedPolicies)' --output text 2>"$e") || s=$?
  local err; err=$(head -c 300 "$e"); rm -f "$e"
  [ "$s" = 0 ] || die "the role $NAME's managed policies could not be read ($(tr '\n' ' ' <<<"$err")): destroy first, then create again"
  [ "$n" = 0 ] || die "the role $NAME carries a managed policy ($n attached): destroy first, then create again"
}

# The signed-in account must be the run's: nothing is done in another account.
the_account() {
  must sts get-caller-identity --query Account --output text
  local a=$OUT
  if [ -n "$(m account)" ] && [ "$(m account)" != "$a" ]; then die "signed in to another account than the run's"; fi
  ACCOUNT=$a
}

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

# --- the tag: wr-accept=RUN.CREATION on every thing made; checked before each deletion --------
# CREATION is 128 bits made for this one create and kept in the manifest: it is in every name and
# in the tag, so a run number met twice in a day names other things. (A manifest from before it
# has RUN alone: it can be looked at, and neither gone on with nor destroyed from.)
TAGK=wr-accept
tagged_role() { call iam list-role-tags --role-name "$1" --query "Tags[?Key=='$TAGK'].Value" --output text && [ "$OUT" = "$TAG" ]; }
tagged_profile() { call iam list-instance-profile-tags --instance-profile-name "$1" --query "Tags[?Key=='$TAGK'].Value" --output text && [ "$OUT" = "$TAG" ]; }
tagged_instance() { call ec2 describe-instances --instance-ids "$1" --query "Reservations[0].Instances[0].Tags[?Key=='$TAGK'].Value | [0]" --output text && [ "$OUT" = "$TAG" ]; }
tagged_group() { call ec2 describe-security-groups --group-ids "$1" --query "SecurityGroups[0].Tags[?Key=='$TAGK'].Value | [0]" --output text && [ "$OUT" = "$TAG" ]; }
tagged_bucket() { call s3api get-bucket-tagging --bucket "$1" --expected-bucket-owner "$ACCOUNT" --query "TagSet[?Key=='$TAGK'].Value" --output text && [ "$OUT" = "$TAG" ]; }

# --- SSM: one command, polled to a terminal status with a deadline -----------------------------
# send STEP SECONDS LINE... : the lines run as root under sh; STATUS, CODE, and the output in
# WORK/steps/STEP.out (its standard output, then its standard error).
send() {
  local step=$1 secs=$2; shift 2
  local params; params=$(python3 -I -c 'import json,sys; print(json.dumps({"commands": sys.argv[2:], "executionTimeout": [sys.argv[1]]}))' "$secs" "$@")
  must ssm send-command --instance-ids "$ID" --document-name AWS-RunShellScript --timeout-seconds 120 \
    --comment "$TAGK $RUN $step" --parameters "$params" --query Command.CommandId --output text
  local cid=$OUT deadline=$(( $(date +%s) + secs + 300 ))
  # An interrupted poll leaves this id and consumes the paid step.
  srec "$step" command "$cid"
  say "$step: command sent; polling it to its end (at most $(( (secs + 300) / 60 )) min)"
  STATUS=Pending CODE=""
  while :; do
    nap 10
    if call ssm get-command-invocation --command-id "$cid" --instance-id "$ID" \
         --query '[Status, ResponseCode]' --output text; then
      STATUS=$(cut -f1 <<<"$OUT"); CODE=$(cut -f2 <<<"$OUT")
      case "$STATUS" in Success|Failed|Cancelled|TimedOut) break ;; esac
    elif ! grep -q InvocationDoesNotExist <<<"$ERR"; then
      die "$step: the command's state cannot be read: ${ERR:0:300}"
    fi
    if [ "$(date +%s)" -gt "$deadline" ]; then
      call ssm cancel-command --command-id "$cid" --instance-ids "$ID" || true
      STATUS=DeadlinePassed CODE=""
      break
    fi
  done
  mkdir -p "$WORK/steps"
  must ssm get-command-invocation --command-id "$cid" --instance-id "$ID" --query StandardOutputContent --output text
  printf '%s\n' "$OUT" > "$WORK/steps/$step.out"
  must ssm get-command-invocation --command-id "$cid" --instance-id "$ID" --query StandardErrorContent --output text
  printf '%s\n' "$OUT" >> "$WORK/steps/$step.out"
  say "$step: $STATUS, exit ${CODE:-none}"
}

load() {
  [ -f "$M" ] || die "no manifest in $WORK: create first"
  RUN=$(m run) NAME=$(m name) BUCKET=$(m bucket) ID=$(m instance) CREATION=$(m creation)
  TAG=$RUN${CREATION:+.$CREATION}
  if [ "$(m browser)" = 1 ]; then BUILD_ENV+=" PLAYWRIGHT_BROWSERS_PATH=/home/wrbuild/pw-browsers"; fi
  the_account
  case "$verb" in destroy|verify|inventory) ;; *) no_managed ;; esac
}

# --- bundle ------------------------------------------------------------------------------------
do_bundle() {
  local proof=${1:-}
  case "$proof" in
    ""|signin) ;;
    *) die "bundle, or bundle signin" ;;
  esac
  [ ! -e "$WORK/bundle/accept-bundle-arm64.proved" ] && [ ! -e "$WORK/bundle/accept-bundle-arm64.proved-signin" ] \
    || die "$WORK/bundle has a proved bundle already"
  # A bundle left by a failed proof is built again.
  rm -f "$WORK/bundle/$BUNDLE" "$WORK/bundle/accept-bundle-arm64.sha256"
  bash "$HERE/bundle.sh" "$WORK/bundle" arm64
  # Its proof in a container, as on the machine (no AWS host reached): dry, both harnesses; or
  # the signin mode's, a fake CLI alone.
  bash "$HERE/container.sh" "$WORK/bundle" arm64 "$proof"
}

# --- create ------------------------------------------------------------------------------------
check_bundle() {
  local mode=$1 b=$WORK/bundle/$BUNDLE
  [ -f "$b" ] && [ -f "$WORK/bundle/accept-bundle-arm64.sha256" ] || die "no bundle: run '$0 $WORK bundle' first"
  sha=$(cat "$WORK/bundle/accept-bundle-arm64.sha256")
  [ "$(sha256 "$b")" = "$sha" ] || die "the bundle is not the one its SHA-256 names"
  # codex and claude need the whole proof; signin either (its own proves what signin runs).
  if [ "$(cat "$WORK/bundle/accept-bundle-arm64.proved" 2>/dev/null)" = "$sha" ]; then :
  elif [ "$mode" = signin ] && [ "$(cat "$WORK/bundle/accept-bundle-arm64.proved-signin" 2>/dev/null)" = "$sha" ]; then :
  else die "the bundle has not passed its proof in a container: run '$0 $WORK bundle' again"
  fi
}

do_create() {
  local mode=${1:-} sha="" disk=16 type page browser
  if [ -f "$M" ]; then
    [ "$(m mode)" = "$mode" ] || die "this run's mode is $(m mode)"
  fi
  case "$mode" in
    codex|claude|path-codex|path-claude|signin) check_bundle "$mode" ;;
    build)
      disk=64
      type=$(m type); page=$(m page); browser=$(m browser); LIFETIME_MIN=$(m minutes)
      if [ ! -f "$M" ]; then
        type=${ACCEPT_INSTANCE_TYPE:-c7g.xlarge} page=${ACCEPT_PAGE:-0} LIFETIME_MIN=${ACCEPT_MAX_MIN:-240}
        browser=${ACCEPT_BROWSER:-0}
      fi
      case "$type" in c7g.xlarge|c7g.2xlarge) ;; *) die "ACCEPT_INSTANCE_TYPE: c7g.xlarge or c7g.2xlarge" ;; esac
      [[ "$page" =~ ^[01]$ ]] || die "ACCEPT_PAGE: 0 or 1"
      case "${browser:-0}/$page" in 0/*|1/1) ;; *) die "ACCEPT_BROWSER: 0 or 1 (requires ACCEPT_PAGE=1)" ;; esac
      [[ "$LIFETIME_MIN" =~ ^[1-9][0-9]{1,3}$ && "$LIFETIME_MIN" -ge 30 && "$LIFETIME_MIN" -le 1440 ]] || die "ACCEPT_MAX_MIN: 30 to 1440"
      ;;
    *) die "create codex, claude, path-codex, path-claude, signin or build" ;;
  esac
  if [ -f "$M" ]; then
    [ -z "$(m created)" ] || die "created already (status, run, destroy)"
    say "resuming the create the manifest records"
  else
    mkdir -p "$WORK"
    the_account
    local run creation=${ACCEPT_CREATION:-}
    run=$(date -u +%Y%m%d)-$(python3 -I -c 'import secrets; print(secrets.token_hex(3))')
    [ -n "$creation" ] || creation=$(python3 -I -c 'import secrets; print(secrets.token_hex(16))')
    [[ "$creation" =~ ^[0-9a-f]{32}$ ]] || die "ACCEPT_CREATION: 32 hex digits, made for this create alone"
    { echo "# wr-accept manifest: what this run made, recorded as it was made"
      echo "account=$ACCOUNT"; echo "region=$AWS_REGION"; echo "run=$run"; echo "creation=$creation"; echo "mode=$mode"
      # 58 characters: a bucket may have 63, a role 64.
      echo "name=wr-accept-$run-$creation"; echo "bucket=wr-accept-$run-$creation"; echo "bundle_sha=$sha"
      if [ "$mode" = build ]; then echo "type=$type"; echo "minutes=$LIFETIME_MIN"; echo "page=$page"; echo "browser=$browser"; fi
    } > "$M"
  fi
  load
  [ -n "$CREATION" ] || die "this manifest has no creation mark: not gone on with; look with: $0 $WORK inventory"
  local tag="Key=$TAGK,Value=$TAG"

  # The bucket, the first thing made: only one this run made (none of the name before it), tagged,
  # private. What the manifest says of it tells who owns the names: `bucket.refused` (it was there
  # before: another's), `bucket.asked` alone (asked for, no answer kept: unknown), `bucket.made`.
  if [ -z "$(m bucket.made)" ]; then
    if call s3api head-bucket --bucket "$BUCKET"; then
      [ -n "$(m bucket.asked)" ] || rec bucket.refused exists
      die "a bucket $BUCKET exists already: not known to be this run's"
    fi
    grep -q -e "Not Found" -e "(404)" <<<"$ERR" || die "the bucket name is taken or unreadable: ${ERR:0:200}"
    rec bucket.asked 1
    if ! call s3api create-bucket --bucket "$BUCKET"; then
      case "$ERR" in *BucketAlreadyExists*|*BucketAlreadyOwnedByYou*) rec bucket.refused exists ;; esac
      die "aws s3api create-bucket: ${ERR:0:300}"
    fi
    rec bucket.made 1
  fi
  if [ -z "$(m bucket.tagged)" ]; then
    # us-east-1 answers "created" for a bucket the account has already. The name is this creation's
    # alone; one that carries another tag all the same is not taken.
    if call s3api get-bucket-tagging --bucket "$BUCKET" --expected-bucket-owner "$ACCOUNT" --query "TagSet[?Key=='$TAGK'].Value" --output text; then
      [ "$OUT" = "$TAG" ] || die "the bucket $BUCKET carries another tag: not used"
    else
      grep -q NoSuchTagSet <<<"$ERR" || die "the bucket's tags cannot be read: ${ERR:0:200}"
    fi
    must s3api put-bucket-tagging --bucket "$BUCKET" --expected-bucket-owner "$ACCOUNT" --tagging "TagSet=[{$tag}]"
    rec bucket.tagged 1
  fi
  # On a resume too: nothing existing is used before its tag is read again.
  tagged_bucket "$BUCKET" || die "the bucket $BUCKET does not carry $TAGK=$TAG: not used"
  must s3api put-public-access-block --bucket "$BUCKET" --expected-bucket-owner "$ACCOUNT" --public-access-block-configuration \
    BlockPublicAcls=true,IgnorePublicAcls=true,BlockPublicPolicy=true,RestrictPublicBuckets=true
  if [ "$mode" != build ] && [ -z "$(m bundle.put)" ]; then
    must s3api put-object --bucket "$BUCKET" --key "bundle/$BUNDLE" --body "$WORK/bundle/$BUNDLE" --expected-bucket-owner "$ACCOUNT"
    rec bundle.put 1
  fi

  # The Claude half's one secret: its exact ARN (the name and AWS's six-character suffix), looked
  # up without its value, of this account and region, under AWS's own key (a key of its own would
  # need a kms grant this role does not get).
  if [ "${mode#path-}" = claude ] && [ -z "$(m secret)" ]; then
    must secretsmanager describe-secret --secret-id "$SECRET_NAME" --query '[ARN, KmsKeyId]' --output text
    local arn kms
    arn=$(cut -f1 <<<"$OUT") kms=$(cut -f2 <<<"$OUT")
    [[ "$arn" =~ ^arn:aws:secretsmanager:us-east-1:${ACCOUNT}:secret:"$SECRET_NAME"-[A-Za-z0-9]{6}$ ]] \
      || die "the secret's ARN is not of $SECRET_NAME in this account and us-east-1"
    case "$kms" in None|"") ;; *) die "the secret names a KMS key of its own; the role is granted the secret alone, no kms (accept-ec2.md 2.2)" ;; esac
    rec secret "$arn"
  fi

  # The role: EC2 only; the one bundle read, the run's evidence written; for codex inference on
  # the run's model and its review's, short-term keys only, no secret (accept-ec2.md section
  # 2.1); for claude the one secret's value, nothing of Bedrock (section 2.2). No Get*/List* of
  # Bedrock or S3.
  # Every mode: what SSM's agent needs to be reached by Run Command, and nothing it could read
  # the account with (section 2.5): no managed policy is attached.
  local trust policy
  trust='{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}'
  policy=$(python3 -I -c 'import json,sys
mode, a, b, r, model, review, secret = sys.argv[1:8]
if mode == "claude" and not secret.startswith("arn:aws:secretsmanager:us-east-1:"):
    sys.exit("no secret ARN recorded for the Claude half")
codex = [
  {"Sid": "InferenceOnTheTwoModels", "Effect": "Allow", "Action": "bedrock-mantle:CreateInference",
   "Resource": f"arn:aws:bedrock-mantle:us-east-1:{a}:project/*",
   "Condition": {"StringEquals": {"bedrock-mantle:Model": [model, review]}}},
  {"Sid": "ShortTermKeysOnly", "Effect": "Allow", "Action": "bedrock-mantle:CallWithBearerToken", "Resource": "*",
   "Condition": {"StringEquals": {"bedrock-mantle:BearerTokenType": "SHORT_TERM"}}}]
claude = [{"Sid": "TheKey", "Effect": "Allow", "Action": "secretsmanager:GetSecretValue", "Resource": secret}]
# The SSM agent (accept-ec2.md 2.5): its heartbeat, its channels to the service (Run Command
# and Session Manager), and the older way Run Command reaches it, the message delivery service.
agent = [{"Sid": "TheAgent", "Effect": "Allow", "Resource": "*", "Action": [
  "ssm:UpdateInstanceInformation",
  "ssmmessages:CreateControlChannel", "ssmmessages:CreateDataChannel",
  "ssmmessages:OpenControlChannel", "ssmmessages:OpenDataChannel",
  "ec2messages:AcknowledgeMessage", "ec2messages:DeleteMessage", "ec2messages:FailMessage",
  "ec2messages:GetEndpoint", "ec2messages:GetMessages", "ec2messages:SendReply"]}]
source = "source.tar.gz" if mode == "build" else "bundle/accept-bundle-arm64.tar.gz"
print(json.dumps({"Version": "2012-10-17", "Statement": {"codex": codex, "claude": claude, "signin": [], "build": []}[mode] + agent + [
  {"Sid": "TheBundle", "Effect": "Allow", "Action": "s3:GetObject",
   "Resource": f"arn:aws:s3:::{b}/{source}"},
  {"Sid": "TheEvidence", "Effect": "Allow", "Action": "s3:PutObject", "Resource": f"arn:aws:s3:::{b}/out/{r}/*"}]}))' \
    "${mode#path-}" "$ACCOUNT" "$BUCKET" "$RUN" "$MODEL_ID" "$REVIEW_MODEL_ID" "$(m secret)")
  if [ -z "$(m role.made)" ]; then
    if call iam get-role --role-name "$NAME"; then die "a role $NAME exists already: not this run's"; fi
    gone || die "iam get-role: ${ERR:0:200}"
    must iam create-role --role-name "$NAME" --assume-role-policy-document "$trust" --tags "$tag"
    rec role.made 1
  fi
  tagged_role "$NAME" || die "the role $NAME does not carry $TAGK=$TAG: not used"
  must iam put-role-policy --role-name "$NAME" --policy-name "$NAME" --policy-document "$policy"
  rec role.policy 1
  if [ -z "$(m profile.made)" ]; then
    if call iam get-instance-profile --instance-profile-name "$NAME"; then die "an instance profile $NAME exists already: not this run's"; fi
    gone || die "iam get-instance-profile: ${ERR:0:200}"
    must iam create-instance-profile --instance-profile-name "$NAME" --tags "$tag"
    rec profile.made 1
  fi
  tagged_profile "$NAME" || die "the instance profile $NAME does not carry $TAGK=$TAG: not used"
  if [ -z "$(m profile.role)" ]; then
    must iam add-role-to-instance-profile --instance-profile-name "$NAME" --role-name "$NAME"
    rec profile.role 1
  fi

  # The group: no inbound rule, in the default VPC.
  if [ -z "$(m sg)" ]; then
    must ec2 describe-vpcs --filters Name=isDefault,Values=true --query 'Vpcs[0].VpcId' --output text
    local vpc=$OUT
    [ "$vpc" != None ] || die "no default VPC in us-east-1"
    must ec2 describe-security-groups --filters "Name=group-name,Values=$NAME" "Name=vpc-id,Values=$vpc" --query 'SecurityGroups[].GroupId' --output text
    [ -z "$OUT" ] || die "a group $NAME exists already: not this run's"
    must ec2 create-security-group --group-name "$NAME" --description "wr-accept: no inbound" --vpc-id "$vpc" \
      --tag-specifications "ResourceType=security-group,Tags=[{$tag}]" --query GroupId --output text
    rec sg "$OUT"
  fi
  tagged_group "$(m sg)" || die "the group $(m sg) does not carry $TAGK=$TAG: not used"

  # The instance: the run's client token (a lost answer is recovered by the same call), its own
  # end after LIFETIME_MIN (shutdown, then terminate), IMDSv2 only.
  if [ -z "$(m instance)" ]; then
    # t4g.small (2 GiB); ACCEPT_INSTANCE_TYPE=t4g.medium (4 GiB) when the dry steps ran out of memory.
    # The image and the type are recorded before the launch, so a resumed launch (the same client
    # token) asks for the same instance.
    if [ -z "$(m type)" ]; then
      local t=${ACCEPT_INSTANCE_TYPE:-t4g.small}
      case "$t" in t4g.small|t4g.medium) ;; *) die "ACCEPT_INSTANCE_TYPE: t4g.small or t4g.medium" ;; esac
      rec type "$t"
    fi
    if [ -z "$(m ami)" ]; then
      must ssm get-parameter --name "$AMI_PARAM" --query Parameter.Value --output text
      rec ami "$OUT"
    fi
    local TYPE ami ud deadline=$(( $(date +%s) + 180 ))
    TYPE=$(m type) ami=$(m ami)
    ud=$(printf '#!/bin/bash\nshutdown -h +%s\n' "$LIFETIME_MIN")
    while :; do
      if call ec2 run-instances --client-token "$TAG" --image-id "$ami" --instance-type "$TYPE" \
          --iam-instance-profile "Name=$NAME" --security-group-ids "$(m sg)" \
          --metadata-options HttpTokens=required,HttpPutResponseHopLimit=1,HttpEndpoint=enabled \
          --block-device-mappings '[{"DeviceName":"/dev/sda1","Ebs":{"VolumeSize":'"$disk"',"VolumeType":"gp3","Encrypted":true,"DeleteOnTermination":true}}]' \
          --instance-initiated-shutdown-behavior terminate --user-data "$ud" \
          --tag-specifications "ResourceType=instance,Tags=[{$tag}]" "ResourceType=volume,Tags=[{$tag}]" \
            "ResourceType=network-interface,Tags=[{$tag}]" \
          --query 'Instances[0].InstanceId' --output text; then
        rec instance "$OUT"; break
      fi
      # The one error waited out: the new profile not yet usable by EC2.
      grep -qi "instance profile" <<<"$ERR" && [ "$(date +%s)" -lt "$deadline" ] || die "run-instances: ${ERR:0:300}"
      say "the instance profile is not usable yet; trying again in 10 s"; nap 10
    done
  fi
  ID=$(m instance)
  local deadline=$(( $(date +%s) + 600 ))
  while :; do
    if call ec2 describe-instances --instance-ids "$ID" --output text \
        --query "Reservations[0].Instances[0].[State.Name, BlockDeviceMappings[0].Ebs.VolumeId, NetworkInterfaces[0].NetworkInterfaceId, LaunchTime, Tags[?Key=='$TAGK'].Value | [0]]"; then
      [ "$(cut -f5 <<<"$OUT")" = "$TAG" ] || die "the instance does not carry $TAGK=$TAG: not used"
      [ "$(cut -f1 <<<"$OUT")" = running ] && break
    elif [[ "$ERR" != *"(InvalidInstanceID.NotFound)"* ]]; then
      die "describe-instances: ${ERR:0:300}"
    fi
    [ "$(date +%s)" -lt "$deadline" ] || die "the instance is not running after 10 min"
    nap 10
  done
  [ -n "$(m volume)" ] || rec volume "$(cut -f2 <<<"$OUT")"
  [ -n "$(m eni)" ] || rec eni "$(cut -f3 <<<"$OUT")"
  [ -n "$(m launched)" ] || rec launched "$(cut -f4 <<<"$OUT")"
  must ec2 describe-instance-attribute --instance-id "$ID" --attribute instanceInitiatedShutdownBehavior \
    --query InstanceInitiatedShutdownBehavior.Value --output text
  [ "$OUT" = terminate ] || die "the instance's shutdown behaviour is $OUT, not terminate: destroy now"
  say "instance running; shutdown behaviour: terminate"

  # SSM Online, then the instance's own end: the scheduled shutdown is there.
  deadline=$(( $(date +%s) + 900 ))
  while :; do
    must ssm describe-instance-information --filters "Key=InstanceIds,Values=$ID" --query 'InstanceInformationList[0].PingStatus' --output text
    [ "$OUT" = Online ] && break
    [ "$(date +%s)" -lt "$deadline" ] || die "SSM does not see the instance Online after 15 min: destroy now"
    nap 15
  done
  say "SSM: Online"
  # The command substitutions run on the instance.
  # shellcheck disable=SC2016
  send created-check 120 'for i in $(seq 30); do [ -f /run/systemd/shutdown/scheduled ] && break; sleep 5; done' \
    'cat /run/systemd/shutdown/scheduled' 'echo "now $(date -u +%s)"'
  local usec; usec=$(sed -n 's/^USEC=//p' "$WORK/steps/created-check.out")
  [ "$STATUS" = Success ] && [ -n "$usec" ] || die "no scheduled shutdown on the machine: destroy now"
  local now; now=$(sed -n 's/^now //p' "$WORK/steps/created-check.out")
  if ! [[ "$usec" =~ ^[1-9][0-9]{15}$ && "$now" =~ ^[1-9][0-9]{9}$ ]] ||
     ! grep -qx MODE=poweroff "$WORK/steps/created-check.out" ||
     (( usec / 1000000 <= now || usec / 1000000 > now + LIFETIME_MIN * 60 + 1 )); then
    die "wrong shutdown timer: destroy now"
  fi
  if [ "$mode" = build ]; then build_setup "$page"; fi
  rec expires "$(( usec / 1000000 ))"
  rec created 1
  say "created: run $RUN; the machine ends itself at $(date -u -r "$(( usec / 1000000 ))" +%H:%MZ 2>/dev/null || date -u -d "@$(( usec / 1000000 ))" +%H:%MZ)"
  if [ "$mode" = build ]; then say "next: $0 $WORK put COMMIT"; else say "next: $0 $WORK run setup"; fi
}

# --- build: the manager's commit and commands, without a harness or a key ----------------------
# Only setup and dependency fetch can reach the proxy. A command gets its own loopback,
# including for tests that listen on arbitrary ports, and a cgroup that ends with the command.
# Probe and command use the same mounts. Only the checkout survives a run writable.
BUILD_UNIT="systemd-run -qG --wait --pipe --uid=wrbuild --working-directory=/home/wrbuild/src \
-p PrivateNetwork=yes -p NoNewPrivileges=yes -p ProtectSystem=strict -p ProtectHome=read-only \
-p ReadWritePaths=/home/wrbuild/src \
-p PrivateTmp=yes -p PrivateDevices=yes -p TasksMax=10000 -p TimeoutStopSec=5"
BUILD_ENV="/usr/bin/env -i HOME=/home/wrbuild PATH=/home/wrbuild/.cargo/bin:/home/wrbuild/node/bin:/home/wrbuild/git/bin:/usr/bin:/bin"
# The quoted programs expand on the instance.
# shellcheck disable=SC2016
build_setup() {
  local page=$1 hosts="static.rust-lang.org index.crates.io static.crates.io" tools=true packages=""
  if [ "$page" = 1 ]; then
    hosts="$hosts nodejs.org registry.npmjs.org"
    tools='file=node-v24.16.0-linux-arm64.tar.xz
base=https://nodejs.org/dist/v24.16.0
curl -fsS "$base/$file" -o "$file"
curl -fsS "$base/SHASUMS256.txt" | grep "  $file$" | sha256sum -c -
mkdir -p node
tar -xJf "$file" -C node --strip-components=1
npm install --ignore-scripts --no-fund --no-audit --prefix "$HOME/node" -g pnpm@12.18.0
test "$(node -v)" = v24.16.0
test "$(pnpm -v)" = 12.18.0'
  fi
  # Playwright 1.65.2 install-deps chromium on ubuntu24.04-arm64 (chromium and tools).
  if [ "$(m browser)" = 1 ]; then
    hosts="$hosts cdn.playwright.dev storage.googleapis.com playwright.download.prss.microsoft.com"
    packages='
apt-get install -y -qq --no-install-recommends libasound2t64 libatk-bridge2.0-0t64 libatk1.0-0t64 libatspi2.0-0t64 \
  libcairo2 libcups2t64 libdbus-1-3 libdrm2 libgbm1 libglib2.0-0t64 libnspr4 libnss3 libpango-1.0-0 libx11-6 libxcb1 \
  libxcomposite1 libxdamage1 libxext6 libxfixes3 libxkbcommon0 libxrandr2 xvfb fonts-noto-color-emoji fonts-unifont \
  libfontconfig1 libfreetype6 xfonts-cyrillic xfonts-scalable fonts-liberation fonts-ipafont-gothic fonts-wqy-zenhei \
  fonts-tlwg-loma-otf fonts-freefont-ttf >/dev/null'
  fi
  send build-setup 1200 'set -e; export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq build-essential curl python3-boto3 iptables xz-utils openssl pkg-config libssl-dev sqlite3 zlib1g-dev >/dev/null'"$packages"'
# Ubuntu 24.04 ships Git 2.43. The code reader needs --no-lazy-fetch (2.45).
curl -fsS https://www.kernel.org/pub/software/scm/git/git-2.55.1.tar.xz -o /opt/git.tar.xz
echo "7bc345dba23c9089fa71bcf4e793d13d204fdc99b96abc118b3a29c18159eb16  /opt/git.tar.xz" | sha256sum -c -
chmod 644 /opt/git.tar.xz
id wrbuild >/dev/null 2>&1 || useradd -m wrbuild
for f in /etc/cron.deny /etc/at.deny; do echo wrbuild >> "$f"; done
systemctl mask --now systemd-resolved.service
rm -f /etc/resolv.conf
echo nameserver 169.254.169.253 >/etc/resolv.conf
for t in iptables ip6tables; do
  "$t" -I OUTPUT -m owner --uid-owner wrbuild -j REJECT
  "$t" -I OUTPUT -m owner --uid-owner wrbuild -o lo -p tcp --dport 8899 -j ACCEPT
done' \
    "cat >/opt/wr-proxy.py <<'PROXY'
$(cat "$HERE/proxy.py")
PROXY
systemctl stop wr-proxy.service 2>/dev/null || true
systemd-run -G --unit=wr-proxy --uid=nobody /usr/bin/python3 -I /opt/wr-proxy.py 8899 $hosts" \
    'for i in $(seq 50); do curl -s -o /dev/null http://127.0.0.1:8899 && break; sleep 0.1; done
runuser -u wrbuild -- '"$BUILD_ENV"' \
  https_proxy=http://127.0.0.1:8899 HTTPS_PROXY=http://127.0.0.1:8899 bash -eu -o pipefail <<'"'"'TOOLS'"'"'
cd "$HOME"
tar -xJf /opt/git.tar.xz
make -C git-2.55.1 -j4 prefix="$HOME/git" NO_RUST=1 NO_GETTEXT=1 NO_TCLTK=1 NO_CURL=1 NO_EXPAT=1 install >/dev/null
base=https://static.rust-lang.org/rustup/dist/aarch64-unknown-linux-gnu
curl -fsS "$base/rustup-init" -o rustup-init
hash=$(curl -fsS "$base/rustup-init.sha256" | cut -d" " -f1)
echo "$hash  rustup-init" | sha256sum -c -
chmod +x rustup-init
./rustup-init -y --no-modify-path --profile minimal --default-toolchain 1.100.0
rustc --version | grep "^rustc 1\.100\.0 "' \
    "$tools" 'mkdir -p src
TOOLS
host=static.crates.io
ip=$(getent ahostsv4 "$host" | head -1 | cut -d" " -f1)
test -n "$ip"
curl -sS --noproxy "*" --max-time 20 --resolve "$host:443:$ip" -o /dev/null "https://$host/"
runuser -u wrbuild -- bash -eu -s -- "$host" "$ip" <<'"'"'CHECK'"'"'
for url in "https://$1/" http://169.254.169.254/ "http://[fd00:ec2::254]/"; do
  rc=0
  curl -s --noproxy "*" --resolve "$1:443:$2" --max-time 5 -o /dev/null "$url" || rc=$?
  [ "$rc" = 7 ] || { echo "direct $url: curl $rc, expected 7"; exit 1; }
done
if getent hosts "$1" >/dev/null; then echo "direct DNS succeeded"; exit 1; fi
proxy=http://127.0.0.1:8899
refusal=$(curl -sv --proxy "$proxy" --max-time 10 -o /dev/null https://example.com/ 2>&1 || true)
grep -q "403 Refused by the accept proxy" <<<"$refusal"
curl -sS --proxy "$proxy" --max-time 20 -o /dev/null "https://$1/"
CHECK' \
    "$BUILD_UNIT -- $BUILD_ENV CARGO_NET_OFFLINE=true git --no-lazy-fetch version" \
    "$BUILD_UNIT -- /usr/bin/python3 -I - <<'CHECK'" \
    'import errno, socket, sys, tempfile
if [name for _, name in socket.if_nameindex()] != ["lo"]:
    sys.exit("expected only loopback")
with tempfile.TemporaryFile(dir="."), tempfile.TemporaryFile(dir="/tmp"):
    pass
try:
    with tempfile.TemporaryFile(dir="/home/wrbuild"):
        sys.exit("home writable")
except OSError as e:
    if e.errno != errno.EROFS:
        raise
CHECK'
  [ "$STATUS" = Success ] || die "build setup failed: read $WORK/steps/build-setup.out; destroy now"
}

build_ready() {
  [ "$(m mode)" = build ] && [ "$(m created)" = 1 ] && [ -z "$(m destroyed)" ] || die "create build first"
  load
  (( $(date +%s) + $1 + 300 < $(m expires) )) || die "the machine ends before $verb could"
}

do_put() {
  local repo commit archive=$WORK/source.tar.gz page=true probe=""
  repo=$(git -C "$HERE" rev-parse --show-toplevel)
  commit=$(git -C "$repo" rev-parse --verify --end-of-options "${1:?put COMMIT}^{commit}") || die "no such commit"
  git -C "$repo" show "$commit:mise.toml" | grep -qx 'rust = "1.100.0"' || die "this build needs mise.toml's rust 1.100.0"
  if [ "$(m page)" = 1 ]; then
    git -C "$repo" show "$commit:mise.toml" | grep -qx 'node = "24"' || die "different node pin"
    git -C "$repo" show "$commit:mise.toml" | grep -qx 'pnpm = "12.18.0"' || die "different pnpm pin"
    page='cd frontend/web && pnpm install --frozen-lockfile --ignore-scripts --store-dir=./.pnpm-store'
  fi
  build_ready 900
  if [ "$(m browser)" = 1 ]; then
    # Keep the install log out of SSM's bounded stdout ahead of the digests.
    page="exec >&2; $page && node_modules/.bin/playwright install chromium"
    probe="
$BUILD_UNIT -- $BUILD_ENV CARGO_NET_OFFLINE=true bash -ec 'mkdir -p .local/perf/approvals
sha256sum ../pw-browsers/chromium_headless_shell-*/chrome-headless-shell-linux-arm64/chrome-headless-shell \
  ../pw-browsers/chromium-*/chrome-linux-arm64/chrome ../pw-browsers/ffmpeg-*/ffmpeg-linux > .local/perf/approvals/browser.sha256
cat .local/perf/approvals/browser.sha256'
$BUILD_UNIT -- $BUILD_ENV CARGO_NET_OFFLINE=true node -e 'require(\"./frontend/web/node_modules/@playwright/test\").chromium.launch({headless:true}).then(async b=>{await b.newPage(); await b.close()})'"
  fi
  git -C "$repo" archive --format=tar.gz "$commit" -- . ':(glob,exclude)**/.env' ':(glob,exclude)**/.env.*' > "$archive"
  local sha; sha=$(sha256 "$archive")
  rec commit ""
  must s3api put-object --bucket "$BUCKET" --key source.tar.gz --body "$archive" --expected-bucket-owner "$ACCOUNT"
  send put 900 'set -e' \
    "python3 -I -c 'import boto3; boto3.client(\"s3\", region_name=\"us-east-1\").download_file(\"$BUCKET\", \"source.tar.gz\", \"/root/source.tar.gz\", ExtraArgs={\"ExpectedBucketOwner\":\"$ACCOUNT\"})'" \
    "echo '$sha  /root/source.tar.gz' | sha256sum -c -" \
    'systemd-run -qG --wait --pipe --uid=wrbuild -p NoNewPrivileges=yes -p RuntimeMaxSec=870 \
  '"$BUILD_ENV"' \
  CARGO_HTTP_PROXY=http://127.0.0.1:8899 HTTPS_PROXY=http://127.0.0.1:8899 https_proxy=http://127.0.0.1:8899 \
  bash -ec "cd /home/wrbuild; rm -rf src; mkdir src; cd src; tar --no-same-owner -xzf -; cargo fetch --locked; '"$page"'" </root/source.tar.gz'"$probe"
  [ "$STATUS" = Success ] || die "put failed: read $WORK/steps/put.out"
  rec commit "$commit"
  say "ready: $commit"
}

# Only the argument vector goes into the unprivileged command. Keep it opaque through
# SSM, sh and systemd (which otherwise expands dollar signs). No test output through SSM.
build_result() {
  local secs=180 suffix=tar.gz stderr=""
  if [ "$verb" = run ]; then
    [ "${1:-}" = -- ] && [ "$#" -gt 1 ] || die "run -- COMMAND..."
    shift
    secs=${ACCEPT_SECONDS:-1800} suffix=log stderr='2>&1'
    [[ "$secs" =~ ^[1-9][0-9]{0,4}$ && "$secs" -le 86400 ]] || die "ACCEPT_SECONDS: 1 to 86400"
  else
    [ "$#" = 1 ] && [[ "$1" != /* && "/$1/" != */../* && -n "$1" ]] || die "fetch a relative path"
    set -- tar -czf - -- "$1"
  fi
  [ -n "$(m commit)" ] || die "put a commit first"
  build_ready "$((secs + 120))"
  local step name args
  step="$verb-$(python3 -I -c 'import secrets; print(secrets.token_hex(5))')"
  name="$step.$suffix"
  args=$(python3 -I -c 'import base64,json,sys; print(base64.b64encode(json.dumps(sys.argv[1:]).encode()).decode())' "$@")
  srec "$step" commit "$(m commit)"
  send "$step" "$((secs + 120))" 'set -e; umask 077' \
    "rc=0
$BUILD_UNIT -p RuntimeMaxSec=$((secs+10)) \
$BUILD_ENV CARGO_NET_OFFLINE=true \
timeout -k 5 $secs python3 -I -c 'import base64,json,os,sys; a=json.loads(base64.b64decode(sys.argv[1])); os.execvp(a[0],a)' $args \
</dev/null >/root/$name $stderr || rc=\$?
python3 -I -c 'import boto3; boto3.client(\"s3\",region_name=\"us-east-1\").put_object(Bucket=\"$BUCKET\",Key=\"out/$RUN/$name\",Body=open(\"/root/$name\",\"rb\"),ExpectedBucketOwner=\"$ACCOUNT\")'
sha256sum /root/$name
exit \"\$rc\""
  srec "$step" status "$STATUS"; srec "$step" code "${CODE:-none}"
  local sha dest=$WORK/out/$name
  sha=$(sed -n "s|  /root/$name\$||p" "$WORK/steps/$step.out")
  if ! [[ "$sha" =~ ^[0-9a-f]{64}$ && "$CODE" =~ ^(0|[1-9][0-9]{0,2})$ ]] ||
     ! { [ "$STATUS:$CODE" = Success:0 ] || { [ "$STATUS" = Failed ] && (( CODE > 0 && CODE <= 255 )); }; }; then
    die "$step: incomplete result; read $WORK/steps/$step.out"
  fi
  mkdir -p "$WORK/out"
  must s3api get-object --bucket "$BUCKET" --key "out/$RUN/$name" --expected-bucket-owner "$ACCOUNT" "$dest.part"
  [ "$(sha256 "$dest.part")" = "$sha" ] || die "$step: digest mismatch"
  mv "$dest.part" "$dest"
  say "$step: $dest"
  if [ "$verb" = fetch ] && [ "$CODE" = 0 ]; then extract "$step" "$dest"; fi
  echo "remote exit: $CODE"
  return "$CODE"
}

# --- run ---------------------------------------------------------------------------------------
# A step's record: WORK/steps/STEP.rec, key=value (status, code, verdict.CASE, archive, sha,
# collected).
sr() { local f=$WORK/steps/$1.rec; [ -f "$f" ] && sed -n "s/^$2=//p" "$f" | tail -n 1 || true; }
srec() { mkdir -p "$WORK/steps"; printf '%s=%s\n' "$2" "$3" >> "$WORK/steps/$1.rec"; }

step_def() {  # sets HARNESS MODE CASES SECS PAID NEEDS
  PAID=0 NEEDS=""
  case " $STEPS " in *" $1 "*) ;; *) die "no step $1 (steps: $STEPS)" ;; esac
  local mode; mode=$(m mode)
  case "$mode/$1" in
    */setup) HARNESS="" MODE="" CASES="" SECS=1500 ;;
    path-*/rehearse) HARNESS=${mode#path-} MODE=dry CASES=cli_path SECS=2400 NEEDS="setup:pass" ;;
    path-*/live) HARNESS=${mode#path-} MODE=live CASES=cli_path SECS=3600 PAID=1 NEEDS="rehearse:pass" ;;
    */dry-claude) HARNESS=claude MODE=dry CASES=tool,own_cli,approve,question,stop,decline,cancel,file,rate_limit SECS=2400 NEEDS="setup:pass" ;;
    claude/paid-1) HARNESS=claude MODE=live CASES=tool SECS=900 PAID=1 NEEDS="dry-claude:pass" ;;
    claude/paid-2) HARNESS=claude MODE=live CASES=own_cli SECS=900 PAID=1 NEEDS="paid-1:pass" ;;
    claude/paid-3) HARNESS=claude MODE=live CASES=approve,question,stop,decline,cancel,file SECS=1800 PAID=1 NEEDS="paid-1:pass paid-2:ended" ;;
    codex/dry-codex) HARNESS=codex MODE=dry CASES=tool,own_cli,own_cli_hint,escalate,question,stop,file,rate_limit,unauthorized,review_fails SECS=2400 NEEDS="setup:pass" ;;
    codex/paid-1) HARNESS=codex MODE=live CASES=tool SECS=900 PAID=1 NEEDS="dry-codex:pass" ;;
    codex/paid-2) HARNESS=codex MODE=live CASES=own_cli SECS=900 PAID=1 NEEDS="paid-1:pass" ;;
    codex/paid-3) HARNESS=codex MODE=live CASES=own_cli_hint SECS=900 PAID=1 NEEDS="paid-1:pass paid-2:ended" ;;
    codex/paid-4) HARNESS=codex MODE=live CASES=escalate,question,stop,file SECS=1800 PAID=1 NEEDS="paid-1:pass paid-3:ended" ;;
    # One verdict: the controls (the fixture believed); the cases measure and have none.
    signin/measure) HARNESS=claude MODE=signin CASES=controls SECS=3600 NEEDS="setup:pass" ;;
    *) die "no step $1 (steps: $STEPS)" ;;
  esac
}

# passed STEP: Success, exit 0, every asked case PASS. ended STEP: exit 0 or 1 (a case's FAIL is
# a finding), every asked case with a verdict, not STOPPED.
judge() {
  local step=$1 want=$2 c v
  [ -f "$WORK/steps/$step.rec" ] || { echo "$step has not run"; return 1; }
  step_def "$step"
  local status code; status=$(sr "$step" status) code=$(sr "$step" code)
  if [ "$step" = setup ]; then
    [ "$status" = Success ] && [ "$code" = 0 ] || { echo "setup: $status, exit $code"; return 1; }
    return 0
  fi
  [ -z "$(sr "$step" broken)" ] || { echo "$step is broken: $(sr "$step" broken)"; return 1; }
  [ "$(sr "$step" collected)" = yes ] || { echo "$step's archive is not collected"; return 1; }
  for c in ${CASES//,/ }; do
    v=$(sr "$step" "verdict.$c")
    case "$want" in
      pass)
        [ "$v" = "PASS" ] || { echo "$step: case $c is ${v:-without a verdict}, PASS needed"; return 1; } ;;
      ended) case "$v" in PASS|FAIL|NOT_TRIGGERED) ;; *) echo "$step: case $c is ${v:-without a verdict}"; return 1 ;; esac ;;
    esac
  done
  case "$want" in
    pass) [ "$status" = Success ] && [ "$code" = 0 ] || { echo "$step: $status, exit $code; Success and 0 needed"; return 1; } ;;
    ended) [ "$code" = 0 ] || [ "$code" = 1 ] || { echo "$step: exit $code (2 broken, 3 stopped)"; return 1; } ;;
  esac
}

may_run() {  # may_run STEP: says why not, or nothing
  local step=$1 s n
  step_def "$step"
  if [ "$PAID" = 1 ] && [ -f "$WORK/steps/$step.rec" ]; then echo "$step ran already (a paid step runs once)"; return 1; fi
  for s in $STEPS; do
    [ "$s" = "$step" ] && break
    if [ -f "$WORK/steps/$s.rec" ] && [ "$s" != setup ] && [ "$(sr "$s" collected)" != yes ] && [ "$(sr "$s" collected)" != none ]; then
      echo "$s's archive is not collected: $0 $WORK collect $s"; return 1
    fi
  done
  for n in $NEEDS; do judge "${n%%:*}" "${n#*:}" || return 1; done
  step_def "$step"
}

do_run() {
  local step=${1:?a step: $STEPS}
  step_def "$step"
  load
  [ "$(m created)" = 1 ] || die "the machine is not created"
  [ "$(date +%s)" -lt "$(( $(m expires) - SECS - 300 ))" ] || die "the machine ends before $step could: destroy, then create again"
  local why; why=$(may_run "$step") || die "$step may not run: $why"
  step_def "$step"
  [ ! -f "$WORK/steps/$step.rec" ] || mv "$WORK/steps/$step.rec" "$WORK/steps/$step.rec.$(date +%s)"
  srec "$step" started "$(date -u +%FT%TZ)"
  if [ "$step" = setup ]; then
    local setup="bash /opt/accept/machine/setup.sh"
    if [[ "$(m mode)" == path-* ]]; then setup="$setup path"; fi
    send setup "$SECS" 'set -e' \
      'export DEBIAN_FRONTEND=noninteractive; apt-get update -qq; apt-get install -y -qq python3-boto3 >/dev/null' \
      "python3 -I -c 'import boto3,sys; boto3.client(\"s3\", region_name=\"us-east-1\").download_file(sys.argv[1], \"bundle/$BUNDLE\", \"/root/$BUNDLE\")' $BUCKET" \
      "echo '$(m bundle_sha)  /root/$BUNDLE' | sha256sum -c -" \
      'test ! -e /opt/accept' \
      "tar --no-same-owner -xzf /root/$BUNDLE -C /opt" \
      "$setup" \
      "$( [ "$(m mode)" = signin ] && echo 'bash /opt/accept/machine/signin.sh setup' || echo true)"
    srec setup status "$STATUS"; srec setup code "${CODE:-none}"
    tail -n 5 "$WORK/steps/setup.out"
    # The mode's own first step comes next.
    local first; first=$(cut -d' ' -f2 <<<"$STEPS")
    if judge setup pass >/dev/null; then say "setup: done; next: $0 $WORK run $first"; else die "setup did not pass: read $WORK/steps/setup.out"; fi
    return 0
  fi
  local rid="$RUN-$step" log="/var/lib/accept/$RUN-$step.log"
  [ "$PAID" = 1 ] && say "$step is PAID: $MODE $HARNESS, cases $CASES"
  local script="run.sh $MODE $HARNESS $CASES"
  [ "$MODE" != signin ] || script="signin.sh measure"
  # Root keeps the whole log on the machine; only the script's own lines come back.
  send "$step" "$SECS" 'install -d -m 0700 /var/lib/accept' \
    "ACCEPT_RUN_ID=$rid bash /opt/accept/machine/$script > $log 2>&1; c=\$?; grep '^run: ' $log | tail -n 80; exit \$c"
  srec "$step" status "$STATUS"; srec "$step" code "${CODE:-none}"
  # Nothing free-form is taken from the machine's output: a verdict is a fixed word for an asked
  # case, once; the archive's name must be the one derived from the run and the step, its digest
  # 64 hex digits. Any other line of these two kinds marks the step broken.
  local line c v want; want=$(archive_of "$step")
  while IFS= read -r line; do
    case "$line" in
      "run: verdict "*)
        if [[ "$line" =~ ^run:\ verdict\ ([a-z_0-9]+)\ (PASS|FAIL|NOT_TRIGGERED|INVALID|STOPPED)$ ]]; then
          c=${BASH_REMATCH[1]} v=${BASH_REMATCH[2]}
          if [[ "$c" != cli_path && "$v" = INVALID || "$c" = cli_path && ( "$v" = STOPPED || "$v" = NOT_TRIGGERED ) ]]; then
            srec "$step" broken "unexpected verdict"
          elif [[ ",$CASES," == *",$c,"* ]] && [ -z "$(sr "$step" "verdict.$c")" ]; then
            srec "$step" "verdict.$c" "$v"; say "$step: $c $v"
          else srec "$step" broken "a verdict for a case not asked, or twice"; fi
        else srec "$step" broken "a verdict line not of the fixed form"; fi ;;
      "run: evidence "*)
        if [[ "$line" =~ ^run:\ evidence\ ([^\ ]+)\ sha256\ ([0-9a-f]{64})$ ]] && [ "${BASH_REMATCH[1]}" = "$want" ] && [ -z "$(sr "$step" sha)" ]; then
          srec "$step" archive "$want"; srec "$step" sha "${BASH_REMATCH[2]}"
        else srec "$step" broken "an evidence line not naming $want with one digest"; fi ;;
    esac
  done < "$WORK/steps/$step.out"
  [ -z "$(sr "$step" broken)" ] || say "$step: BROKEN: $(sr "$step" broken)"
  do_collect_step "$step"
  if judge "$step" pass >/dev/null 2>&1; then say "$step: passed"; else say "$step: not passed: $(judge "$step" pass || true)"; fi
  local next="" s found=0
  for s in $STEPS; do
    if [ "$found" = 1 ] && may_run "$s" >/dev/null 2>&1; then next=$s; break; fi
    [ "$s" = "$step" ] && found=1
  done
  if [ -n "$next" ]; then say "may run next: $next"; else say "no further step may run: read the evidence in $WORK/out, then destroy"; fi
}

# --- collect -----------------------------------------------------------------------------------
# The archive a step's run writes: derived from the run and the step alone.
archive_of() { step_def "$1"; echo "accept-$HARNESS-$MODE-$RUN-$1.tar.gz"; }

do_collect_step() {
  local step=$1 archive sha
  archive=$(sr "$step" archive) sha=$(sr "$step" sha)
  if [ -n "$archive" ]; then
    [ "$archive" = "$(archive_of "$step")" ] && [[ "$sha" =~ ^[0-9a-f]{64}$ ]] || die "$step's record does not hold its own archive"
  fi
  if [ -z "$archive" ]; then
    srec "$step" collected none
    say "$step: no archive (the rig ended before packing, or root refused it): read $WORK/steps/$step.out"
    return 0
  fi
  send "collect-$step" 300 "/usr/bin/python3 -I /opt/accept/machine/upload.py $BUCKET $RUN $archive $sha"
  [ "$STATUS" = Success ] || { srec "$step" collected no; die "$step: the upload failed: read $WORK/steps/collect-$step.out; then $0 $WORK collect $step"; }
  mkdir -p "$WORK/out"
  [ ! -e "$WORK/out/$archive" ] || die "$WORK/out/$archive exists already"
  must s3api get-object --bucket "$BUCKET" --key "out/$RUN/$archive" --expected-bucket-owner "$ACCOUNT" "$WORK/out/$archive"
  [ "$(sha256 "$WORK/out/$archive")" = "$sha" ] || { srec "$step" collected no; die "$step: the archive fetched is not the one root checked"; }
  srec "$step" collected yes
  say "$step: evidence in $WORK/out/$archive"
}

do_collect() {
  local step=${1:?a step}
  case " $STEPS " in *" $step "*) [ "$step" != setup ] || die "setup has no archive" ;; *) die "no step $step (steps: $STEPS)" ;; esac
  load
  [ -f "$WORK/steps/$step.rec" ] || die "$step has not run"
  [ "$(sr "$step" collected)" != yes ] || die "$step is collected already"
  rm -f "$WORK/out/$(archive_of "$step")"
  do_collect_step "$step"
}

# --- open --------------------------------------------------------------------------------------
# The one way an archive is opened on the manager's machine: listed, then extracted with Python
# tarfile's data filter into a new empty folder (WORK/open/STEP), refusing any link, device or
# other special member, an absolute or parent path, and a total over 200 MiB. The archive was
# written on the machine by the rig's user, whom this boundary is against (accept-ec2.md 3).
do_open() {
  local step=${1:?a step}
  case " $STEPS " in *" $step "*) [ "$step" != setup ] || die "setup has no archive" ;; *) die "no step $step (steps: $STEPS)" ;; esac
  load
  local a; a="$WORK/out/$(archive_of "$step")"
  [ "$(sr "$step" collected)" = yes ] && [ -f "$a" ] || die "$step's archive is not collected"
  extract "$step" "$a"
}

extract() {
  local step=$1 a=$2
  [ ! -e "$WORK/open/$step" ] || die "$WORK/open/$step exists already"
  mkdir -p "$WORK/open"
  mkdir "$WORK/open/$step"
  python3 -I - "$a" "$WORK/open/$step" <<'PY' || { rm -rf "$WORK/open/$step"; die "$step's archive refused: nothing extracted"; }
import os, sys, tarfile
src, dst = sys.argv[1], sys.argv[2]
if not hasattr(tarfile, "data_filter"):
    sys.exit("this Python has no tarfile data filter (3.12, or a 3.8.17+ / 3.9.17+ / 3.10.12+ / 3.11.4+ release)")
total = 0
with tarfile.open(src, "r:gz") as t:
    members = t.getmembers()
    for m in members:
        n = m.name
        if not (m.isreg() or m.isdir()):
            sys.exit(f"refused: a member that is not a file or a folder ({n!r})")
        if n.startswith("/") or ".." in n.replace("\\", "/").split("/"):
            sys.exit(f"refused: an absolute or parent path ({n!r})")
        total += m.size
        if total > 200 << 20:
            sys.exit("refused: over 200 MiB in all")
        print(f"{m.size:>12} {n}")
    t.extractall(dst, members=members, filter="data")
print(f"open: {len(members)} members, {total} bytes, in {dst}")
PY
}

# --- status ------------------------------------------------------------------------------------
do_status() {
  load
  say "run $RUN, mode $(m mode), created: $( [ "$(m created)" = 1 ] && echo yes || echo no)"
  [ -z "$(m expires)" ] || say "the machine ends itself by $(m expires) (epoch s); now $(date +%s)"
  local s why
  for s in $STEPS; do
    if [ -f "$WORK/steps/$s.rec" ]; then
      say "$s: $(sr "$s" status), exit $(sr "$s" code), collected $(sr "$s" collected)"
    elif why=$(may_run "$s"); then say "$s: may run"
    else say "$s: may not run: $why"; fi
  done
}

# --- destroy -----------------------------------------------------------------------------------
retry_until() {  # retry_until SECONDS WHAT aws-args...: until done or gone
  local secs=$1 what=$2; shift 2
  local deadline=$(( $(date +%s) + secs ))
  while :; do
    if call "$@" || gone; then return 0; fi
    [ "$(date +%s)" -lt "$deadline" ] || die "$what: ${ERR:0:300}"
    nap 15
  done
}

live_instances() {
  must ec2 describe-instances --filters "Name=tag:$TAGK,Values=$TAG" \
    Name=instance-state-name,Values=pending,running,stopping,stopped,shutting-down \
    --query 'Reservations[].Instances[].InstanceId' --output text
}

do_destroy() {
  load
  # A run number alone may be another run's too.
  [ -n "$CREATION" ] || die "this manifest has no creation mark: whose the things of its name are cannot be told: nothing touched; look with: $0 $WORK inventory"
  # The bucket is made first: without it nothing of these names is known to be this run's.
  if [ -z "$(m bucket.made)" ]; then
    die "this run has no bucket on record as made ($( [ -n "$(m bucket.refused)" ] && echo "the name was another's" || echo "whose it is, is unknown")): nothing touched; look with: $0 $WORK inventory"
  fi
  # First, before anything that can stop it: the role's inline policy, the grant the short-term
  # key inherits. Removing it is what ends the key's use (the key itself lives up to 12 hours).
  if tagged_role "$NAME"; then
    call iam delete-role-policy --role-name "$NAME" --policy-name "$NAME" || gone || die "delete-role-policy: ${ERR:0:300}"
    say "the role's policy removed: the bearer can do nothing more"
  elif ! gone; then die "the role $NAME does not carry $TAGK=$TAG: not touched"; fi
  local s
  for s in $STEPS; do
    if [ -f "$WORK/steps/$s.rec" ] && [ -n "$(sr "$s" archive)" ] && [ "$(sr "$s" collected)" != yes ]; then
      [ "${ACCEPT_DESTROY_UNCOLLECTED:-}" = 1 ] || die "$s's archive is not collected (the role's policy is gone already, so it cannot be uploaded now: ACCEPT_DESTROY_UNCOLLECTED=1 gives it up)"
    fi
  done
  # A lost run-instances answer leaves no id. Check every tag again before termination.
  live_instances
  local id ids=$ID
  set -f
  for id in $OUT; do
    [ "$id" = "$ID" ] || ids="$ids $id"
  done
  for id in $ids; do
    if tagged_instance "$id"; then
      call ec2 terminate-instances --instance-ids "$id" >/dev/null || gone || die "terminate: ${ERR:0:300}"
      local deadline=$(( $(date +%s) + 900 ))
      while :; do
        if call ec2 describe-instances --instance-ids "$id" --query 'Reservations[0].Instances[0].State.Name' --output text; then
          [ "$OUT" = terminated ] && break
        elif gone; then break; else die "describe-instances: ${ERR:0:300}"; fi
        [ "$(date +%s)" -lt "$deadline" ] || die "the instance is not terminated after 15 min"
        nap 15
      done
      say "instance terminated"
    elif gone; then say "instance gone already"
    else die "the instance does not carry $TAGK=$TAG: not touched"; fi
  done
  set +f
  local sg; sg=$(m sg)
  # Made, and its answer lost before it was kept: the one group with this creation's tag.
  if [ -z "$sg" ]; then
    must ec2 describe-security-groups --filters "Name=tag:$TAGK,Values=$TAG" --query 'SecurityGroups[].GroupId' --output text
    case "$OUT" in
      "") ;;
      *[[:space:]]*) die "more than one group carries $TAGK=$TAG: not touched" ;;
      *) sg=$OUT; rec sg "$sg"; say "the group $sg carries this creation's tag: written back" ;;
    esac
  fi
  if [ -n "$sg" ]; then
    if tagged_group "$sg"; then retry_until 600 "delete the group" ec2 delete-security-group --group-id "$sg"; say "group deleted"
    elif gone; then say "group gone already"
    else die "the group does not carry $TAGK=$TAG: not touched"; fi
  fi
  # The profile, the role and the bucket by their names, which the manifest holds from its first
  # line, whatever create recorded of them.
  if tagged_profile "$NAME"; then
    call iam remove-role-from-instance-profile --instance-profile-name "$NAME" --role-name "$NAME" || gone || die "remove-role: ${ERR:0:300}"
    call iam delete-instance-profile --instance-profile-name "$NAME" || gone || die "delete-instance-profile: ${ERR:0:300}"
    say "instance profile deleted"
  elif gone; then say "no instance profile $NAME"
  else die "the instance profile $NAME does not carry $TAGK=$TAG: not touched"; fi
  if tagged_role "$NAME"; then
    call iam delete-role-policy --role-name "$NAME" --policy-name "$NAME" || gone || die "delete-role-policy: ${ERR:0:300}"
    # The one place a managed policy is detached (a role of the shape before accept-ec2.md 2.5):
    # nothing else detaches, create and run refuse such a role.
    call iam detach-role-policy --role-name "$NAME" --policy-arn "$ROLE_SSM" || gone || die "detach-role-policy: ${ERR:0:300}"
    retry_until 120 "delete the role" iam delete-role --role-name "$NAME"
    say "role deleted"
  elif gone; then say "no role $NAME"
  else die "the role $NAME does not carry $TAGK=$TAG: not touched"; fi
  if tagged_bucket "$BUCKET"; then
    empty_bucket
    retry_until 120 "delete the bucket" s3api delete-bucket --bucket "$BUCKET" --expected-bucket-owner "$ACCOUNT"
    say "bucket deleted"
  elif gone; then say "no bucket $BUCKET"
  else die "the bucket $BUCKET does not carry $TAGK=$TAG: not touched"; fi
  rec destroyed "$(date -u +%FT%TZ)"
  say "destroyed; next: $0 $WORK verify"
}

# Every version, delete marker and unfinished upload, then the bucket is empty.
empty_bucket() {
  local list key ver
  while :; do
    must s3api list-object-versions --bucket "$BUCKET" --expected-bucket-owner "$ACCOUNT" --output json \
      --query '{v: Versions[].[Key, VersionId], d: DeleteMarkers[].[Key, VersionId]}'
    list=$(python3 -I -c 'import json,sys
d = json.loads(sys.argv[1])
for k, v in (d.get("v") or []) + (d.get("d") or []):
    print(k + "\t" + (v or "null"))' "$OUT")
    [ -n "$list" ] || break
    while IFS=$'\t' read -r key ver; do
      must s3api delete-object --bucket "$BUCKET" --key "$key" --version-id "$ver" --expected-bucket-owner "$ACCOUNT"
    done <<<"$list"
  done
  must s3api list-multipart-uploads --bucket "$BUCKET" --expected-bucket-owner "$ACCOUNT" --output json --query 'Uploads[].[Key, UploadId]'
  python3 -I -c 'import json,sys
for k, u in json.loads(sys.argv[1]) or []:
    print(k + "\t" + u)' "$OUT" | while IFS=$'\t' read -r key ver; do
    must s3api abort-multipart-upload --bucket "$BUCKET" --key "$key" --upload-id "$ver" --expected-bucket-owner "$ACCOUNT"
  done
}

# --- verify ------------------------------------------------------------------------------------
# Each failed check reports what is left, including when the read itself failed.
# shellcheck disable=SC2015
do_verify() {
  load
  local left=0
  check() { if [ "$1" = ok ]; then say "gone: $2"; else say "LEFT: $2 ($1)"; left=1; fi; }
  if [ -n "$ID" ]; then
    if call ec2 describe-instances --instance-ids "$ID" --query 'Reservations[0].Instances[0].State.Name' --output text; then
      [ "$OUT" = terminated ] && check ok "instance (terminated)" || check "$OUT" instance
    else gone && check ok instance || check "${ERR:0:80}" instance; fi
  fi
  local v e
  v=$(m volume) e=$(m eni)
  if [ -n "$v" ]; then if call ec2 describe-volumes --volume-ids "$v"; then check "still there" volume; else gone && check ok volume || check "${ERR:0:80}" volume; fi; fi
  if [ -n "$e" ]; then if call ec2 describe-network-interfaces --network-interface-ids "$e"; then check "still there" "network interface"; else gone && check ok "network interface" || check "${ERR:0:80}" "network interface"; fi; fi
  if [ -n "$(m sg)" ]; then if call ec2 describe-security-groups --group-ids "$(m sg)"; then check "still there" group; else gone && check ok group || check "${ERR:0:80}" group; fi; fi
  # By name, always: the manifest holds the names from its first line.
  if call iam get-instance-profile --instance-profile-name "$NAME"; then check "still there" "instance profile"; else gone && check ok "instance profile" || check "${ERR:0:80}" "instance profile"; fi
  if call iam get-role --role-name "$NAME"; then check "still there" role; else gone && check ok role || check "${ERR:0:80}" role; fi
  if call s3api head-bucket --bucket "$BUCKET" --expected-bucket-owner "$ACCOUNT"; then check "still there" bucket
  elif grep -q -e "Not Found" -e "(404)" <<<"$ERR"; then check ok bucket
  else check "${ERR:0:80}" bucket; fi
  set -f
  for k in "ec2 describe-volumes --filters Name=tag:$TAGK,Values=$TAG --query Volumes[].VolumeId" \
           "ec2 describe-network-interfaces --filters Name=tag:$TAGK,Values=$TAG --query NetworkInterfaces[].NetworkInterfaceId" \
           "ec2 describe-security-groups --filters Name=tag:$TAGK,Values=$TAG --query SecurityGroups[].GroupId"; do
    # shellcheck disable=SC2086
    must $k --output text
    [ -z "$OUT" ] && check ok "anything tagged ($(cut -d' ' -f2 <<<"$k"))" || check "tagged: $OUT" "$(cut -d' ' -f2 <<<"$k")"
  done
  set +f
  live_instances
  [ -z "$OUT" ] && check ok "anything tagged (describe-instances)" || check "tagged: $OUT" describe-instances
  if [ "$left" = 0 ]; then
    rec verified "$(date -u +%FT%TZ)"
    say "verified: nothing of run $RUN is left. Keep the evidence ($WORK/out) where it belongs; then WORK may go."
  else
    die "something is left: destroy again (it tolerates what is gone), then verify"
  fi
}

# --- inventory ---------------------------------------------------------------------------------
# For the manager, when destroy or verify stops: what there is, changed by nothing. Whatever
# cannot be read is said, and then the exit is not 0.
do_inventory() {
  load
  local bad=0 none="(none)"
  see() {  # see WHAT aws-args...
    local what=$1 got e; shift
    e=$(mktemp "${TMPDIR:-/tmp}/ec2.XXXXXX")
    if got=$(aws "$@" --output text 2>"$e"); then :
    else
      ERR=$(cat "$e") got=""
      gone || [[ "$ERR" == *NoSuchTagSet* ]] || { got="COULD NOT BE READ: $(head -c 200 <<<"$ERR" | tr '\n' ' ')"; bad=1; }
    fi
    rm -f "$e"
    if [ -z "$got" ] || [ "$got" = None ]; then got=$none; fi
    say "$what: $(tr '\n\t' '; ' <<<"$got")"
  }
  say "run $RUN, account $ACCOUNT, region $AWS_REGION; what is this creation's carries $TAGK=$TAG"
  say "on record: $(grep -E '^(bucket|role|profile)\.|^(sg|instance|volume|eni|launched)=' "$M" | tr '\n' ' ')"
  see "bucket $BUCKET, made" s3api list-buckets --query "Buckets[?Name=='$BUCKET'].CreationDate"
  see "bucket $BUCKET, tags" s3api get-bucket-tagging --bucket "$BUCKET" --expected-bucket-owner "$ACCOUNT" --query 'TagSet[].[Key, Value]'
  see "role $NAME, id and time" iam get-role --role-name "$NAME" --query 'Role.[RoleId, CreateDate]'
  see "role $NAME, tags" iam list-role-tags --role-name "$NAME" --query 'Tags[].[Key, Value]'
  see "profile $NAME, id and time" iam get-instance-profile --instance-profile-name "$NAME" --query 'InstanceProfile.[InstanceProfileId, CreateDate]'
  see "profile $NAME, tags" iam list-instance-profile-tags --instance-profile-name "$NAME" --query 'Tags[].[Key, Value]'
  local f q="[GroupId, GroupName, Tags[?Key=='$TAGK'].Value | [0]]"
  for f in "Name=group-name,Values=$NAME" "Name=tag:$TAGK,Values=$TAG"; do
    see "groups by ${f%%,*}" ec2 describe-security-groups --filters "$f" --query "SecurityGroups[].$q"
  done
  see "instances by the tag" ec2 describe-instances --filters "Name=tag:$TAGK,Values=$TAG" --query 'Reservations[].Instances[].[InstanceId, State.Name, LaunchTime]'
  see "volumes by the tag" ec2 describe-volumes --filters "Name=tag:$TAGK,Values=$TAG" --query 'Volumes[].VolumeId'
  see "network interfaces by the tag" ec2 describe-network-interfaces --filters "Name=tag:$TAGK,Values=$TAG" --query 'NetworkInterfaces[].NetworkInterfaceId'
  see "events of $NAME (they come up to 15 min late)" cloudtrail lookup-events --lookup-attributes "AttributeKey=ResourceName,AttributeValue=$NAME" \
    --query 'Events[].[EventTime, EventName, Username, EventId]'
  [ "$bad" = 0 ] || die "the inventory is not complete"
}

case "$verb" in
  bundle) do_bundle "${3:-}" ;;
  create) do_create "${3:-}" ;;
  put) do_put "${3:-}" ;;
  fetch) build_result "${@:3}" ;;
  run) if [ "$(m mode)" = build ]; then build_result "${@:3}"; else do_run "${3:-}"; fi ;;
  collect) do_collect "${3:-}" ;;
  status) do_status ;;
  open) do_open "${3:-}" ;;
  destroy) do_destroy ;;
  verify) do_verify ;;
  inventory) do_inventory ;;
  *) die "no verb $verb" ;;
esac
