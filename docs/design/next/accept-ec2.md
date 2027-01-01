# The acceptance machine on EC2: runbook

For the manager, who alone creates and destroys these resources and starts any paid run. The
cases and the rig are in [accept.md](accept.md). For the separate three-machine drill see section 11.
Every AWS call the manager makes for a single-machine run is in one script,
`crates/workriver-sidecar/tests/accept/machine/ec2.sh`, run step by step (section 4): no
command is typed by hand. Everything it makes carries one tag, `wr-accept=<run>.<creation>`, and is
recorded in a manifest as it is made; it destroys from the manifest, after checking the tag.

Before starting any EC2 instance, run the offline script tests from the repository root with
`cargo test -p workriver-sidecar --features rig-tests --test accept_machine`.

A run has one mode, given to `create`: **the Codex half** (Codex on Bedrock Mantle, which needs
no secret; run, section 3.1 of accept.md), **the Claude half** (Claude Code on Anthropic's API
through the key broker of section 2.2: built, not yet run), **path-codex** and **path-claude** (one whole path each, direct network, section 4.2), or **signin** (what the Claude CLI
does when its subscription sign-in expires and comes back, measured offline against a local
fixture with made-up logins: no key, no secret, no model; section 9: run on 2026-12-13 (2.1.340, 2.1.346) and 2026-12-22 (2.1.354, 2.1.346): accept.md, pin item 3).
Section 4 is the Codex half's run, 4.1 the Claude half's, 4.2 the two whole paths, 9.2 signin's.
`setup.sh` pins Codex 0.179.0 and Claude Code 2.1.354. First follow
[Before the next cloud run on these pins](accept.md#before-the-next-cloud-run-on-these-pins).
**Build** (section 10) runs a local commit without a bundle. Its instance, disk, lifetime,
role, commands and results differ from the bundle modes described below.

## 1. What is made

| Item | Choice | Why |
|---|---|---|
| Region | `us-east-1` for everything made | gpt-6-luna is served in-Region only there ("Use the US East (N. Virginia) (`us-east-1`) Region", its model card) |
| Run | `<date>-<6 hex>`, made by `create`: in every name (`wr-accept-<run>-<creation>`), the tag's value, the instance's client token, each archive's name | A lost answer of `run-instances` is recovered by the same token |
| Creation | 32 hex digits, made for this one `create` (or given to it, `ACCEPT_CREATION`) and kept in the manifest: with the run in every name, the tag's value and the client token | Two runs of a day can meet the same run number and still share no name and no tag, so neither can take or delete the other's |
| Instance | `t4g.small` (2 vCPU, 2 GiB, Graviton), on-demand (`t4g.medium` by `ACCEPT_INSTANCE_TYPE`, section 7) | Nothing is compiled on it: the bundle is built in a container elsewhere (`bundle`). One harness runs at a time. On-demand: a spot interruption mid-run would waste paid prompts |
| Disk | 16 GiB gp3, encrypted, deleted with the instance | Ubuntu, Node, the two harnesses and the bundle fit in a quarter of it |
| Image | Ubuntu Server 24.04 LTS arm64, from Canonical's public SSM parameter | It ships the SSM agent |
| Access | No inbound rule at all, no key pair: SSM Run Command | Nothing listens to the outside |
| Lifetime | The instance shuts itself down after 180 minutes and is then terminated (`--instance-initiated-shutdown-behavior terminate`). `create` checks both after launch: the attribute reads `terminate`, and the machine has its shutdown scheduled (`/run/systemd/shutdown/scheduled`), whose time it records. `run` refuses a step that would not end before it. The manager destroys after the run anyway; there is no second mechanism | A forgotten instance ends anyway |
| Role | One instance role, one inline policy: section 2.1's statements (or 2.2's, or 9.1's) and `TheAgent`, what the SSM agent needs (section 2.5); no managed policy | |
| Bucket | One S3 bucket, public access blocked, only this run's (none of the name before `create`): the bundle goes in, the evidence comes back | The role reads the one bundle object (`s3:GetObject`) and writes under `out/<run>/`: no pre-signed URL in the command history |
| Tag | `wr-accept=<run>.<creation>` on every item, given at creation (the bucket's right after it) | `destroy` touches nothing that does not carry it |

## 2. The models, the key, the policy, the price

### 2.1 Codex: `openai.gpt-6-luna` on Bedrock Mantle

Through Codex's built-in `amazon-bedrock` provider (no provider block of ours: the run's
`config.toml` sets `model`, `model_provider = "amazon-bedrock"` and
`[model_providers.amazon-bedrock.aws] region = "us-east-1"`). Codex (read at rust-v0.174.0
and again at rust-v0.179.0) takes the first of: an auth command, a credential export, an AWS
profile, its own managed login, the `AWS_BEARER_TOKEN_BEDROCK` variable,
`AWS_ACCESS_KEY_ID`/`AWS_SECRET_ACCESS_KEY`, the AWS SDK's
default chain (SigV4, service `bedrock-mantle`). The rig gives it the bearer: the harness runs as
a user that cannot reach the metadata service, so it never holds the role's credentials. The
provider takes no retry setting (accept.md section 3, Retries): a rate limit is not retried, a
server or transport error up to 4 times.

The bearer is a **short-term Bedrock API key**, made on the instance by root from the
instance's role, as AWS documents it
(<https://docs.aws.amazon.com/bedrock/latest/userguide/api-keys-generate.html>): "pip install
aws-bedrock-token-generator", then `from aws_bedrock_token_generator import provide_token;
token = provide_token()`; the key is "Valid for the shorter of the following values:" "12
hours" and "The duration of the session generated by the IAM principal used to generate the
key."; it will "Inherit the permissions attached to the principal used to generate the key."
and "Can be used only in the AWS Region from which you generated it." `run.sh` makes it at the
start of each live run and hands it to the rig on a pipe: it is in no file and no argument.
That page does not name the Mantle endpoint; that a short-term key is accepted there is
inferred from the API keys page: "bedrock-mantle:CallWithBearerToken – Controls usage of an API
key through the Amazon Bedrock Mantle endpoint. Use the bedrock-mantle:bearerTokenType
condition key with values SHORT_TERM or LONG_TERM to target specific key types."
(<https://docs.aws.amazon.com/bedrock/latest/userguide/api-keys.html>). If Mantle refuses it,
the first paid step stops at an authentication failure (`STOPPED`), at no cost.

**The key is readable by the tool commands: accepted for this machine** (the manager's risk
decision). The rig, the daemon, the harness and the commands the model runs share one user
(`wrrig`), so a command can read the key from its parent processes. Accepted because: the key
is short-term; it can do inference on two models only, the run's and its review's (the policy
below), and nothing else in the account; the machine lives 180 minutes and is destroyed after the run; and the tool
user reaches two places only, the rig's loopback ports and the proxy, which opens the Mantle
host alone (no other host, no metadata service, no name lookup). One correction to "lives at
most as long as the machine": the key's own validity is the shorter of 12 hours and the role's
session, which can outlast the machine: **the bearer can outlive the machine, by up to 12
hours.** What ends its use is the role's inline policy: the key "Inherit[s] the permissions
attached to the principal", and `destroy`'s first act, before anything else it checks or
deletes, removes that policy (from the role with the run's tag). Until `destroy` has run, a key
taken from the machine can still make inference calls on those two models.

**The review's model.** Codex's automatic approval review (`auto_review`, the product's
setting) makes its own model call, and on Mantle that is not the run's model. Codex
(read at rust-v0.174.0, and again, unchanged, at rust-v0.179.0) resolves it in
`core/src/guardian/reviewer_config.rs` (`resolve_catalog_review_model`) with
`turn.provider.approval_review_preferred_model()`, which the built-in Bedrock provider answers
with `AMAZON_BEDROCK_GPT_5_6_LUNA_MODEL_ID` for Mantle
(`model-provider/src/amazon_bedrock/mod.rs`), `"openai.gpt-5.6-luna"`
(`model-provider-info/src/lib.rs`). `select_review_model` (`ext/guardian-reviewer/src/model.rs`)
takes that id when the provider's catalog lists it, and the bundled Bedrock catalog does
("GPT-5.6 Luna", `amazon_bedrock/catalog.rs`); only otherwise does it fall back to the run's own
model. The one override is `auto_review_model_override`, a field of a model's catalog entry, not
a configuration key: `review_model` is the "Review model override used by the `/review`
feature", and `[auto_review]` takes a timeout, a circuit-break action, policy text and two
settings of the review's history tools, no model (`config/src/config_toml.rs`). Reaching that
field means replacing the model catalog (`model_catalog_json`), which would change the metadata
the run's own model is driven by, so the
run would no longer test Codex as the product runs it. So the role allows the review's model
too. Run 2 showed what follows when it does not: each review failed "403 Forbidden ... not
authorized to perform: bedrock-mantle:CreateInference", and each failure was a denied card.

**The policy** (`ec2.sh`, `create`), with what AWS documents of each key
(<https://docs.aws.amazon.com/service-authorization/latest/reference/list_bedrock-mantle.html>):

| Statement | Grants | Bound by |
|---|---|---|
| `InferenceOnTheTwoModels` | `bedrock-mantle:CreateInference` on `arn:aws:bedrock-mantle:us-east-1:<account>:project/*` | `StringEquals` `bedrock-mantle:Model` = `openai.gpt-6-luna` (the run's model) or `openai.gpt-5.6-luna` (the model of Codex's automatic approval review, below; the account must be subscribed to both before a run). AWS: CreateInference "Grants permission to create an inference request", resource `project*` (required), condition keys `aws:ResourceTag/${TagKey}`, `bedrock-mantle:Model`, `bedrock-mantle:ServiceTier`; `bedrock-mantle:Model` "Filters access by the specified Model". The project ARN is `arn:${Partition}:bedrock-mantle:${Region}:${Account}:project/${ResourceId}`, and "Each AWS account has a default project in each Region. Requests that don't name a project run in the default project" (<https://docs.aws.amazon.com/bedrock/latest/userguide/projects.html>). The default project's id is not documented, so the project is bounded to the account and the region (`project/*`), no further. The key's value form is not documented; `openai.gpt-6-luna` is the model id as the Mantle page writes ids ("Model ID, such as openai.gpt-5.6-sol", <https://docs.aws.amazon.com/bedrock/latest/userguide/bedrock-mantle.html>): if that is not the value the key compares, the first paid step is refused (`STOPPED`, an authorization failure, no cost), and the evidence says so. `ServiceTier` is not bound: its values are not documented |
| `ShortTermKeysOnly` | `bedrock-mantle:CallWithBearerToken` on `*` | `StringEquals` `bedrock-mantle:BearerTokenType` = `SHORT_TERM`. AWS: permission-only, no resource; the key "Filters access by the Short-term or Long-term bearer tokens"; values `SHORT_TERM` and `LONG_TERM` (the API keys page) |
| `TheBundle` | `s3:GetObject` on the one object `bundle/accept-bundle-arm64.tar.gz` of the run's bucket | |
| `TheEvidence` | `s3:PutObject` under `out/<run>/` of the run's bucket | |

No `Get*` or `List*`: the run is not shown to need one (GetModel, ListModels, GetProject and
ListProjects each need `project*`). If the first paid step's evidence shows Codex asking for one
(a refusal naming it), the manager adds that one action. No `secretsmanager` statement: the
Codex half reads no secret. And `TheAgent`, what the SSM agent needs for Run Command (section
2.5), in every mode's role. The Claude half's role is another (section 2.2).

**No spend mechanism is built.** The bounds are: the prompt count (one prompt in paid-1, one
each in paid-2 and paid-3, four in paid-4: seven in all); no retry by the rig (the run ends at
the first budget, quota or sign-in failure; a paid step runs once); a rate limit is not retried
by Codex; the machine's lifetime (180 minutes); and the price (2.3).

### 2.2 Claude: `claude-haiku-5-5` through Anthropic's API: the key broker (built, not yet run)

The Anthropic key is long-lived and the user's: it is not given to a process the tool commands
can read. It is held by a broker (`tests/accept/machine/broker.py`, Python's standard library
alone), and the proxy does not open `api.anthropic.com`.

- **The key's way.** The key is the secret `workriver/accept/anthropic-key` in Secrets Manager,
  us-east-1, made by the user beforehand: its value is the bare key (no JSON), under AWS's own
  key (`create` refuses a secret that names a KMS key of its own: the role gets no `kms`).
  `create claude` looks up its exact ARN (`describe-secret`, the name and AWS's six-character
  suffix, of this account and region; never its value), records it (`secret=` in the manifest)
  and grants the instance role `secretsmanager:GetSecretValue` on that one ARN. For each live
  Claude step, `run.sh` (root) reads the value with the role, into its own memory, and hands it
  to the broker on its standard input: no file, no argument, no variable of an environment.
  The broker reads it, closes the descriptor, and holds the key in its memory alone, as a user
  of its own (`wrbroker`, made by `setup.sh`): another user's process cannot read it
  (`/proc/<pid>/environ` and `mem` are the owner's; `run.sh` checks both as `wrrig`). The broker
  runs for that step alone and is ended with it. **What bounds the rest is the key itself** (4.1:
  a key made for the run alone, in a workspace of its own with a low spend limit, revoked after
  `destroy`): every way to it that this design does not close ends in root on the machine, and
  root reads the secret through the role at any time of the machine's 180 minutes. Those are: a
  local root escalation from the tool commands (setup lifts Ubuntu's restriction of unprivileged
  user namespaces for Codex's sandbox, and the system bus's and snapd's Unix sockets are not
  behind the packet rule); the packages setup installs as root (two npm packages' install
  scripts, unpinned pip packages, the boto3 root later reads the key with); and the Linux paths
  of the secret's read, the broker's start and its checks, first run at `paid-1`, with the key
  (the container's proof refuses a live run). The money too: the count bounds requests, not what
  one costs (a request may ask any `max_tokens`, beta feature or server tool the key allows).
- **What it forwards.** Claude Code is pointed at it on loopback
  (`ANTHROPIC_BASE_URL=http://127.0.0.1:8898`; `setup.sh`'s rule lets `wrrig` reach that port)
  with a placeholder key (`ANTHROPIC_API_KEY`). It accepts `POST /v1/messages` and
  `POST /v1/messages/count_tokens` alone, with no query or `beta=true` (the SDK's beta client
  adds it), a body with a length and no chunked encoding (both together are refused too), at
  most 32 MiB, of JSON whose `model` is `claude-haiku-5-5`: **the model is fixed in the broker**
  (a request naming another model, or none, is refused: tool commands reach the port, so this is
  a trust boundary, not a setting). The body must have one reading: UTF-8 with no byte-order
  mark, no `NaN` or `Infinity`, and no key repeated in any object at any depth (refused
  `not-json`). Python keeps the last of two `model` keys and another parser may keep the first,
  so a body naming the run's model last and another first would pass a laxer check and spend on
  the other. A body with one reading is read alike by any parser, so the broker forwards the
  bytes it checked as they are rather than a serialization of what it read: what was checked is
  what goes, and Claude Code's request reaches Anthropic unchanged. It
  drops every authorization header it is sent (`authorization`, `proxy-authorization`,
  `x-api-key`, `cookie`) and those of the connection, adds `x-api-key` with the key, and
  forwards over https (the system's CAs, the host's name checked) to `api.anthropic.com`, which
  only `wrbroker` reaches (the rule: loopback, DNS and port 443 for that user alone). The answer
  is streamed back as it comes, with only the headers Claude Code needs: `content-type`,
  `content-length` and `content-encoding` (the body's type and framing), `request-id` (its
  error lines name it), and `retry-after`, `retry-after-ms` and `x-should-retry` (what the SDK's
  retry reads). Nothing else, so nothing of the account (`anthropic-organization-id`) reaches
  the rig's user. Anything else is refused with the broker's own answer, 403 `Refused by the
  accept broker: <reason>` (411, 413 or 400 for a body it cannot read, 400 `bad-request` for a
  request line or headers the standard library refuses): any method but POST is refused
  `method`. A 403 is one of the rig's money words, so a refusal Claude Code shows ends the step
  `STOPPED`, with the reason. Before a request is whole, at most 8 connections at once (the next
  is refused 503 `busy`) and a connection that sends nothing for 60 s is ended (`timeout`): a
  tool command cannot hold the broker's memory with many slow or large bodies.
- **The count.** The broker forwards at most a count of requests for its step, refusing past
  it (`count`): 20 for each prompt of the step's cases (two prompts for `queue` and `restart`)
  and 11 more, Claude Code's ten retries of one rate-limited prompt (accept.md, case
  `rate_limit`: 11 requests for one limited prompt). So paid-1 and paid-2 forward at most 31
  requests each, paid-3 at most 131. What a tool command can still do: send requests through
  the broker (its port is one the rig's user reaches), so it can spend within the count, not
  read the key.
- **Its log** is root's (`/var/lib/accept/broker-<run>-<step>.log`, opened by root, written by the
  broker through the descriptor it is given): reason codes and byte counts, one line a request
  (`forwarded n=N path=messages status=S up=B down=B`, `refused REASON`, `error n=N upstream
  TYPE`), never a body, a header or a path. After the step `run.sh` scans it whole with the
  archive's own rules (`scan.py`: the shapes, and the key, the account and instance ids and the
  host name by value); held, the step exits 4 and nothing is kept. Only one line leaves through
  SSM: `run: broker forwarded N (status ...); refused M (reason: count, ...); upstream errors E`.
  The whole log stays on the machine, as the run's own does.
- **Checked before the rig runs** (`run.sh`, beside the rule's checks of section 2.4): the broker
  answers `wrrig` with its own refusal (`GET /v1/models`: nothing forwarded or counted);
  `wrbroker` reaches `api.anthropic.com` (a TLS answer, no key sent); the proxy refuses that host
  to `wrrig`; `wrrig`'s open of the broker's `/proc/<pid>/environ` and `mem` is refused for
  permission (opened only, never read: a read of `mem` at an unmapped address fails even when the
  open was allowed), beside the control, `wrrig` opening its own. Any other result: exit 5.
- **Nothing left from the step before** (`run.sh`, every step, before anything runs): no process
  of `wrrig` (ended until none is left, not one pass of `pkill`, at every step's end too), and
  nothing it scheduled: `setup.sh` denies it cron and at (`/etc/cron.deny`, `/etc/at.deny`), and
  `run.sh` refuses to start (exit 2) while `wrrig` has a crontab, an at job or a lingering user
  manager. So a tool command of `paid-1` cannot act during `paid-2`. Root unpacks both archives
  (the bundle, Node's) as root's own files (`tar --no-same-owner`), and `setup.sh` checks that
  nothing under `/opt/accept`, which root and the broker run, is `wrrig`'s or writable by it.
- **The role** for the Claude half (`ec2.sh`, `create claude`): `TheKey`
  (`secretsmanager:GetSecretValue` on the one secret's ARN, no wildcard), `TheBundle`,
  `TheEvidence` and `TheAgent` as in 2.1; nothing of Bedrock Mantle. `destroy` removes it first, as for the
  Codex half: the machine can then read the key no more. The key itself stays valid until the
  user revokes it, which 4.1 asks after every run.
- **Not known before the first paid step.** Whether Claude Code 2.1.354, its base URL on
  loopback, calls only these two paths (with the stand-in, the rig's switches kept 2.1.340 from
  `/api/hello`: `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`), and whether every model call it
  makes names the run's model (a call for another model, its "small fast" one, is refused
  `model`): the broker's line says either. And auto mode: with the stand-in at a loopback base
  URL Claude Code said its safety check does not run for the session and ran no command a rule
  does not settle (accept.md section 2). The broker forwards no other path, so the same is
  expected here: `own_cli`'s `curl` (no rule settles it) is then `NOT_TRIGGERED` or `FAIL`, a
  finding of the broker's way, not of the model.
- Turned down: Claude Code's own key helper run as another user. The helper's output enters the
  Claude Code process, which is the tool commands' user and their parent: the key would be in
  the memory of a process of the same user.
- `broker_test.py` runs the broker against a stand-in upstream on 127.0.0.1 (https, a CA made
  for the test), from the test `accept_machine`, with no real key: the headers dropped and the
  key's added, the refusals (path, method, query, model, a body without one reading, the
  framings, a bad request line, count) reaching nothing, the connections' bound and the timeout,
  the answer streamed with its allowed headers alone, the log's content, and `scan.py` over the
  log (a planted key or key shape refused).

### 2.3 Price, for one Codex run

| Item | Price, from its page | For one run (three hours at most) |
|---|---|---|
| gpt-6-luna on Mantle | "\| Mantle in-Region \| $0.11 \| $0.1375 \| $0.011 \| $0.55 \|" per million tokens: input, cache write, cache read, output ("All prices are in USD per 1 million tokens for the Standard tier."; <https://docs.aws.amazon.com/bedrock/latest/userguide/model-card-openai-gpt-6-luna.html>) | Seven prompts, about 20 model calls (four for the automatic review), about 300 k input and 20 k output tokens (accept.md section 2): 0.3 × $0.11 + 0.02 × $0.55 ≈ **$0.05** |
| `t4g.small` | Not in the text of AWS's on-demand page nor of its T4 page; the T4 page: "Try Amazon EC2 t4g.small instances powered by AWS Graviton2 processors free for up to 750 hours / month until Dec 31st 2026." (<https://aws.amazon.com/ec2/instance-types/t4/>) | 3 × the hourly price, read before `create` in the console's price list; nothing if the account has the trial |
| Public IPv4 address | "Hourly charge for In-use Public IPv4 Address $0.005" (<https://aws.amazon.com/vpc/pricing/>) | 3 × $0.005 = $0.015 |
| 16 GiB gp3 | The EBS page names "$0.08 per GB-month" in an example, for no named region (<https://aws.amazon.com/ebs/pricing/>) | 16 × $0.08 × 3 / 730 ≈ $0.005 |
| SSM Run Command, S3 requests | Not looked up | A few dozen calls |
| Left over | The bucket's objects (the bundle and the archives, tens of MB) if `destroy` is not run; S3 Standard's price was not in its page's text | `verify` shows nothing left |

So: about $0.07 plus three hours of `t4g.small`. A first batch is cents.

### 2.4 The way out for the earlier rounds

For the two whole paths see section 7. Neither uses this network.

The rig's user `wrrig` reaches its loopback on the rig's ports (47900 to 47999: the daemon and a
dry run's stand-ins, `ACCEPT_PORTS`), the proxy's port (8899) and the key broker's (8898, section
2.2; nothing listens there but in a live Claude step), nothing else: no other local
service, no name lookup, no metadata service, no address outside (iptables and ip6tables, by
owner). Name lookups go by packets only: after its installs `setup.sh` points
`/etc/resolv.conf` at the VPC's resolver (169.254.169.253), which the rule keeps from `wrrig`,
and stops and masks systemd-resolved, whose Unix sockets and bus name no packet rule sees. It
then checks as `wrrig` that no name resolves by `getent`, by `resolvectl`, or by a query to the
VPC's resolver, 127.0.0.53, 127.0.0.54 or 127.0.0.1, or a connection to systemd-resolved's
sockets, beside root's own lookup and the same probe as root as the control.
Its one way out is a CONNECT proxy on 127.0.0.1:8899, run as its own user `wrproxy`, which opens
tunnels on port 443 to `bedrock-mantle.us-east-1.api.aws` only and refuses anything else with
its own answer, `403 Refused by the accept proxy`. It logs a tunnel's host and bytes and a
refusal's reason code, never what was asked for. The broker's user `wrbroker` reaches loopback,
DNS and port 443, as `wrproxy` does; the broker's code opens `api.anthropic.com` alone.

`run.sh` checks the rule as `wrrig` before anything runs, each refusal beside a control that
succeeds: root's own listeners on 127.0.0.1 and ::1 answer root and refuse `wrrig`; an address
outside, v4 and v6, refused; the metadata service, v4 and v6, refused; a lookup of the Mantle
host succeeds for root and fails for `wrrig`; the proxy answers another host with its own 403;
one tunnel to the Mantle host opens (CONNECT 200). Any other result: exit 5, nothing runs.

For the whole path (section 7) the manager chose the order in the
getting-started guide. The driver starts `serve` and signals root only
after it sees the page listening on 127.0.0.1 port 47900. Root starts
`machine` with the run's credentials and closes its end of the password
pipe so the driver can sign in. The stand-in uses port 47901. Root watches
both children and stops the run if the machine exits during the drive.
It neither discovers nor opens the machine service's port.

### 2.5 The SSM agent: one statement, no managed policy

Every mode's role is made by the same code (`ec2.sh`, `create`), and until 2026-12-13 it also
carried AWS's managed policy `AmazonSSMManagedInstanceCore`, for Run Command. That policy
(version 2) allows, on `*`, besides the agent's own calls, `ssm:GetParameter`,
`ssm:GetParameters`, `ssm:GetDocument`, `ssm:DescribeDocument`, `ssm:GetManifest`,
`ssm:PutInventory` and the association calls
(<https://docs.aws.amazon.com/aws-managed-policy/latest/reference/AmazonSSMManagedInstanceCore.html>):
root on the machine could read any Parameter Store value of the account, subject to its KMS key.
So no mode's role carries it any more; each gets one inline statement, `TheAgent`, on `*`:

| Action | Why |
|---|---|
| `ssm:UpdateInstanceInformation` | The agent's heartbeat. AWS: "SSM Agent calls the Systems Manager service in the cloud every 5 minutes to provide heartbeat information. This call is necessary to maintain a heartbeat with the agent." |
| `ssmmessages:CreateControlChannel`, `ssmmessages:CreateDataChannel`, `ssmmessages:OpenControlChannel`, `ssmmessages:OpenDataChannel` | The agent's channels to the service. AWS: "If you provide access to `ssmmessages:*` in your … IAM permission policies, SSM Agent connects to the `ssmmessages:*` endpoint", used for "Operations from Run Command"; and "If the `ssmmessages:OpenControlChannel` permission is removed … SSM Agent on the managed node loses connectivity to the Systems Manager service in the cloud." |
| `ec2messages:AcknowledgeMessage`, `ec2messages:DeleteMessage`, `ec2messages:FailMessage`, `ec2messages:GetEndpoint`, `ec2messages:GetMessages`, `ec2messages:SendReply` | Run Command's other way to the agent. AWS: "If connectivity is allowed, SSM Agent receives `Command` documents through Amazon Message Gateway Service. If connectivity is not allowed, SSM Agent receives `Command` documents through Amazon Message Delivery Service." These carry commands and their replies; none reads the account's data |

Sources: <https://docs.aws.amazon.com/systems-manager/latest/userguide/systems-manager-setting-up-messageAPIs.html>
(the quotes on `ssm:UpdateInstanceInformation`, `ssmmessages` and `ec2messages`) and
<https://docs.aws.amazon.com/systems-manager/latest/userguide/getting-started-create-iam-instance-profile.html>,
whose policy for "permissions for only Session Manager actions on your instances" is the first
five actions above (and `kms:Decrypt`, which it says to remove "If you won't use AWS KMS
encryption for your session data": no run encrypts its sessions with a key of its own).
<https://docs.aws.amazon.com/systems-manager/latest/userguide/setup-instance-permissions.html>
recommends "custom policies that reflect your system needs and security requirements"; AWS
publishes no single minimum for Run Command, so the six `ec2messages` actions are kept as its
fallback path (the managed policy's own six, and that page's "supported only in AWS Regions that
launched before 2024" includes us-east-1). Not `ssm:GetParameter(s)`, `ssm:GetDocument`,
`ssm:DescribeDocument`, `ssm:GetManifest`, inventory, compliance, patching or associations: a
run sends `AWS-RunShellScript` from the manager's side and installs nothing through SSM.
No role is migrated: `ec2.sh` reads the role's attached managed policies (`iam
list-attached-role-policies`) in one place, where every subcommand that reads a manifest
passes (`load`: `create` when resumed, `run`, `collect`, `open`, `status`), all but `destroy`
and `verify`; a run that has not made its role yet has nothing to read. One attached refuses
with "the role ... carries a managed policy (N attached): destroy first, then create again"; a
failed read, whatever AWS answered, with "the role ...'s managed policies could not be read
(AWS's words): destroy first, then create again". Only `destroy` detaches one (a role of the
shape before this section), tolerating its absence. `ec2_test.sh` checks, for each mode, the
whole of what the role may do (every statement's actions, exactly), that no managed policy is
attached, and the refusals (a resumed create of a role that carries one launches nothing; a
step on it is not sent; an interrupted collection is not taken up again, nor status or open; a
failed read, a refusal by AWS included, says destroy first). GUESSED until the first
`run setup`: that the agent registers and takes commands with these alone (a role short of one
fails `setup` with the instance never online, no cost but the instance's minutes).

## 3. What root does on the machine

This section describes the earlier rounds. For the whole path see sections 4.2 and 7.

- `setup` (ec2.sh) fetches the bundle with the role (`s3:GetObject` on the one object), checks
  its SHA-256 against the one `bundle` wrote (`sha256sum -c`) before unpacking it, and runs
  `setup.sh`. Besides the users, the harnesses, the rule and the proxy, it installs the
  distribution's `bubblewrap` and lifts Ubuntu 24.04's restriction of unprivileged user
  namespaces (`kernel.apparmor_restrict_unprivileged_userns`), which Codex's sandbox needs for
  every command, and checks both as `wrrig` (`/usr/bin/bwrap` runs; seen in the container
  proof: without a namespace, each sandboxed command fails, "bwrap: No permissions to create a
  new namespace"). Codex's documentation asks for the package: "On Linux and WSL2, install
  bubblewrap with your package manager first ... Codex uses the first bwrap executable it
  finds on PATH. If no bwrap executable is available, Codex falls back to a bundled helper, but
  that helper requires support for unprivileged user namespace creation. Installing the
  distribution package that provides bwrap keeps this setup reliable"
  (<https://developers.openai.com/codex/concepts/sandboxing>, Prerequisites). The first run,
  without it, logged "Codex could not find bubblewrap on PATH ... Codex will use the bundled
  bubblewrap in the meantime." The same page names the AppArmor profile
  `bwrap-userns-restrict` as the way to keep the restriction on Ubuntu 24.04 and lifting it
  (the sysctl) as the way when that does not help; this throwaway machine lifts it.
- `run.sh` writes only in a runtime folder of root's own (`/run/accept.XXXXXX`), never into or
  through a path the rig's user controls; the Codex configuration there is made exclusively;
  the key goes by pipe; on every exit the rig's user's processes are ended and the folder
  removed.
- The rig writes its archive, named `accept-<harness>-<mode>-<run>-<step>.tar.gz`, made once.
  Root copies it (opened without following a link, as a regular file) into a folder only root
  reads (`/var/lib/accept/evidence`), checks its members there (plain files and folders under
  the one folder the rig packs) and scans every name and byte, for the scrub's shapes and for
  what root knows by value (the key, the account and instance ids, the host name). Refused:
  the copy is deleted, exit 4. Only that copy is uploaded (`upload.py`, which checks its
  SHA-256 against the one `run.sh` printed), and `ec2.sh` checks it again after downloading.
- The whole log of a run stays on the machine (`/var/lib/accept/<run>-<step>.log`, root's);
  only `run.sh`'s own lines (`run: ...`, the rig's verdicts) come back through SSM.

**Accepted risk on the machine.** Root's reading of the archive is not hardened against the
rig's user (it owns the folder above the archive; the archive's bytes are uploaded as they
are, its members checked only as listed). Attacking root there gains what the machine's role
has (inference on the two models, writing under the run's prefix of its own bucket), which the
rig's user already holds through the key (section 2.1). The boundary that matters is the
manager's machine opening the archive: **an archive is opened only by `ec2.sh W open STEP`**,
which lists it and extracts it with Python's `tarfile` data filter into a new empty folder
(`$W/open/STEP`), refusing any link, device or other special member, an absolute or parent
path, and a total over 200 MiB; on a refusal nothing is left. Never with `tar`, a file
manager or another tool.

## 4. The run, for the Codex half

On the machine that holds the checkout and the manager's AWS credentials (bash, the AWS CLI v2,
python3, docker). `W` is a scratch folder of the manager's for this one run.

```bash
E=crates/workriver-sidecar/tests/accept/machine/ec2.sh
W=/path/to/the/manager/scratch/wr-accept-1     # missing or empty

bash $E $W bundle            # the Linux arm64 bundle, built in a container (no AWS call)
bash $E $W create codex      # bucket, role, profile, group, instance; checks the machine's end
bash $E $W run setup         # free: the bundle fetched, checked, unpacked; setup.sh
bash $E $W run dry-codex     # free: the rig against the stand-ins, Codex; must pass
bash $E $W run dry-claude    # free: the same for Claude Code (stand-ins only, no key)
bash $E $W run paid-1        # PAID, one prompt: does gpt-6-luna call a tool through Mantle?
bash $E $W run paid-2        # PAID, one prompt: own_cli, the guide as it is
bash $E $W run paid-3        # PAID, one prompt: own_cli_hint, the one added sentence
bash $E $W run paid-4        # PAID, four prompts: escalate, question, stop, file
bash $E $W open paid-1       # the one way to open an archive (section 3); also each later step
bash $E $W destroy
bash $E $W verify
```

Read each step's archive after each paid step, before the next, opened by `open STEP` into
`$W/open/STEP`: `run` says which
step may run next, and `status` says it at any time.

What each part does, and refuses:

- **Each command sent** is polled by its own id until SSM gives a final status (Success, Failed,
  Cancelled, TimedOut), with a deadline (the step's time and five minutes; past it, the command
  is cancelled). Its id is recorded (`command=` in `$W/steps/STEP.rec`) before polling, then its
  status, exit code and verdicts; its output is kept (`$W/steps/STEP.out`). If the script dies
  while polling, the recorded id remains. The result is unknown and the paid step stays spent.
- **Nothing free-form is taken from the machine's output.** A verdict line must be
  `run: verdict CASE WORD` for an asked case, once, with one of `PASS`, `FAIL`, `NOT_TRIGGERED`,
  `STOPPED`. For `cli_path` the only verdicts are `PASS`, `FAIL` and `INVALID`.
  An evidence line must name the archive derived from the run and the step, with a
  digest of 64 hex digits. Any other line of these two kinds marks the step broken
  (`broken=` in its record): it neither passes nor ends, and no later step runs on it. No value
  from the output reaches a command or a local path; `collect` and `open` take a known step only.
- **Collecting** runs after every step, as its own command, whatever the step's result: the
  archive is uploaded by root, downloaded, its SHA-256 checked (`$W/out/`). If that part fails,
  `collect STEP` does it again; no step runs while an earlier step's archive is not collected.
- **The order**: `paid-1` needs `dry-codex` passed; `paid-2` needs `paid-1` passed; `paid-3`
  needs `paid-2` ended with a verdict; `paid-4` needs `paid-3` ended the same way. "Passed" is
  SSM's Success, exit 0 and every asked case `PASS`; "ended" is exit 0 or 1 with every asked case
  given a verdict (a `FAIL` in `own_cli` is the finding, not a broken rig). A paid step runs once.
  A step that would not end before the machine's own end is refused.
- **Exit codes** of `run.sh`: 0 every case passed or not triggered, 1 a case failed, 2 the rig
  or the machine is not as it must be, 3 stopped on a budget, quota or sign-in failure (nothing
  is retried), 4 the evidence refused, 5 the rule does not hold, 6 refused by `run.sh`. The
  archive's `summary.json` has each case's verdict, why and what it saw; `output.json` the
  agent's rows; `api.json` every exchange.

### 4.1 The run, for the Claude half

Before it, made by the user, not by the run (no step here makes, changes or revokes a key):

- **A key made for this run alone**, in an Anthropic workspace of its own with a low spend limit,
  and **revoked in Anthropic's console after `destroy`**, whatever the run showed. This is what
  bounds everything section 2.2 does not close: each such way to the key ends in root on the
  machine (a local escalation, a package installed at setup, the Linux paths first run at
  `paid-1`), and the count bounds requests, not money. With such a key, the worst is the
  workspace's limit, until the revocation.
- The secret `workriver/accept/anthropic-key` in us-east-1 holding that key, its value the bare
  key, under AWS's own key (section 2.2).
- A bundle built and proved from this checkout (its proof runs dry Claude too).

A machine serves one mode: the Claude half is a run of its own, with its own `W`.

```bash
E=crates/workriver-sidecar/tests/accept/machine/ec2.sh
W=/path/to/the/manager/scratch/wr-accept-claude-1     # missing or empty

bash $E $W bundle            # as for the Codex half (no AWS call)
bash $E $W create claude     # the secret's ARN looked up (not its value); bucket, role (that one
                             # secret, nothing of Bedrock), profile, group, instance
bash $E $W run setup         # free: as for the Codex half (makes wrbroker, opens its port to wrrig)
bash $E $W run dry-claude    # free: the rig against the stand-ins, no key, no broker; must pass
bash $E $W run paid-1        # PAID, one prompt (tool), through the broker: at most 31 requests
bash $E $W open paid-1       # read it, and paid-1's "run: broker ..." line in $W/steps/paid-1.out
bash $E $W run paid-2        # PAID, one prompt (own_cli): at most 31 requests
bash $E $W run paid-3        # PAID, six prompts (approve, question, stop, decline, cancel, file):
                             # at most 131 requests
bash $E $W destroy           # first the role's policy: the machine can read the key no more
bash $E $W verify
# then the user revokes the run's key in Anthropic's console
```

The order: `paid-1` needs `dry-claude` passed; `paid-2` needs `paid-1` passed; `paid-3` needs
`paid-2` ended with a verdict (a `FAIL` in `own_cli` is the finding, as for Codex). A paid step
runs once; each is a broker of its own, read the key afresh, counted afresh. In claude mode
there is no `dry-codex` and no `paid-4`. Read each step's broker line before the next: a
`refused` count of `model` or `path` is what the first step is for (section 2.2, not known
before it); `count` means the step met its bound.

**The price** of a Claude run was not looked up: the per-token price of `claude-haiku-5-5` is
read by the manager on Anthropic's pricing page before `paid-1`. The bound is in requests: at
most 193 forwarded in all (31 + 31 + 131), each carrying Claude Code's system prompt and tools
(about 20 k input tokens, mostly a cache hit after the first: accept.md section 2), and the
machine's lifetime.

### 4.2 One whole path per harness

The user chose a single happy path before a large merge or release, once
per harness before cutover. The manager runs the two separately. Use a
fresh scratch folder for each. For Claude the user provides the secret
of section 4.1. The user chose direct API access. Section 7 describes
the machine environment, approvals and evidence for this path.

Run one command at a time. Stop on an error. Read the step record and
the checked archive before going on. The shell command can succeed
when the verdict is FAIL or INVALID.

```bash
E=crates/workriver-sidecar/tests/accept/machine/ec2.sh
W=$(mktemp -d)
bash "$E" "$W" bundle
ACCEPT_INSTANCE_TYPE=t4g.medium bash "$E" "$W" create path-claude
bash "$E" "$W" run setup
bash "$E" "$W" run rehearse
bash "$E" "$W" open rehearse
bash "$E" "$W" status
```

- `bundle` builds the committed tree locally and requires the full
  container proof of section 7. No cloud resources yet.
- `create` makes section 1's resources, including a 4 GiB instance to
  run the four roles, its 16 GiB disk and public address, the bucket,
  role, instance profile and security group. It describes the secret
  for its exact ARN. Budget up to three hours at the us-east-1 on-demand
  rate for one `t4g.medium`, plus disk, address, storage and requests.
  Charges start with the resources and continue while they exist.
- `setup` fetches and checks the bundle and runs `setup.sh path`.
  `rehearse` runs `run.sh dry claude cli_path` on that machine.
  Neither reads the model key or spends model tokens. `open` extracts
  local evidence. `status` reads the run state and checks the account
  and role.

Only after a collected PASS and the user's approval for the paid run:

```bash
bash "$E" "$W" run live
bash "$E" "$W" open live
```

`live` sends `run.sh live claude cli_path` once. Root reads the secret
once with the machine role. Claude Code uses `claude-haiku-5-5` at the
provider's token rates. There is no request or money cap here. The
SSM execution budgets for setup, rehearsal and live are 25, 40 and 60
minutes. Each step must fit before shutdown with five minutes to spare.
On a model failure report the result to the user. Do not change models.

For Codex use `create path-codex` in its own run. The same steps send
`run.sh dry codex cli_path` and `run.sh live codex cli_path`. The role
is section 2.1's, with a short-term key and no secret. Mantle charges
for real inference including any automatic reviews.

After `open live` on the Codex path, report both counts from the same archive, even on a
path FAIL. This reads local files only. See [accept.md](accept.md) for the counting rule.

```bash
python3 -I -B "$(dirname "$E")/reviews.py" "$W/open/live/accept-codex-live"
```

After success, failure or interruption, clean up and check the result:

```bash
bash "$E" "$W" destroy
bash "$E" "$W" verify
```

If an archive receipt exists but transfer failed, use
`bash "$E" "$W" collect STEP` before destroy. If polling was interrupted,
keep the recorded command id and report the missing result. Never
repeat live. Destroy removes the role policy first. It cannot revoke
an Anthropic key already read. Verify checks for remaining resources.
Keep the manifest and collected evidence until verification succeeds.

## 5. Create, destroy, verify

- **Create** in all five bundle modes requires the bundle's proof (`accept-bundle-arm64.proved`, written by
  `container.sh` only when both dry runs passed, holding the digest it proved, which must be the
  bundle's; for `create signin` also `accept-bundle-arm64.proved-signin`, the signin mode's own
  proof, section 7, which the other modes refuse); a bundle left by a failed proof is refused,
  and `bundle` builds it again. It records
  each thing in `$W/manifest` as soon as it exists (with the account and the region; the names
  are there from the first line), and refuses a name that exists before it: the bucket
  (`head-bucket` must say 404), the role, the profile, the group. Interrupted, it is run again
  and goes on from the manifest, reading each existing thing's tag again before using it; the
  image and the instance type are recorded before the launch; `run-instances` carries the run's
  client token. Launch waits up to three minutes for the new profile. The wait for running
  also covers an instance not yet visible to EC2. The same read checks the instance tag.
  Every mode requires a scheduled poweroff after the guest's current time and within its
  lifetime (one second for rounding). A refusal by AWS stops the run.
- **Every verb** using AWS checks the signed-in account against the manifest. The manager
  chose the same tag checks for all modes, at create and before deletion. Between them the
  script uses the recorded instance id and supplies the expected bucket owner on transfers.
- **Destroy** first removes the role's inline policy (the role must carry the run's tag), before
  anything that can stop it: that is what ends the key's use (section 2.1, Bedrock only). Then it refuses
  while an archive is not collected (`ACCEPT_DESTROY_UNCOLLECTED=1` gives it up; with the policy
  gone the archive can no longer be uploaded). It works from the manifest and checks the tag
  before each deletion: a thing without `wr-accept=<run>.<creation>` is not touched (the script stops and
  says so). The profile, the role and the bucket are found by their names, whatever create
  recorded of them. The bucket is the first thing made, and a manifest without `bucket.made` has
  nothing known to be its own, no more than one without the creation mark: destroy then touches nothing (section 5.1). A group whose id was
  not kept is found by the tag, written back and deleted. Destroy ends both the recorded instance and any other live instances
  with this run's tag, even if the launch reply was lost before an id was recorded.
  It tolerates what is gone already (a missing thing is told apart from a refused call), waits for the instance to be
  terminated, retries the group while its network interface detaches (ten minutes), and empties
  the bucket of every version, delete marker and unfinished upload before deleting it. Run
  again, it does nothing to what is gone.
- **Verify** checks each recorded id, and the profile, the role and the bucket by their names
  whatever create recorded, on its own (the instance terminated or gone; the volume, the
  network interface, the group, the profile, the role and the bucket gone, a 404 told apart
  from a refusal; anything left, tagged or not, fails it) and, by the tag, that no volume, interface, group or live instance
  is left. It records `verified` in the manifest. The manifest and `$W` are kept until then; the
  evidence is kept where it belongs before `$W` is deleted.

`ec2_test.sh` runs the script against a stand-in AWS CLI (`__fixtures__/aws`), from the test
`accept_machine`: a whole run of each mode, and each refusal above; for each mode the whole of
what its role may do (no managed policy, `TheAgent` exactly); for the Claude half also the
role's statements (the one secret by its exact ARN, nothing of Bedrock), no Secrets Manager call
but `describe-secret`, and a secret refused before the role's policy when it is of another
region, account or name, under a KMS key of its own, or missing.

### 5.1 When destroy or verify stops

`ec2.sh $W inventory` changes nothing. It shows what there is of the run's names and of its tag:
ids, tags, times, and CloudTrail's events of the name (up to about 15 minutes late); it ends
non-zero when something could not be read. What the manifest says of the bucket decides:

| In the manifest | Whose the names are | What to do |
|---|---|---|
| `bucket.refused` | Not known to be this run's: the bucket was there before | Stop and report |
| `bucket.asked`, no `bucket.made` | Unknown: asked for, the answer lost. Nothing but an empty bucket can exist | Stop and report |
| `bucket.made`, the bucket without a tag | Cut off before the tag. Nothing but an empty bucket can exist | Stop and report |
| `bucket.made`, the tag there | This run's | `destroy` and `verify` again |
| No `creation` at all (a manifest from before the mark) | Cannot be told: another run may have the same number | Stop and report; `destroy` refuses it, whatever else it says |

What the rig cannot prove to be this run's by its name and its mark is deleted by nobody from this
runbook: take the inventory, stop, and report it to the user. An empty bucket costs nothing. Never
write a tag or a manifest line by hand to make `destroy` accept something.

## 6. Not touched

- Anything without the tag `wr-accept=<run>.<creation>`: other instances, groups, roles, buckets.
- Only the two Claude modes use the secret (`workriver/accept/anthropic-key`): its value is read on
  the machine by root, never by `ec2.sh`, and no secret is made, changed or deleted. The Codex
  modes and the signin mode read none.
- The default VPC, its subnets and routes; no other region; no key pair; no account setting;
  no Bedrock model access or quota setting (if the first prompt is refused for access, that is
  the user's decision, not the run's).
- Nothing is pushed anywhere but the run's own bucket. SSM keeps the commands sent and their
  output in the account's history (no deletion per command): they hold the bucket's name, the
  bundle's SHA-256, the run's id and `run.sh`'s scrubbed lines.

## 7. The bundle's proof, before any machine

For the whole path the manager chose a separate release build of `workriver`
with no default features. `bundle.sh` archives the whole tracked tree of one
local commit (HEAD). The build can include files outside the crates,
such as the page's harness types. Ignored page builds, local settings
and uncommitted changes stay out. The rig gets the commit at compile time.
The bundle carries that commit and the SHA-256 of `bin/workriver` beside
it. Setup checks the digest. The development cases keep `workriver-next`.

`bundle.sh` builds in a container pinned by digest (`rust:1-bookworm` as it was with rustc
1.100.0), with 4 cargo jobs, and prints its time and the container's peak memory.
`container.sh BUNDLE_DIR arm64` then unpacks the bundle in a fresh Ubuntu 24.04 container (pinned
by digest), runs `setup.sh` and `run.sh dry` for both harnesses there, as on the machine, and
prints the verdicts, the time and the peak memory. It reaches no AWS host: the proxy opens the
npm registry instead (`ACCEPT_PROXY_HOST`, which only this proof sets, and with which a live run
is refused), and the container's own resolver stands in for the VPC's (`ACCEPT_RESOLVER`, only
this proof sets it). Only when both harnesses pass does it write the digest it proved
(`accept-bundle-arm64.proved`), which `create` requires. `bundle` in `ec2.sh` runs both, before
`create`. **This proof starts the real Codex and Claude Code CLIs** in the container (installed
by `setup.sh`; dry, against the stand-ins: no key, no account, no model).

`container.sh BUNDLE_DIR arm64 path-codex` or `path-claude` rehearses one
team in a fresh container. It runs `setup.sh path` and `run.sh dry` with the
chosen harness and `cli_path`. All four roles use the same harness with a
local scripted model. The manager chose to start the writer with the
configured default and to pass `--model` for the reviewer. The driver
checks the model reported by all four sessions. The archive summary
holds the prompt and approval counts.

The manager chose to keep each checked rehearsal archive on the host,
including a failure or a stop. For a path rehearsal set
`ACCEPT_REHEARSAL_OUT` to a new directory outside the checkout. Its
parent must exist. If unset, the script creates a temporary directory.
It prints the archive path before returning the run status. The raw
child log stays inside the container.

The user asked for a direct API connection for Claude Code. For the whole
path the manager chose ordinary DNS and outbound access for both harnesses.
No broker, CONNECT proxy, host list, resolver change or listener exception
applies here. Root blocks the rig user's access to instance metadata over
IPv4 and IPv6, since the role can read the secret store. Setup checks for
each rule before inserting it. The container checks presence alone and
issues no certificate for `create`. The earlier rounds keep their network.

Before a whole path on EC2, root checks both rules and sends an unauthenticated
GET to each metadata address. Root must see HTTP 401 and the same request as
`wrrig` must fail to connect (curl 7). If root itself cannot connect over IPv6
(curl 7), the record says so alongside the rule's presence. There is then no
IPv6 endpoint against which to show the rule's effect. A missing rule or a
failed probe stops the rig with exit 5 before it reads the model credential.

The manager chose the bundle's own `workriver init` for the whole path.
Preparation creates an empty private directory and runs `init` with the
page port above. The data service registers its own machine at start.
An anonymous pipe carries a disposable password to the driver. The driver
sets it over the data socket and signs in through the page API. It subscribes
to `/api/changes` and reads `/api/machines` on the opening event and changes
until its own machine shows `connected: true`. The product retries without
end and promises no total startup time, so the manager chose one 32-second
budget for the rig (first retry delay + one opening handshake + one second),
after which it stops before a verdict.

As the user it submits the program path to `POST /api/machines/{id}/harnesses`
and confirms the matching check by its request id. The machine checks
the program again. The driver requires the page's `added` response and
the one installed harness before it creates the project. The rig never
writes to the database. No driver file is made.
The product database holds the session bearer. The rig's user can read it, so
the agents' tool commands can too. On success or failure the driver closes
any remaining agents in order, manager first, then lead, then workers.

The user chose the product's normal environment for live Claude Code.
Only the rehearsal sets `DISABLE_AUTOUPDATER`, `DISABLE_TELEMETRY`
and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` on this path. The stand-in
serves model requests only and cannot handle `/api/hello`. The summary
records the version from the initial check and a fresh check through
the same page route at the end. The second check registers nothing.
The manager decided that a version change or a failed end check
(`version_check_error`) is recorded without changing the outcome.

With the local model and ordinary settings Claude Code 2.1.354 refused both
initial commands with "Classifier unavailable" and sent no approval request.
The manager decided to use temporary `ask` rules made from the script for
this rehearsal alone. The driver checks the full request against an issued
command, answers through the page API and checks the answer receipt on the
card. This exercises approval delivery, leaving the automatic check untested.
There is no `allow` rule. A live run gets neither kind of rule. Without a
scripted command to verify, the driver stops on an approval and reports it.

For `live claude cli_path` root reads the same secret with the instance role.
The key travels by pipe to the launcher, which adds `ANTHROPIC_API_KEY`
only to the machine service's environment. All four Claude processes inherit
it. Their tools can read it. The product passes through the subprocess scrub
setting if present and does not set it here. There is no request or money
limit in the rig.

For both harnesses, the rehearsal and live run use the same checks.
Root keeps both child streams local, checks them and the
raw archive for known values, and checks member names and contents as in
section 3. Only a fixed verdict or stop line and the archive receipt leave this step.
If the driver stops before a verdict, the checked archive keeps the reason.
The script prints `run: stopped cli_path before verdict` and exits 7.
A secret hit still drops the archive and returns only a refusal (exit 4).
The upload still checks the digest. In the summary, `key_shapes_masked`
counts key-shaped strings in each agent's output by agent id, before
masking. Copies in the API log do not count again. The manager reports
any nonzero count to the user. This does not detect every encoding
of a secret or prevent a tool from sending it over the network.

`bundle signin` (`container.sh BUNDLE_DIR arm64 signin`) is the signin mode's proof, for a
manager who starts no real CLI locally: the same bundle unpacked in the same container, python3
and openssl installed from Ubuntu's archive, then the bundle's own `signin_test.py` (the driver
and the fixture against the fake CLI, loopback) and `signin_state_test.sh` (the hosts file and
nat rule code against a fake iptables). No `setup.sh`, no real harness. It writes
`accept-bundle-arm64.proved-signin`, which `create signin` accepts and `create codex` and
`create claude` refuse. Not yet run in a container (it needs Docker); the same two tests pass
from a folder holding only the bundle's files.

Measured once (an arm64 host, Docker, 4 jobs, a cold Cargo cache): the build took 372 s with a
peak of 2,071 MiB in its container, and the bundle is 7.7 MB. The proof took 102 s (setup and
both dry first batches): Codex every case `PASS`; Claude Code every case `PASS` but `own_cli`,
`NOT_TRIGGERED` as on any machine with the stand-ins (auto mode's check cannot run). Its
container's peak memory was 1,961 MiB, page cache included (cgroup v2 `memory.peak`): close to
the 2 GiB of a `t4g.small`. If the machine's dry steps run out of memory, `t4g.medium` (4 GiB)
is the one to take: `ACCEPT_INSTANCE_TYPE=t4g.medium` before `create`.

## 8. The first run (measured)

Run 1 (one machine, `t4g.medium`, launched, run and destroyed in about ten minutes; `verify`
clean): `setup` passed (systemd-resolved masked, the name-lookup self-check held), `dry-codex`
passed (every case `PASS`), `dry-claude` passed (every case `PASS` but `own_cli`,
`NOT_TRIGGERED` with the stand-ins), and `paid-1` STOPPED at its first prompt:

    unexpected status 401 Unauthorized: Your subscription to the model could not be
    established. Reason: AccessDeniedError [AccessDeniedException]: User: <arn> is not
    authorized to perform: aws-marketplace:Subscribe on resource: * because no
    identity-based policy allows the aws-marketplace:Subscribe action. Contact AWS Support or
    review in Marketplace console., url:
    https://bedrock-mantle.us-east-1.api.aws/openai/v1/responses

(the principal's ARN scrubbed by the rig). What it shows:

- **Mantle accepted the short-term bearer key.** The refusal names the principal the key
  stands for (the instance's role) and the action that principal lacks: authentication had
  succeeded; what failed came after it.
- **A first use of the model needs the account subscribed beforehand.** As the error reads,
  the call made Mantle establish the account's subscription to the model, with the caller's
  identity, and the role's policy (section 2.1) grants no `aws-marketplace:Subscribe`. The subscription is the
  account owner's to make before a run, not the run's; the role's policy stays as it is.
- **Codex retried the 401 five times** (six requests): the stream's retry budget, which the
  built-in provider cannot set (accept.md section 3, Retries). Case `unauthorized` now
  reproduces it dry.
- **Codex used its bundled bubblewrap** (none on PATH): `setup.sh` now installs the
  distribution's.
- `t4g.medium` (4 GiB) was used.

### 8.1 Run 2, after the subscription

`paid-1` (`tool`) `PASS`. `paid-2` (`own_cli`) `FAIL`: the model's `curl` to the local API was
refused in the sandbox (exit 7), and the model asked for no escalation and ended its turn.
`paid-3` (`own_cli_hint`) `FAIL`, but not for the hint: with the one sentence the model did ask
to run the command outside the sandbox, and Codex's automatic approval review then failed eight
times, "403 Forbidden ... not authorized to perform: bedrock-mantle:CreateInference" (the
review's model, `openai.gpt-5.6-luna`, was not in the role's policy). Each failure was a denied
card; the model wrapped the command in one more `/bin/bash -lc` each time, until the case's 240 s
ran out, and the case's file and `api.json` grew to about 160 MB each (every poll kept whole).
Since then: the role allows the review's model (section 2.1); the rig ends a case at the first
review that could not be completed, `STOPPED` with that reason (dry case `review_fails`); the
API log keeps an output read as its rows' count and first and last `seq`, folds an unchanged
answer into a repeat count, cuts a body over 64 KiB to its size and head, and keeps at most
4 MiB a case: past that an exchange is counted, with its size, in the case's `calls_omitted`.
A stop (a failed review, money) stops the active turn at once, with a 30 s wait for it to end,
not after the minute the rig otherwise gives a turn to end by itself.

Run 3 (`20261211-bf6562`), with both models allowed: `own_cli_hint` passed (the review
approved); the verdicts of all the runs, with their tokens, are in accept.md section 3.1, and
the archives' place too. Decided: a run's evidence (`out/`, the archives, and `steps/`, each
step's record and output) is kept in the repository's `.local/accept/runs/<run id>/`, ignored by
git (`/.local/`) and never committed; give that folder to `ec2.sh` as the run's folder.

### 8.2 Retries: accepted

Codex retries a request its stream refused (run 1's 401) five times: six requests in all,
measured live and against the stand-ins. That budget is the built-in provider's
`stream_max_retries`, which its configuration cannot set (accept.md section 3, Retries). The
manager accepted it: a refused request costs nothing. Case `unauthorized` asserts the six.


## 9. The signin mode: Claude's subscription sign-in, offline

The designer records that on 2026-12-13 the user wanted "needs you" to show when
Claude's sign-in expires or its limit runs out, and stopped agents to go on when the
sign-in is back. The earlier measurements in sidecar.md 5A used an API key only.
This mode measures subscription sign-in on a throwaway machine, against
a local fixture, with made-up logins: **no key, no secret, no real account, no model**. Its
method is the unit's research (an offline Linux machine; the two names mapped to 127.0.0.1; a
throwaway CA given by `NODE_EXTRA_CA_CERTS`; a made-up `.credentials.json` under a temporary
`CLAUDE_CONFIG_DIR`; positive controls first; then the refusals and the return). What the CLI
answers is the measurement. The adapter's rules from it are in sidecar.md 5B.4.

### 9.1 What is made, and the secret

The same things as section 1 (bucket, role, profile, group, instance, the tag, the lifetime),
in a run of its own with its own `W`. The role differs: `TheBundle`, `TheEvidence` (section
2.1's last two statements) and `TheAgent` (section 2.5) alone: **no secret is looked up, read or
granted**, no Parameter Store value either, nothing of Bedrock. Nothing is paid but the instance's hours (2.3: a `t4g.small` for about an hour; the
public address and the disk, cents). The user prepares nothing.

### 9.2 The run

```bash
E=crates/workriver-sidecar/tests/accept/machine/ec2.sh
W=.local/accept/runs/<new folder>     # missing or empty

bash $E $W bundle signin     # the bundle, proved with the fake CLI alone (no AWS call, no real
                             # CLI started here; `bundle` also serves, but starts both CLIs dry)
bash $E $W create signin     # bucket, role (the bundle, the evidence, the SSM agent), profile, group,
                             # instance; no Secrets Manager call
bash $E $W run setup         # free: setup.sh as for the others, then signin.sh setup: Claude Code
                             # 2.1.346 beside setup.sh's 2.1.354, and openssl
bash $E $W run measure       # free: the controls, then the cases; at most 50 minutes (the driver's
                             # deadline bounds every wait; SSM's limit for the step is 60)
bash $E $W open measure      # the report: accept-claude-signin/summary.md first
bash $E $W destroy
bash $E $W verify
```

`measure` needs `setup` passed, and runs once on a machine (its archive's name is the run's and
the step's). Its one verdict is the controls' (`run: verdict controls PASS|FAIL|STOPPED`): the
cases measure and have none. Besides it, `$W/steps/measure.out` holds one line a case in fixed
words (`run: signin GROUP CASE alive=... next=...`), the count of unexpected routes and of
incomplete cases. The step passes only when the driver exits 0: a case broken or cut by the
deadline, or a case the deadline kept from starting, is exit 2 (incomplete), whatever the
controls said.

### 9.3 What `measure` does (`signin.sh measure`, as root)

- **The way out, closed.** The proxy and the broker are stopped. The rig's user `wrrig`, who
  runs the fixture and the CLI, is held by section 2.4's rule (its loopback ports alone, no name
  lookup); checked as that user before anything runs, each refusal beside a control: root's
  listeners on 127.0.0.1 and ::1, an outside address (v4, v6), the metadata service (v4, v6), the
  proxy's and the broker's ports all refused; `example.com`, `claude.ai`,
  `console.anthropic.com`, `statsig.anthropic.com`, `downloads.claude.ai` and the npm registry
  not looked up (root's own lookup of `example.com` succeeds); the two names resolve to
  127.0.0.1 alone. A failed check stops the run, exit 5. Root keeps its own way (SSM carries the
  command, S3 the evidence); the machine holds no secret and its role reads none. So "cut" is the
  measured user's, not the machine's: a machine without a network could not be reached by SSM.
- **The names.** One line added to `/etc/hosts` for the run (`platform.claude.com` and
  `api.anthropic.com` at 127.0.0.1, the line ending `# wr-accept-signin`) and one nat rule (the
  rig's user's connections to 127.0.0.1:443 led to the fixture's port, 47943, in the rig's range,
  carrying the comment `wr-accept-signin`); `signin_state.sh`. Each is found by its own tag,
  never by a copy made before: the run's start removes what a killed run left (no exit trap runs
  on SIGKILL), its end and every exit remove both, and each removal is read back. A failed read
  (the hosts file, `iptables -S`) or delete is a failure, exit 2, never "nothing there"; what a
  failed end leaves, the next start removes, and `destroy` terminates the machine that holds it
  (nothing of it is outside the instance). The hosts file is rewritten whole and renamed over
  (its mode kept). A line not of this mode's that maps either name refuses the run (exit 2).
- **The CA.** Made on the machine for the run, it signs one certificate for both names, and its
  key is deleted at once. The CLI gets it only through `NODE_EXTRA_CA_CERTS` (the documented
  way, network-config); the system's trust is not touched.
- **The fixture** (`signin_fixture.py`, Python's standard library, run by the driver in a
  thread as `wrrig`): `POST /v1/oauth/token` at `platform.claude.com` (per refresh token: a new
  pair, 200, or `invalid_grant`, 400); `POST /v1/messages` (any query) and
  `POST /v1/messages/count_tokens` at `api.anthropic.com` (per access token: an "OK" message,
  streamed when asked, or 401 `authentication_error`; or 429 `rate_limit_error` while a limit is
  set). Only during `usage_read`, `GET /api/oauth/usage` there answers 401 or a scripted
  five-hour utilization. Anything else is refused 404 and counted as unexpected. Every request is logged: time,
  host, method, path, route, status, which made-up token by label (never by value), how often
  each turn's mark stands in a Messages body, and the refresh's grant type and token label.
- **The driver** (`signin_cases.py`, as `wrrig`, its environment built from nothing). First its
  probe: each name reached over TLS through the hosts file and the nat rule, its certificate
  checked against the CA, the fixture's answer seen (failed: exit 5). Then four groups, each a
  CLI version in an environment (`product`: the product's; `quiet`: with the rig's three
  switches of tests/claude/home.rs). The original pair was 2.1.340, then pinned, and 2.1.346,
  npm's latest on 2026-12-13. The run of 2026-12-22 paired 2.1.354 with 2.1.346
  ([accept.md](accept.md), item 3 on the pins). The additional cases below use that pair.
  Every case runs in a fresh `HOME`, `CLAUDE_CONFIG_DIR`, `TMPDIR`, XDG folders and project,
  with the product's line (sidecar.md 5B.1: `-p --input-format stream-json --output-format
  stream-json --verbose --include-partial-messages --replay-user-messages
  --permission-prompt-tool stdio --permission-mode auto --append-system-prompt <guide>
  --session-id <uuid>`, or `--resume <uuid>` alone), stdin kept open: `initialize`, then one
  `user` line a turn (`priority: "later"`, its own UUID). The cases that resume ran with the
  resume command of their time, without the guide; the product now gives the guide there too
  (sidecar.md 5B.1). A turn is read as the adapter reads
  one (sidecar.md 5B.1): it starts at the `command_lifecycle` frame `started` that names its
  UUID, and its result is the first `result` after that start; a `result` before it is another's
  (kept as stray, its raw frame too). A turn gets 180 s. Its outcome is its own result; a result
  no started turn owns (no start of the prompt's within 5 s of it), `inconclusive-unowned`, its
  raw frame kept; the process's exit (the output ended and the process reaped: an end of output
  alone is `output-closed`, not an exit); or a timeout. OK is the own result's success with "OK"
  in it; a failure seen is an own error result or the exit. **A timeout or an unowned result is
  never OK and never a failure seen.** A turn's requests are the fixture's between the prompt's
  send and the turn's own result (ordered on the fixture's clock in microseconds), each marked
  before or after the start was read; a check of a turn reads only its own (the refresh
  control's refresh alone is read from the whole case, and must come before `MARK-1`'s request).
  Requests and stdout frames carry the same fixture clock in microseconds, including a
  refresh before the `initialize` answer. The report shows elapsed milliseconds by subtracting
  the case start before rounding. Only microseconds decide the order.
- **The deadline** (3000 s) bounds each turn, `initialize`, the watch, the limit's reset, the
  exit check after stdout closes and the grace periods after closing stdin and sending TERM.
  The reserve (150 s) is for reaping after KILL, draining stdout, the report and the archive.
  Reaping and draining share the time left until the deadline. A wait the deadline cuts
  marks its case cut, and the table says so. No case starts once the work budget is spent.
  Neither binding the fixture nor setting up the scrub needs a reverse lookup. Root gives
  the driver the fully qualified host name it already collected for the scan.
- **The controls, first, in each group.** Each passes on positive evidence alone, in order;
  what is missing is written in its row. `control_valid`: `initialize` succeeded; `MARK-1`'s own
  result OK; a Messages 200 with `A` carrying `MARK-1`. `control_refresh` (an expired login, an
  hour ago), from the case's first request on, a refresh at the CLI's start included: a refresh of
  `R` answered 200 issuing `B`; after it a Messages 200 with `B` carrying `MARK-1`; then one with
  `B` carrying `MARK-2`; both turns' own results OK; `initialize` succeeded. Whether the file was
  rewritten is recorded. `control_no_login` (no credentials file): `initialize` succeeded;
  `MARK-1` failed (seen, not a timeout); no Messages 200 at all. **A group whose controls do not
  all pass is not believed: none of its cases runs**, and the run says so (`... the fixture is
  NOT believed`). No group believed: the controls' verdict is
  `STOPPED`, exit 3; some: `FAIL`, exit 1. (The task asked that a failed control stop the run;
  it stops its group, so that a fault of one environment, an unexpected route the product's
  environment asks for, say, does not cost the others' measurements. Said here as a choice.)
- **The cases**, in each believed group:

| Case | The login and the fixture | Recorded |
|---|---|---|
| `refresh_refused_before` | Expired an hour ago; the refresh refused (`invalid_grant`); its access token refused (401) if it is sent | The turn's error. `INCONCLUSIVE` (and why) unless `initialize` succeeded, a refused refresh of `R` was seen and `MARK-1` failed |
| `api401_then_refused` | Valid for 6 h, but Messages answers 401; the refresh refused | The order of the 401 and the refresh, the error. `INCONCLUSIVE` unless a 401 with `A` carrying `MARK-1`, then a refused refresh, then `MARK-1`'s failure, were seen |
| `running_refused` | Valid; turn 1 OK; then the token refused (401) and the refresh refused; turn 2 | The error of a conversation's later turn; the process alive or not. Its ground, in order: `initialize` succeeded; `MARK-1` OK with a Messages 200 by `A` carrying it; a 401 with `A` carrying `MARK-2`; a refused refresh of `R` after it; `MARK-2` failed. Anything missing: `INCONCLUSIVE` |
| `return_in_place` | As `running_refused`; then, the process still running and its input open, a new login (`C`, valid) renamed over the file (0600); 10 s watched for a request nobody asked for; turn 3 once | `next`: `in place` only when the ground above holds and `MARK-3`'s own result is OK with a Messages 200 by `C` carrying `MARK-3`, in the same process; `not in place` when `MARK-3` failed; else `inconclusive`. Without its ground no return is tried |
| `return_no_replace` | As `return_in_place` with no new login (the control of the one above) | `not (as expected: no new login)` only when `MARK-3` failed; an OK here means the return above proves nothing; a timeout is `inconclusive` |
| `return_resume` | As `running_refused`; the new login renamed in; the process closed; a new one with `--resume <uuid>` alone; `initialize`; turn 3 | `next`: `after resume` when the new process's `initialize` succeeded and `MARK-3` is OK with `C` carrying it; `not after resume` when it failed; else `inconclusive`. How often each earlier mark stands in what the resumed process sent |
| `limit_429_plain` | Valid; every Messages request 429 `rate_limit_error` with `retry-after: 1`, no unified headers, until turn 1 has ended; turn 2 | The error, the requests (the CLI's retries). `INCONCLUSIVE` without a 429 carrying `MARK-1`; `in place (a new message after the limit)` when `MARK-2` is OK with `A` carrying it |
| `limit_429_unified` | The same 429 with `anthropic-ratelimit-unified-status: rejected`, `-reset` (now + 30 s), `-representative-claim: five_hour`, no `retry-after`; the fixture lifts the limit itself at that reset, on its own clock; turn 2 after the reset | The error, `rate_limit_event` frames. `by itself after the reset (no new message)` when `MARK-1` itself ends OK (the CLI asked again); else, after a failure seen, `in place (a new message after the limit)` when `MARK-2` is OK |

Eight additional cases run after those eight. Each control request waits for its own reply
by id. Its form, the usage route and body, and the limit headers are guesses. An absent
answer or a read that never reaches the fixture proves nothing about recovery.

| Case | What the driver does | What to compare |
|---|---|---|
| `repeat_failed` | As `running_refused`, then two more writes of the same `MARK-2` with new UUIDs. After three authentication failures replace the login and write `MARK-3` | Copies of `MARK-2` in the successful request with `C`. A missing history marker or no successful request gives no count |
| `rewind_failed` | The same, with `rewind_conversation` after each failure (`target_message_uuid`, `if_unanswered: true`). Try it on the answered `MARK-3` too, then send `MARK-2` once more | All four replies, the process's fate, copies before and after retry and whether the answered marker stayed |
| `rewind_plain` | After each of the three failed results immediately send only `rewind_conversation` and that prompt’s `target_message_uuid`. Replace the login, send `MARK-3`, then `MARK-2` once | Same PID, each reply rewound just its target with the answer to `MARK-1` preceding it. No `MARK-2` on recovery, then one copy alongside `MARK-3` |
| `rewind_fresh` | Refuse the first prompt (`MARK-2`) of a fresh session. Send the plain rewind at its failed result. After the reply replace the login and send the same text once with a new UUID | What the reply says of a preceding answer when there was none, which UUIDs it removed and how many copies reach the retry in the same process |
| `rewind_resume` | Answer `MARK-1`, close the process and resume its session. Run the same failure, rewind and retry as above in the resumed process | Compare the preceding answer with the first process's answer. Check the removed UUIDs and the counts of both markers in the successful retry |
| `rewind_restart` | Answer `MARK-1`, refuse `MARK-2`, confirm its plain rewind and close the process. Restore the login, resume the session and send `MARK-3` | Compare the user markers on disk after each exit with the copies of `MARK-2` in the successful request carrying `MARK-1` and `MARK-3` |
| `usage_read` | Only `initialize` and three `get_usage` calls. Refuse the login, replace it with one at 100%, then answer 12% | Each reply beside the request and status actually seen, including a stale login or no request |
| `limit_seven_day`, `limit_xyz_week` | Only the first turn of the unified case, changing the claim to `seven_day` or `xyz_week` | Type actually reported, attempts, retry events, duration and terminal result |

- **The report** (`accept-claude-signin/`, in the archive `accept-claude-signin-<run>-measure.tar.gz`):
  per case (`cases/<version>-<env>/<case>/`) every stdout frame verbatim with its time and its
  process (`stdout.jsonl`), what was written to stdin (`stdin.jsonl`), stderr (`stderr.txt`),
  the fixture's log (`fixture.jsonl`, its times also on the case's clock), and `case.json` (the
  turns: sent and ended times, the result's subtype, `is_error` and words, the assistant
  frames' `error` and text, `rate_limit_event`s, the requests; the processes' PIDs and how each
  ended; the credentials file's labels and expiry after each step; the events). Then
  `summary.json` and `summary.md`, the short table: case → the error class and its exact words
  → the process alive after the failure → the next message works in place / after resume /
  not. Every file is scrubbed before it is written (the made-up tokens by value as
  `<token-A>` and so on, the run's temporary paths, the host's names, the shapes and the runs
  of twelve digits root's scan refuses): nothing else of a frame is changed. Root copies,
  checks and scans the archive as for the rig (section 3) before it leaves.

### 9.4 Proved before a machine, and GUESSED until one runs

`signin_test.py` (from the test `accept_machine`) runs the driver and the fixture on 127.0.0.1
against a fake CLI (`__fixtures__/fake_claude`, a script that signs in, refreshes and fails as it
is written to, with `command_lifecycle` frames as the real CLI writes them: nothing it prints is
a measurement): the probe; the controls passing; every case with its turns, refusals and next
message; a fake that reads its login only at its start shown `not in place` and `after resume`
(the table follows the CLI, it is not written in); a fake that never sends its token failing the
controls (exit 3, no case run); a failed probe (exit 5); an unexpected route refused and
counted; the report's files and table; the archive passing `scan.py` with no token or temporary
path in it. And for each rule above, a fake that breaks it: a stray OK result before each turn's
start (not taken for the turn); an error result and no start (inconclusive, its raw frame
kept: no control passes); a first turn OK with no request and a second request carrying both
marks (no control passes: a request counts for its own turn alone); a refresh at the CLI's start, before its `initialize` answer
(the refresh control passes); a CLI that answers nothing (no control passes: a failed
`initialize` and a timeout are no failure seen); a refused sign-in that never ends its turn
(every return `inconclusive`, none tried); an output closed by a process still running
(`output-closed`, alive); a CLI that waits out the unified reset (the fixture lifts the limit,
`by itself after the reset`); a turn that never ends under a 15 s deadline (cut, the run ends in
time, exit 2; a broken case is exit 2 too); a stalled CLI that ignores TERM (killed within
the budget); startup with reverse lookups forbidden and both host names scrubbed;
PATCH, OPTIONS and an unknown method refused,
logged and counted. `signin_state_test.sh` runs `signin_state.sh` against a hosts file and a
fake iptables (`__fixtures__/iptables`): a killed run's line and rules removed by their tag at
the next start and nothing else touched; add and clear leaving all as it was; a failed list, a
failed delete and an unreadable file failing; another's mapping of a service seen.
`ec2_test.sh` walks `create signin`, `setup`, `measure`, `destroy` and `verify` against the
stand-in AWS CLI, with the role's whole grant (the bundle, the evidence, `TheAgent`; no managed
policy) and no Secrets Manager call, and `bundle signin`'s proof accepted by `create signin`
alone. The rest of `signin.sh` (root, the cut's checks) is checked for syntax only: it needs the
machine.

GUESSED until `measure` had run, each shown by the controls or the report. It has run on 2026-12-13 (2.1.340, 2.1.346) and 2026-12-22 (2.1.354, 2.1.346): accept.md, pin item 3. The controls passed in every group, which shows the first two points below (the credentials file, `/etc/hosts` and `NODE_EXTRA_CA_CERTS`, the refresh route) for those versions; the fixture's answers stay guesses of the real service's:

- The credentials file's shape (`claudeAiOauth` with `accessToken`, `refreshToken`, `expiresAt`
  in ms, `scopes`, `subscriptionType`, `rateLimitTier`: read from the binary's strings, not a
  documented contract) and the tokens' form (`sk-ant-oat01-…`, `sk-ant-ort01-…`, made up).
- That the CLI (a compiled binary) reads `/etc/hosts` and honours `NODE_EXTRA_CA_CERTS`; that its
  refresh goes to `platform.claude.com/v1/oauth/token` (the string in 2.1.346) and how it
  encodes the request (JSON or a form: the fixture takes both).
- The fixture's answers: the 401 and `invalid_grant` bodies, the token response's fields, the
  stream of events, the unified headers. A control that fails shows the first of them wrong.
- Which other routes the CLI asks of the two names (a profile, a hello): refused 404 and
  counted; one the CLI cannot do without fails the controls of that group, and the report names
  the route.
- Timing: the CLI's retries of a 429 (the plain case's `retry-after: 1` keeps them short), the
  180 s a turn is given, and whether 50 minutes hold all four groups.
- That the real CLI writes `command_lifecycle` `started` with the prompt's UUID in `-p` stream
  mode (the adapter relies on it, sidecar.md 5B.1), for a failed sign-in too. If it does not,
  such turns read as a timeout or `inconclusive-unowned`, the controls fail, and the report
  keeps the raw frames.

Not learnt this way (the method's limits): the real service's payloads and words, the real
limit's semantics and reset, a browser sign-in's side effects, macOS's keychain, and whether a
real refresh token expires as the made-up one is refused.

## 10. Build a local commit on Linux (manager only)

From the checkout, in Bash, one command at a time. Only public source, commands and results.
No login, key or model. Use a fresh folder and keep it through verification.

```bash
E=crates/workriver-sidecar/tests/accept/machine/ec2.sh
W=.local/accept/runs/build-$(date -u +%Y%m%d-%H%M%S)
rig() { bash "$E" "$W" "$@"; }
rig create build
rig put HEAD                   # or any local branch or commit, even if never pushed
ACCEPT_SECONDS=2400 rig run -- cargo test --locked -p workriver-sidecar
rig run -- bash -ec 'for i in {1..20}; do yes >/dev/null & done; cargo test --locked --no-fail-fast -p workriver-sidecar'
rig run -- bash -ec 'for i in {1..20}; do cargo test --locked -p workriver-sidecar --lib process::tests::the_real_table_reads_this_process -- --exact; done'
rig run -- bash -ec 'mkdir results; rustc -V >results/compiler'
rig fetch results              # or rig fetch results/compiler
rig destroy
rig verify
```

Same Ubuntu arm64, tag, group without ingress, private bucket, role and profile as section 1.
One encrypted 64 GiB gp3 root disk, deleted on termination. Choose `ACCEPT_INSTANCE_TYPE`
at creation. Linux on-demand compute in us-east-1, checked 2026-12-14 against the
[AWS price list as reported by Usage AI](https://instances.usage.ai/aws/ec2/family/c7g)
and Vantage (links below). Add IPv4, disk and S3 as in section 2.3.

| Graviton3 | vCPU | GiB RAM | USD/hour | 4 hours |
|---|---:|---:|---:|---:|
| [c7g.xlarge](https://instances.vantage.sh/aws/ec2/c7g.xlarge) (default) | 4 | 8 | 0.145 | 0.58 |
| [c7g.2xlarge](https://instances.vantage.sh/aws/ec2/c7g.2xlarge) | 8 | 16 | 0.290 | 1.16 |

The default gives section 7's four build jobs a core each and leaves room for tests.
For measured times see 10.1. Disk use is still unmeasured.
`ACCEPT_MAX_MIN` (30–1440, default 240)
sets the boot script's `shutdown -h +MINUTES`. Before setup, create checks EC2's terminate
attribute and the machine's scheduled poweroff and deadline. Losing the manager does not
cancel it. This needs a working guest and leaves the bucket and IAM resources. Even on
failure run **destroy then verify** (section 5), until `verified=` is in the manifest.

- `put` resolves the commit and archives it in the repository containing the script,
  regardless of the caller's directory. The archive excludes files named `.env` or matching
  `.env.*` at any depth. This is only a name filter. Root checks the SHA-256 of the role's
  single readable object, `source.tar.gz`, before `wrbuild` unpacks it. Each put replaces
  the checkout, including the target directory and pnpm store. Runs share these until then.
- Fetching with Cargo on the instance avoids a second local dependency tree and shipping
  vendored crates for each commit. Root retains the normal network for Ubuntu packages,
  Git, SSM and S3. Ubuntu 24.04's Git 2.43 refuses the code reader's `--no-lazy-fetch`.
  For build mode, root downloads Git 2.55.1 from kernel.org and checks its
  [SHA-256](https://www.kernel.org/pub/software/scm/git/sha256sums.asc) against the
  value in the script. The build user compiles it once and installs it under `$HOME/git`.
  The manager chose to omit Git's HTTP helpers (`NO_CURL=1 NO_EXPAT=1`) and their
  development packages. The run unit has no network and reads only local repositories.
  Setup tries `git --no-lazy-fetch version` in the run unit with the run environment.
  During setup and put, the build user reaches only section 2.4's proxy on
  loopback, with DNS and direct connections blocked. CONNECT to port 443 is allowed for
  `static.rust-lang.org` (rustup, Rust 1.100.0 per mise.toml), `index.crates.io` and
  `static.crates.io` (`cargo fetch --locked`). Only `ACCEPT_PAGE=1` at creation adds
  `nodejs.org` and `registry.npmjs.org` (setup.sh's Node 24.16.0, pnpm 12.18.0 and the
  frozen web lockfile, install scripts off). The proxy checks the CONNECT name and port.
  It cannot see what passes through a tunnel to a shared CDN.
- For [approval timing and traffic during replay](perf.md#51-approval-during-replay) the manager adds `ACCEPT_BROWSER=1` alongside
  `ACCEPT_PAGE=1` at creation. The manifest keeps both. Root installs the 21 Chromium
  libraries and 12 shared tools and fonts from Ubuntu's archive. The list in
  [build_setup](../../../crates/workriver-sidecar/tests/accept/machine/ec2.sh) follows
  Playwright 1.65.2's `ubuntu24.04-arm64` groups `chromium` and `tools`.
  The proxy adds `cdn.playwright.dev`, [Chrome for Testing's redirect](https://github.com/microsoft/playwright/issues/39934)
  to `storage.googleapis.com` and the FFmpeg mirror `playwright.download.prss.microsoft.com`.
  On each `put`, once pnpm has installed the checkout's own CLI, `wrbuild` runs
  `node_modules/.bin/playwright install chromium` through that proxy. Playwright pins Chrome
  and its headless shell to 159.0.8154.6 (1255) and FFmpeg to 1013. It checks the download
  length for non-chunked replies and unpacks the archives. There is no pinned checksum.
  Before launch, the offline unit as `wrbuild` prints SHA-256 digests of the installed
  chrome-headless-shell, chrome and ffmpeg-linux into `steps/put.out` and saves the same
  list in `.local/perf/approvals/browser.sha256`. The runner copies it into each approval group.
  These identify what was installed. They do not authenticate the downloads.
  Before `put` records success the offline run unit opens a blank page and closes Chromium.
  Like the measurement it uses Playwright's default (`--no-sandbox`). Use only our own page.
  A compromised renderer could act as `wrbuild` inside the unit, including writing the checkout.
- The manager kept the proxy and chose to test isolation on the guest. Each build create
  ends setup with a root DNS and direct HTTPS control for `static.crates.io`. Given that
  same IPv4 address, `wrbuild` must fail to connect directly. It must also fail to
  connect to either metadata address and to resolve the host. Through the proxy it must
  reach the registry host and get the proxy's own 403 for an unlisted host.
  Inside the same systemd settings as a run, only `lo` may exist. Writes must succeed
  in the checkout and temporary directory and fail with a read-only filesystem in
  the build user's home directory (`/home/wrbuild`). Failure stops creation with `destroy now`.
- `run --` takes literal arguments. Use Bash explicitly for a script. SSM retains the
  arguments. The build user runs offline with a private loopback. The command starts
  with `HOME=/home/wrbuild`, `CARGO_NET_OFFLINE=true` and `PATH` (the build user's
  Cargo, Node and Git bin directories, then `/usr/bin` and `/bin`). Only the browser option
  adds `PLAYWRIGHT_BROWSERS_PATH=/home/wrbuild/pw-browsers`, read-only here. No login shell
  supplies `SHELL` or `USER`. The unit leaves the open-file limit at systemd's default.
  `ACCEPT_SECONDS` defaults to 1800. GNU timeout sends TERM, then KILL after 5 s.
  A transient systemd service bounds the whole group and removes stragglers on exit.
  The manager wants several commits per machine. In the run and fetch unit on Ubuntu
  24.04 with systemd 255.4, `ProtectSystem=strict` made system files read-only but left
  `/home` writable, `ProtectHome=read-only` made the home, toolchain and Cargo cache
  read-only, and `ReadWritePaths` and `PrivateTmp=yes` kept the checkout and private
  temporary directories writable.
  The pnpm store lives inside the checkout so even hard-linked files go with it.
  Run returns a SHA-256 checked combined log in `$W/out` even on command failure.
  Run and fetch print `remote exit: N` and return N for a collected result. A script
  refusal has no such line, even if its status also equals N. Tar warnings go to
  `$W/steps/fetch-*.out`. Inspect the log for actual test counts. A zero with no matching test
  proves nothing. Results are unscreened. Fetch takes a checkout-relative path and uses
  section 3's extraction checks into `$W/open/fetch-*` (regular files and directories,
  200 MiB total). Keep secrets out of inputs and outputs.
- `EC2_TEST_RECORD=/absolute/path bash "${E%.sh}_test.sh"` records the stand-in's build
  calls. The stand-in cannot run the guest checks. The isolation checks sample setup
  and the run unit at creation only. They do not test later changes to the rules, cron or at,
  or distinguish a missing IPv6 route from a blocked connection. A second put after
  a build and process cleanup still need checking on the guest.

### 10.1 First build run and Linux listing (sidecar.md 6.1.1)

On 2026-12-14 the manager's first `create` on a c7g.xlarge stopped at the setup
probe with `cargo bin writable`. With only `ProtectHome=read-only` added, the probe
passed. The times for `create`, `put`, the build and the quiet suite come from
one run each on the same instance type. `create` took 2 min 13 s and `put` took 24 s.
Cargo built the listing example in release mode in 1 min 18 s. All four measurements
below completed. The quiet sidecar suite passed in 7 min 5 s.

With 20 busy loops the rig's own `broker_test.py` failed with `BrokenPipeError`.
Cargo stopped at the first failing test binary (`accept_machine`), so the remaining
binaries did not run. Fetch succeeded and, after destroy, verify found nothing left.
The manager will rerun the loaded suite with `--no-fail-fast` as shown above.

Keep both suite logs. To repeat the measurement, build this example on the guest after `put`.
```bash
rig run -- bash -ec 'mkdir -p crates/workriver-sidecar/examples; echo "$1" >crates/workriver-sidecar/examples/listing.rs; cargo build --locked --release -p workriver-sidecar --example listing' _ '
use workriver_sidecar::process::{System, Table, Listed};
fn main() { for _ in 0..30 {
    let t = std::time::Instant::now();
    let Listed::Rows(rows) = System.listing(Some(t + std::time::Duration::from_secs(60))).unwrap() else { panic!() };
    let us = t.elapsed().as_micros();
    println!("{} {} {}", rows.len(), rows.iter().filter(|r| r.mine).count(), us);
} }'
for n in 500 5000; do for busy in 0 20; do
  rig run -- bash -ec 'for ((i=0;i<$2;i++)); do yes >/dev/null & done
  p=(/proc/[0-9]*); for ((i=${#p[@]};i<$1;i++)); do sleep 120 & done; target/release/examples/listing' _ "$n" "$busy"
done; done
```
1. Check all 30 rows (total, own, µs) and look for fork errors. The manager chose the run's
   own sleepers. Totals should be near the target, own rows near the target less the
   system processes.
2. Report median, p95, maximum and count ≥500000 µs per cell. This times one listing, not the full look.
3. Keep the logs with commit and type. Destroy and verify as above even if the probe fails.

### 10.2 Approval and replay jobs

The manager runs one series at a time on one disposable builder. The
[measurements](perf.md#51-approval-during-replay) use both services on
that computer. Use the `E`, fresh `W` and `rig` function at the beginning
of section 10. In place of the example jobs there, run these steps one
at a time, checking each remote exit and its log. Keep one checkout and
target throughout the series.

```bash
ACCEPT_PAGE=1 ACCEPT_BROWSER=1 ACCEPT_INSTANCE_TYPE=c7g.2xlarge ACCEPT_MAX_MIN=420 rig create build
rig put HEAD
B=.local/perf/approvals
A=crates/workriver/tests/approval.sh
R=crates/workriver/tests/resend-run.sh
stage() { local seconds=$1; shift; ACCEPT_SECONDS=$seconds rig run -- bash "$R" "$@"; }
stage 3600 prepare
```

Check the three browser digests and offline blank page in `steps/put.out`.
Prepare builds the page, optimized development executable and process
tests. It saves the test executable's path in `$B/process`. Allow at least
four cores and 16 GiB of RAM and keep 20 GiB free on both the checkout
and temporary filesystems after building. These are allowances. One day of source bodies for
twenty agents use 636,843,540 bytes before the copy, rows,
indexes, WAL and browser. A group runs one sample at a time.

**Approval series.** Run check and smoke before any full groups. The
independent calibration comes from the last row of `.local/perf/report.jsonl`.
Each group has three rounds. Smoke has one with 6,000 rows and ten commands.

```bash
ACCEPT_SECONDS=900 rig run -- bash "$A" check
ACCEPT_SECONDS=900 rig run -- bash "$A" smoke mixed 1 tool
# Repeat for output, mixed, continuous × 0, 1, 20 × tool, file.
mode=output agents=0 kind=tool seconds=900
ACCEPT_SECONDS=$seconds rig run -- bash "$A" group "$mode" "$agents" "$kind"
```

Allow 900 seconds for zero or one behind. For twenty use 1800 for
output, 3600 for mixed and 5400 for continuous. The 18 groups on
2026-12-21 took 11,186 seconds in total, beyond the original 30–60
minute estimate. Count setup, compilation, calibration, transfers and
teardown separately. Fetch each group's `browser.sha256` and compare
with put. Keep `calibration.json`, `summary.zh-CN.md`, `wall-seconds` and
the round directories. Each has conditions in `run.json`, ordered service
marks in `setup` and `events`, requests in `commands.json`, observations
in `raw.json` and checked intervals in `checked.json`. To regenerate use
`node crates/workriver/tests/approval-report.mjs DIR 3`. A missing round
invalidates the group. Preserve `failure.txt` or `pending.json` on failure.

**Replay and regression series.** On a fresh builder after prepare,
run these jobs from short to long. See [the Linux runs](perf.md#linux-replay-and-regression-2026-12-22)
and [traffic during replay](perf.md#traffic-during-replay) for the
results, including which runs lacked overlap.
Use the pinned Node 24.16.0, which loads the shared
TypeScript trace checker directly. Smoke runs both replay checkers
on constructed inputs, then `approval.sh resend smoke 1 mixed`. File,
none, hour and day also call `approval.sh resend`. Traffic calls
`approval.sh traffic`. Stop on failure and inspect the evidence. Fetch
each printed result directory before going on. For the loops, run each
stage separately with the same lifetime and exit checks.

```bash
stage 900 smoke
stage 900 file 1 attachment
stage 900 traffic smoke
stage 1800 dev
stage 900 disk
stage 1200 page
for n in 1 20; do
  for mode in output commands mixed; do stage 900 none "$n" "$mode" || break 2; done
done
for n in 1 20; do
  for mode in output commands mixed; do stage 1200 hour "$n" "$mode" || break 2; done
done
for mode in output commands mixed; do stage 1200 day 1 "$mode" || break; done
stage 1200 day 20 output
```

Check the traffic summary for six agents with 72,000 rows and 480
commands each in smoke and twenty with 324,000 rows and 2,160 commands
each in full. Both queues must last through the last measured pair.
See [traffic during replay](perf.md#traffic-during-replay) for the
earlier sizes, the estimate for full and the measured overlap.

After the first long group check all three rounds, all twenty histories
through 4,320,000 added rows, zero synthetic commands, the two clocks,
write settings, page waits and holds, and each service's peak against
the matching hour. Keep `requests.json`, `events`, `raw.json`, `checked.json`,
the summary, wall time and `comparison.zh-CN.md`. The runner compares
only one complete hour with one complete day at the same count and mode.
Exit 3 means the day completed but the runner could not select a unique
pair. Check the reported group counts and paths. Regenerate a single
group with `node crates/workriver/tests/resend.mjs DIR`. For a comparison,
select the matching pair explicitly with
`node crates/workriver/tests/resend.mjs HOUR_DIR DAY_DIR`.
Check disk and memory and re-estimate the remaining time and cost before
continuing.

```bash
ACCEPT_SECONDS=120 rig run -- bash -ec 'df -Pk . /tmp; free -m; du -sh target .local/perf/approvals'
stage 1800 traffic full
stage 2400 product
stage 3600 links
stage 4200 day 20 commands
stage 4200 day 20 mixed
stage 5400 workspace
```

For twenty agents check 28,800 commands and 2,880 refusal notices in
both command runs. Check the mixed run's turn counts, event lines and
file growth after shutdown against [section 5.2](perf.md#52-commands-and-output-together).
Keep traffic's calibration, `events`, `traffic.json` and report. Recheck
with `node crates/workriver/tests/resend-traffic.mjs DIR`. Distinguish
a reported p95 miss from an invalid run. Check each regression's
`run.log` against its summary, including four disk cases, two product
checks and every control and case of machines.md 12.1. Workspace uses
the CI soft limit of 1024 and no job or thread override.

The manager assigned type checking, unit tests and Chromium traffic to
this rig. The page stage explicitly skips end-to-end tests. Only Chromium
is prepared and the rig does not provision the sqlite3 command used by
`frontend/web/e2e/daemon.ts`. WebKit would also need the matching
Playwright revision and its Ubuntu libraries. Before a merge CI
runs the end-to-end tests on Chromium and WebKit on Linux and on WebKit alone on macOS, and the
product path on both browsers on both systems; a push to `main` has both browsers on both systems
for all of them (`.github/workflows/suite.yml`).

**Both series.** Before a job leave more than its bound plus 420 seconds
of lifetime, and more than 600 seconds for a fetch. These are job bounds.
A product wait has no success condition based on the reservation. Fetch
by checkout-relative path, including on failure. Split a large collection
by folder to stay within section 10's 200 MiB per fetch. Keep the local
run logs too. For the regression stage summaries use `bash "$R" summary STAGE LOG`.
Each summary ends with `结论：通过` or `结论：未通过`. Check the original
exit too. Recounting a log checks its contents only. A replay round
that failed before reporting can leave a directory without a summary.
Always destroy and verify, even after a failed job.

```bash
rig fetch "$B/$group"    # group is the printed directory name under B
# After the last fetch
rig destroy
rig verify
```

## 11. Three-machine drill (manager only)

Only on the user's approval, after checking the budget. Allow for three
on-demand `c7g.xlarge` instances in us-east-1, three encrypted 16 GiB gp3
root disks and three public IPv4 addresses for up to three hours. No model
runs here. Keep the two paid paths in their own runs (4.2).

Use Python 3 and the manager's AWS CLI v2. The caller must be able to create,
read and delete a CloudFormation stack and its resources, pass its EC2 role,
read the public image parameter and use SSM Run Command. Keep the same
caller throughout. Set `W` to a new private scratch path outside the checkout.
Run the free preflight first, with the same profile you will use for creation.

```bash
D=crates/workriver-sidecar/tests/accept/machine/drill.py
python3 -I -B "$D" "$W" preflight
```

Stop unless it prints `Preflight passed`. It checks the regional Standard
On-Demand vCPU quota (at least 12, unknown fails), a zone offering
`c7g.xlarge`, and the public AL2023 arm64 AMI parameter. Check other
running instances against that quota too. The limit says nothing about
current usage or spare capacity in the zone.

The only resource in the test stack is a CloudFormation
`WaitConditionHandle`. The driver creates the stack, lists the handle,
deletes the stack and checks deletion. This exercises the stack permissions.
EC2, IAM and SSM Run Command permissions still need to be in place.
After an interruption or deletion error use the printed recovery folder
in place of `W` for `destroy` and `verify` below. Keep it private.

Only after preflight succeeds, start the paid machines. `create` does
its own zone lookup and pins the subnet to an offered zone. It never
runs preflight implicitly.

```bash
python3 -I -B "$D" "$W" create
```

- Before submitting the stack the driver saves the account, unique name,
  `wr-accept` tag and UTC cutoff in `manifest.json`. Keep that folder.
  The stack owns the resources in `stack.json`, including the instance
  profile and the role with section 2.5's SSM permissions alone. The driver
  records physical ids as it polls, then disk and interface ids by instance.
- A, B and C run Amazon Linux 2023 arm64 in one new VPC and subnet.
  The internet gateway gives outbound access for SSM. The only ingress
  is TCP 22 from the trio's own security group. There is no public SSH
  or web rule. Each guest creates its own ephemeral Ed25519 key. Via SSM
  the driver reads the host and user public keys, pins both peers by private
  address and installs source-restricted authorizations for the `drill`
  user. Before reporting ready, each guest runs `ssh` as that user to
  run `true` on both other guests by alias. The keys die with their disks.
- `create` checks termination on shutdown and the next firing of the enabled
  `drill-end.timer` on each guest. It targets poweroff at the original UTC
  cutoff, three hours from submission. The persistent calendar timer
  should re-arm at boot, including after a missed firing. A timer
  depends on guest boot and cannot clean up the network or IAM.

After rebooting A, wait for SSM and **run this check before continuing**.
It verifies all three shutdown attributes, enabled and active timers,
next firing against the original cutoff, addresses and public keys.
It cannot postpone the cutoff. On failure stop and clean up immediately.

```bash
python3 -I -B "$D" "$W" check
```

After the drill, or on failure or interruption, immediately run both commands.
Do not repeat creation. A failure before the first manifest was written
could not have submitted a stack.

```bash
python3 -I -B "$D" "$W" destroy
python3 -I -B "$D" "$W" verify
```

A lost creation receipt is recovered by name. The driver checks the account
and stack tag and deletes by immutable stack id. CloudFormation requests
automatic deletion on stack creation failure. The driver reports failed
resource events. Guest setup and SSH failures can leave machines running.
Keep the manifest and retry cleanup if interrupted or
if deletion failed. Check for `Verified clean` before leaving the run.
Verification requires the stack gone or deletion complete, checks for
retained resources and looks separately for live instances, volumes,
interfaces, VPCs, gateways and the recorded role and profile. Each instance
explicitly propagates its run tag to its root disk. Verification also looks
up the recorded volume ids even if tags are gone. A read error
fails the check. Never force deletion or retain resources to get a pass.

Offline checks use `machine/ec2_test.sh` (including `drill_test.py`) and
`python3 -I -B machine/path_test.py` from the acceptance directory. The
stand-in simulates a lost reply after each stack resource and failures
at each SSM step. These tests exercise the driver and inspect the generated
configuration. They cannot prove cloud provisioning or guest startup.

### 11.1 Packages and three guests

Before starting the clock, check these five items.

1. Build the page, then use `packaging/build.sh VERSION` on Linux arm64
   (glibc 2.28) for each release. Run both with `--version` in
   `amazonlinux:2023`. The Ubuntu rehearsal builds require GLIBC_2.39.
2. Allow at least three hours on the AWS login. Test StartSession
   with AWS-StartSSHSession on a nonexistent instance. Expect
   TargetNotConnected. Resolve AccessDenied before creation.
3. Launch Playwright Chromium with the day's HOME and PATH. Check
   that loopback port 48161 is free. Use Node 24 and the web lockfile.
4. Check the controller clock offset. Item 10 compares it with A's
   clock and link recovery compares it with B's.
5. After A reboots, wait for the driver to confirm a new boot ID over SSM
   and finish its check. Then recheck the timers with `python3 -I -B "$D" "$W" check`.

Use the same schema and distinct numeric versions V0 and V1. As in
packaging/test/run.sh, archive `VERSION/install.sh` (from packaging)
and `VERSION/linux-arm64/workriver` as `VERSION.tgz`, executable bits
intact. Use a private evidence directory E outside W. Run from the
repository root.

For EC2, between `create` and cleanup above, allow StartSession with
AWS-StartSSHSession and have the Session Manager plugin on PATH.
The private controller key and pinned host keys use the management
channel. The guests still reach A directly with their own keys.
For the offline rehearsal use a fresh W and `containers` **in place
of** `connect`, on an arm64 Docker host that supports privileged
systemd containers. Its internal network has no published ports.

```bash
G=crates/workriver-sidecar/tests/accept/machine/guests.py
python3 -I -B "$G" "$W" connect
cp "$V0.tgz" "$V1.tgz" "$W/"
node frontend/web/case/drill.ts "$W" "$E" "$V0" "$V1"
```

Keep W private. Only E travels. Read the timeline and inspect the
screenshots at each step. The driver stops on error and leaves the
next unfinished step in W/step. Within the same live run, correct the
cause and repeat the node command. After an interruption check the
guests, Git and the recorded answers before repeating an action of
unknown outcome. If `teams` stopped after creating Notes or an intent,
finish the missing repository (`notes` at `A:/home/drill/notes.git`)
or delegation (Two to Bravo, Three to Charlie) on the page before
retrying. Restore the B rule with `python3 -I -B "$G" "$W" restore`,
start a stopped unit as drill and check the timers after reboot.
If `reboot` stops at `timed out, keep the manifest and run destroy and verify`
and the guests are healthy, retry that step first. No teardown is needed.
Never extend the deadline to resume. If abandoning the run, clean up
immediately as above. For containers only, run
`python3 -I -B "$G" "$W" down`. Discard the controller key, session
and password with W after verified cleanup.

### 11.2 What to read

The three harness registrations are the marker across upgrades. The
two teams clone the same private main on A. B's first line carries a
1 GiB random blob in history. Compare the mirror's two parents to
the worker and Code, then repeat after one small commit and again
with 3,500 extra refs. Read push durations on B's monotonic clock
and the HEAD log and mirror ref file times on synchronized guests.

The ordered stops are B's SSH packets to A, C's machine for three
minutes, C's stale push after B, A's data service and finally A itself
(a container restart offline). Inspect Needs you before C returns,
the rejection and resolution, then the two ended intents. Only a
real run exercises the EC2 network, boot, SSM and the shutdown timer.

The raw readings for perf.md 8, 10, 19, 21 and 22 include the guest
TCP round trip and a separate tunnel request to A (about 2 round trips,
one to open the channel and one for the request).
Count replay traffic only if output remains behind after the
sample. Ignore clock inversions. Container times only test collection.
Delivery to disappearance and, on one clock, the close request to
worker exit bound the close from outside. The release has no internal
probe at the sidecar write. These readings give no performance verdict.
