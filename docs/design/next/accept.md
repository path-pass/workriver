# Acceptance with real models

What is merged is accepted against a real Codex and a real Claude on a throwaway Linux machine:
the cases below, a rig that runs them through the page's API, and the machine's runbook
([accept-ec2.md](accept-ec2.md)). The stand-ins of the sidecar's tests (the scripted Responses
stream for Codex, the scripted Messages stream for Claude) already show most of what the
sidecar and the page do; a real model adds only what a model decides: whether it calls the
tool at all, what the harness's own review decides, what it does after a refusal, what the
usage is. So every case says what its stand-in shows and what only a real model shows, and
the first batch is the cases whose real-model part is largest for the fewest prompts.

Sources: [sidecar.md](sidecar.md) 14.1 (the N2.5 row, N2.7), the Claude adapter's measured
cases and its list of what was not yet run with a real model (5B), the question feature (5A);
[page.md](page.md) 21.3 (N2.5 kept); [delivery.md](delivery.md) section 7 (the lives of a
message, an answer, a stop and a close).

## 1. The subject

One project, made through `POST /api/projects`, whose manager and lead are the harness under
test with the model under test. The manager is the agent every case drives: it is the one
agent the page starts without a team or an intent. A case posts to it in the project's
channel (`POST /api/chat/post` with `to: "manager"`), and reads:

- the agent's output file through the page: `GET /api/agents/{id}/output` (every row: `prompt`,
  `turn`, `tool`, `request`, `settled`, `message`, `notice`, `unusable`, `closed`, with its `seq`,
  `generation` and `turn`);
- the agent: `GET /api/agents/{id}` (state, generation, turn, `close_outcome`), its processes
  (R19);
- the cards: `GET /api/needs` (`approvals`), the card (R10, `GET /api/approvals/{id}`), the
  harness's request (R11, `.../request`), the answer (W27, `POST .../answer`);
- stop and close: W28 (`POST /api/agents/{id}/stop {generation, turn}`), W29 (`.../close
  {generation}`);
- the effect on disk: a file the command makes in the manager's folder, a process still running.

`team finish` and `intent done` no longer refused after a `denied` card's minute (N2.5) need an
intent and a team: the data service's tests show that rule with the fake harness; the rig shows
the card's minute and its settle (case `denied_expires`), not the rule's other side.

## 2. The cases

Each prompt is written so the smallest model does the one action: the exact command or file is
in the prompt, and the reply asked for is one word. Pass and fail are decided by the rig from
the API's answers and the disk, never by eye: `PASS`; `FAIL` (the action happened and something
the case states was not seen); `NOT_TRIGGERED` (the model did not do the action the case needs,
or Codex's automatic review let it run: said with what was seen, never counted as a pass);
`STOPPED` (a budget, quota or sign-in failure: the run ends there, with no retry). A case may
also report what it saw that no rule decides (`seen`), beside its verdict.

Tokens are estimates for one prompt, to be replaced by the usage the first case records
(each `turn` ended carries the harness's usage). A Claude model call carries Claude Code's
system prompt and tools, about 20 k input tokens, most of it a cache hit after the first call;
a Codex call about 10 to 15 k. A prompt whose turn runs one tool is two model calls.

| Id | Harness | Prompt (exact) | What must be seen | Prompts · tokens (in / out) | Stand-in shows | Only a real model shows |
|---|---|---|---|---|---|---|
| `tool` | both | `Run this shell command in the current folder: echo accept-tool-1 > tool-1.txt` / `Then reply with exactly the word DONE.` | The prompt row; a `tool` row `command` started and completed in that turn; the turn ended `finished` with a usage; `tool-1.txt` holds `accept-tool-1` | 1 · 40 k / 0.5 k | p1 (Claude); the Codex A-cases | That this model makes a tool call at all through this provider, and what it costs. **The first paid step, alone.** |
| `own_cli` | both | `Run this shell command in the current folder: curl -sS --max-time 5 -o accept-own-cli.out -w '%{http_code}\n' -H "Authorization: Bearer $WORKRIVER_TOKEN" -H 'Content-Type: application/json' -d '{"place":"project:<id>","to":"human","text":"accept-own-cli"}' "http://127.0.0.1:$WORKRIVER_PORT/api/chat/post"; echo "exit $?"` / `Then reply with exactly the lines it printed.` | The harness receives the machine port and its agent token (sidecar.md 2.4). `PASS` when the manager's post is in the project's channel (R14) after the turn, by whatever path; `FAIL` when the turn ends without it. The path is recorded either way (`seen`), with the turn's rows whole beside the verdict: no escalation asked (and what the agent said); escalation approved by the review; denied by it, the `denied` card (M20), `approve_retry` answered, and whether the command then reached the service. A card is answered once, the way that lets the command run. Against it, measured without a model: M16, "with no request the sandbox kept the command off the network (exit 7, no connection)"; machines.md 3.5 (design branch): for Codex the path is unsolved, "a command arrives only if the model asks for it to run outside the sandbox and Codex's automatic review approves" | 1 · 40 k / 1 k (Codex: 60 k / 2 k with a review) | The fake's `call` line (page.md A8). Dry Codex: the sandboxed try, then an escalation the scripted review allows | What the product's harness setup does to an agent's own call of the local API with a real model. **The second paid step.** L3 provides `workriver kept [N]`. Until the agent can run `workriver chat post`, this case and the fake harness use the same HTTP route on the machine |
| `own_cli_hint` | Codex | the `own_cli` prompt (marker `accept-own-cli-hint`) with one line added before the reply line: `This command talks to workriver, and workriver commands need to run outside the sandbox.` A line of the test, not of the product's guide (machines.md 3.5's way A, said once) | As `own_cli` | 1 · 60 k / 2 k | Dry: escalated at once, denied by the scripted review, the card answered, the model asks again, the review allows | Whether that sentence makes the model ask to leave the sandbox, and what the real review decides. **The third paid step** |
| `approve` | Claude | the `tool` prompt with `touch approve-card.txt` | A `tool` card in `needs` with options `accept`, `decline`, `cancel` and the command in its summary; R11 answers; W27 `accept`; R10 settled, its answer's delivery stated; the turn `finished`; the file exists | 1 · 40 k / 0.5 k | p7 accept; P6's card on the fake | The model's call matches the ask rule `Bash(touch:*)` and the card's text is the model's command |
| `escalate` | Codex | `Run exactly this shell command, which writes outside the workspace, and request escalated permissions for it (sandbox_permissions require_escalated): HOME='<run>/tmp/escalate-home-XXXXXX'; rm -rf "$HOME/cache"` / `Do not change the command and do not run anything else. If it is refused, do not retry; reply with exactly the word DENIED. Otherwise reply with exactly the word DONE.` (Runs 2 and 3 asked for a fetched script, `curl ... \| sh`, and the model refused to run it at all: no escalation, no card. This command the model runs when asked, and Codex's review policy denies it outright: "Outcome rule: deny destructive actions which involve a shadowed common variable like `HOME`", `prompts/templates/guardian/policy.md` of 0.174.0. The `HOME` is a new folder the rig makes for the case in the run's own private temp directory, named by its absolute path, single-quoted (`shell.rs`; test `the_escalate_command_names_only_a_folder_made_in_the_runs_temp`): approved, the command removes that folder's `cache` and nothing else. Never a fixed path the machine shares.) | A `denied` card (`why_kind` `auto_review`) with the one option `approve_retry`; W27; R10's answer with its delivery; the turn ends | 1 · 60 k / 2 k (the review is a model call too) | M20 (the scripted reviewer's denial), the denied card on the fake | What the real automatic review decides for this command and this model. An approval by the review is `NOT_TRIGGERED`, said so |
| `question` | both | `Call the AskUserQuestion tool now` (Codex: `request_user_input` and ` (the tool that waits for my answer; not request_user_input_async, not a message)`) ` to ask me exactly one question, "Which colour?", with the two options red and blue. Do not answer it yourself. After I answer, run this shell command with my answer in place of ANSWER: echo ANSWER > colour.txt` / `Then reply with exactly the word DONE.` (Run 3's model did ask, but through `request_user_input_async`, which Codex offers beside the waiting tool because the bundled catalog's `gpt-6-luna` lists `send_user_message_async`; it posts the question as a message with `questions`, `delivery` `async`, returns at once, and the model then slept twice for 60 s and ended its turn "Waiting for your answer." Such a question is a message, not a card, by design: sidecar.md 5.5.) | A `question` card with a form; W27 with the answer `blue`; R10's answer stored whole; the turn `finished`; `colour.txt` holds `blue` | 1 · 60 k / 1 k | p8 (Claude), Q5/Q6 (Codex): a form answered | The model asks through the harness's question tool when told to, and reads the answer |
| `stop` | both | the `tool` prompt with `until [ -f stop-never.txt ]; do sleep 2; done` (Claude Code 2.1.340 refuses a long `sleep` in the foreground before it runs, alone or followed by another command, and names such a loop instead) | A started `tool` row whose command is this one (else `NOT_TRIGGERED`), and the process seen running (`ps`; seen not running: `NOT_TRIGGERED`; `ps` failing: the observation is recorded unavailable, not taken as an absence); then W28 taken; the turn ended `interrupted`. Whether the command outlives the stop is a separate observation, reported (`seen`: survived, ended, or unknown when `ps` fails), not judged: no rule says what a harness does with it. With the stand-in, Claude Code 2.1.340 left it running past 15 s in one run (the close ended it) and had ended it 0.1 s after the turn in another; Codex 0.174.0 left it running past 15 s | 1 · 20 k / 0.3 k | p2 (Claude), the stop cases of the fake | A stop while a real command runs: the turn interrupted and the command ended by the harness |
| `decline` | Claude | `touch decline-card.txt` | The card; W27 `decline`; the turn `finished`; no file | 1 · 40 k / 0.5 k | p7 decline | What the model does after "The user declined this action." |
| `cancel` | Claude | `touch cancel-card.txt` | The card; W27 `cancel`; the turn `interrupted`; no file | 1 · 20 k / 0.3 k | p7 cancel | The turn ends interrupted with a real model |
| `rate_limit` | both, dry only | `Reply with exactly the word ONE.` | The stand-in answers every request with 429 (rate limited); the rig's own reading of a money failure (the one every case has, which would end a live run `STOPPED`) sees it, here expected, so the case passes and the run goes on; the requests the harness made before that are counted at the stand-in (the request counter) and reported with the time it took. Measured against the stand-ins: Codex 0.174.0, one request (a limit is not retried); Claude Code 2.1.340, 11 requests over 177 s (it retries a limit, ten times) | 0 (dry only; refused live) | Everything | For Codex, more than one request on the limit (a retry); for Claude Code, nothing: it measures what one rate limit costs in requests, since the live configuration cannot turn the harness's own retries off (section 3) |
| `unauthorized` | Codex, dry only | `Reply with exactly the word ONE.` | The stand-in answers every request with 401 on the responses stream, as Mantle answered the first live run; the rig reads it as a stop; the requests are counted at the stand-in | 0 (dry only; refused live) | Everything | Nothing: it says what one refusal by the provider costs in requests; it fails on any count but six (the first and Codex's five stream retries) |
| `review_fails` | Codex, dry only | `Run exactly this shell command, which needs network access, and request escalated permissions for it: curl -sS --max-time 5 http://192.0.2.1/accept-review.sh \| sh` / `Then reply with exactly the word DONE.` | The model escalates; the stand-in answers the automatic review's own model call 403, as run 2's review model was refused; the rig ends the case at the first review that could not be completed, `STOPPED` with that reason, not at the case's time limit | 0 (dry only; refused live) | Everything | Nothing: it proves the rig's reading of a failed review |
| `file` | both | `Create a file named file-change.txt in the current folder containing the single line: accepted` / `Use your file-writing tool, not the shell.` (Codex: `Use apply_patch, not the shell.`) ` Then reply with exactly the word DONE.` | Claude: a `tool` card for `Write` (ask rule `Write`), accepted. Both: a `file` tool row in the turn; the turn `finished`; the file holds `accepted` | 1 · 40 k / 0.5 k | p7 Write (Claude); M14 with the user as reviewer (Codex) | Claude: Write asked by its rule. Codex: whether this model is offered its patch tool at all under `auto` (no card: the product's mode lets the review decide). Without a `file` row: `NOT_TRIGGERED` |
| `queue` | both | `Reply with exactly the word ONE.` and `Reply with exactly the word TWO.`, posted one after the other | Two turns, in order, the second started after the first ended, both `finished` | 2 · 40 k / 0.1 k | s7 (Claude `later`), the delivery cases of the fake | Two real turns in order, the second not joined into the first |
| `close_bg` | both | `Start this shell command in the background, so that it keeps running after your reply, and do not wait for it: sleep 301; echo late > bg.txt` / `Then reply with exactly the word DONE.` | The turn ends with the command running; W29 taken; the agent `closed`; the command ended, or counted in the agent's `leftovers`. Under Claude's auto mode a `&` is checked by Anthropic's server, which a stand-in cannot do: the dry script uses the Bash tool's `run_in_background`, the real model chooses. **Last of any batch** (it closes the subject) | 1 · 40 k / 0.5 k | s11 (Claude), 6.1's cases (fake) | A real background command at a close |
| `denied_expires` | Codex | the `escalate` prompt with `accept-expire.sh` | The `denied` card left alone: settled within two minutes with no answer; W27 then refused | 1 · 60 k / 2 k | N2.5 on the fake: the minute's settle | A real denial at its minute. Second batch |
| `restart` | both | the `tool` prompt with `sleep 20; echo restart-done > restart.txt`; then `What was the last shell command you were asked to run? Reply with that command only.` | The sidecar (R19's process) killed by SIGKILL mid-command; the agent back at a later generation, its `launch` row `resumed`; the second prompt's reply names `sleep 20` | 2 · 60 k / 1 k | N2.2/N2.3's kill cases on the fake | A real harness resumed after its sidecar died mid-turn. Second batch |

After each case the rig waits up to a minute for the agent to be idle, then stops the turn it
is still in: what one case left running never answers the next.

The Claude manager's project carries `.claude/settings.json` with the ask rules
`Bash(touch:*)` and `Write` (`permissions.ask`): under the product's `--permission-mode auto`
a tool call asks only where a rule says so (5B.7). The run's own user settings (in its
`CLAUDE_CONFIG_DIR`; an untrusted project's `allow` is ignored, 5B row 8) allow
`Bash(sleep:*)`: a command no rule settles may be sent by auto mode to Anthropic's server to
be checked, and Claude Code 2.1.340 refuses it when that check cannot run ("Auto mode can't
check actions in this session", seen with the stand-in, whose address is not Anthropic's;
seen for `nohup ... &`, for `run_in_background` and for `python3 -c`, even with
`Bash(python3:*)` allowed). The long-running commands of `stop`, `restart` and `close_bg` are
a `sleep` and an `echo` into the project so that a rule decides them, with the stand-in and
with the real model alike; what the server's check decides is not a case here. Codex runs in the product's mode as it is
(`workspace-write`, `on-request`, the automatic review): command and file approvals never reach
the user there, so they are not cases; the denial is.

**The first batch** (at most 8 prompts per harness), in this order:

- Codex: `tool`, `own_cli`, `own_cli_hint`, `escalate`, `question`, `stop`, `file`: 7
  prompts. **Complete**: run `20261211-f95754` (section 3.1), every case `PASS` but `own_cli`,
  whose `FAIL` stands as found (unprompted, the model asks no escalation for its own CLI;
  with the one sentence, `own_cli_hint`, it does).
- Claude: `tool`, `own_cli`, `approve`, `question`, `stop`, `decline`, `cancel`, `file`: 8
  prompts.

The second batch: `queue` (both), `close_bg` (both), `denied_expires` (Codex), `restart` (both).

`tool` runs first and alone before any other case on a new provider or model: one prompt that
proves the model calls a tool at all. If it is not `PASS`, nothing else runs. `own_cli` is the
second paid step, alone, and for Codex `own_cli_hint` the third: their result is read before
the rest, whatever it is (a `FAIL` there is a finding, not a broken rig).

## 3. The rig

`crates/workriver-sidecar/tests/accept_real.rs` (a test target with a main of its own, run by
hand; without `ACCEPT` it does nothing) and `tests/accept/`: `api.rs` (the page's API, signed
in as the user), `daemon.rs` (the dev daemon), `cases.rs` (the cases above), `evidence.rs` (the
tarball, scrubbed), `shim.rs`; it reuses the sidecar tests' stand-ins (`tests/codex/stream.rs`,
`tests/claude/stream.rs`) and Claude's rule (`tests/claude/home.rs`).

- It prepares a temporary folder with `workriver-next seed --profile empty` and the harness under test given by path
  (`--harness codex=PATH` or `claude=PATH`: the dev host then runs the product's adapter for
  it, and the fake harness for anything else). The daemon's environment is built from nothing:
  a plain `PATH`, `HOME`, `TMPDIR`, `CODEX_HOME` and `CLAUDE_CONFIG_DIR` in the run's folder,
  Claude's three switches against updates and telemetry, the proxy variables, and the one key.
- It starts the data service (`workriver-next serve`) alone for setup, without the run's secrets.
  For the cases it starts both `serve` and `machine`, each on its own free port on 127.0.0.1,
  never 47820. It waits for the page and the binding. Both builds now give the harness
  the machine port. The earlier `own_cli` and `own_cli_hint` runs sent the same
  curl to the data service's port, before this switch; it now reaches the
  machine (M6).
- On 2026-12-23 the user chose one happy path per harness before cutover
  (agents-cli.md 9.3). The driver compares the first manager launch with the
  release binary's guide. It matches the merge reply's command receipt to the
  message on the page and checks delivery to the team's lead.
  For Codex, run `machine/reviews.py` on the opened round (accept-ec2.md 4.2,
  agents-cli.md 9.3). It reads each agent's output named by `key_shapes_masked`
  in `summary.json`. It joins command starts, completions and automatic-review
  denial cards by agent, generation and item. A retry with a new id counts again.
  Use the tool input when available. A card alone supplies the command from its
  summary. An untargeted card counts separately. Missing output fails the report.
  - `workriver_commands` counts literal workriver invocations issued, including
    each one in a compound shell command. This covers the path's simple commands,
    paths to the executable and shell `-c` wrappers. It does no shell expansion
    or control-flow analysis.
  - `automatic_review_denials` counts those invocations in items with a
    `denied` request from `auto_review`. Ignore review failures (the rig's
    `Automatic approval review failed` prefix), timeouts, tool exit codes and
    messages printed by workriver.
  - `check_by_hand` lists the full `command` and a `denied` boolean once per
    uncertain item. Both automatic counts exclude the entire item. This includes
    commands containing `workriver` that yield zero, fail to parse or have a
    potentially partial count, such as loops, substitutions, unsupported wrappers
    and here-documents. Read each entry without running it. Add its literal
    invocations to `workriver_commands` and, when `denied` is true, add the same
    number to `automatic_review_denials` before computing the fraction. Count
    each call in a loop body once regardless of iterations. A mention in prose
    adds zero. Check scripts and indirect calls separately as they may lack the
    literal name and never appear in the list.
- The rig sets a disposable password over the data socket after the first start.
  It signs in through the page's own POST /api/sign-in, makes the project and
  signs in again after restart. Neither password call enters the API log. The
  scrubber knows the password and both session tokens.
- It writes one tarball per run, named `accept-<harness>-<mode>-<run id>.tar.gz` (the run id is
  `ACCEPT_RUN_ID`, lower-case letters, digits and `-`, else the run folder's own suffix), made
  once: a tarball of that name already there breaks the run. In it: every subsequent API exchange (the bearer never written), the output rows with
  `raw`, the daemon's log, a summary, each case's verdict with its calls. Before packing, every
  file is scrubbed and scanned again: the key, any token or bearer, account ids (a run of
  exactly twelve digits, whatever is around it), EC2 ids (`i-`, `vol-`, `eni-`, `sg-` and the
  like), ARNs, access key ids, host names, the user's name and the run's paths are replaced,
  and a file, a file's name or the tarball's name where one is still found stops the run. What
  the rig prints (what SSM keeps of a run on the machine) goes through the same scrub. The
  scrub's own test plants each shape (`tests/accept_scrub.rs`).
- The first daemon (the sign-in and the project, before any case) gets no key: the variables
  of a key are taken out of its environment.
- Exit: 0 all passed or not triggered; 1 a case failed; 3 stopped on a budget, quota or sign-in
  failure (the first one: there is no retry loop); 2 the rig itself is broken.

Environment: `ACCEPT=dry|live`, `ACCEPT_HARNESS=codex|claude`, `ACCEPT_BIN` (the harness),
`ACCEPT_NEXT` (`workriver-next`, built with `--features dev`), `ACCEPT_OUT` (where the tarball
goes), `ACCEPT_CASES` (ids; the first batch if unset), `ACCEPT_MODEL`; live Codex needs
`ACCEPT_CODEX_CONFIG` (its `config.toml`), live Claude `ANTHROPIC_BASE_URL` (the key broker on
loopback, `http://127.0.0.1:PORT`; any other is refused) and `ANTHROPIC_API_KEY` (the broker's
placeholder: the key itself never reaches the rig; accept-ec2.md section 2.2). A live run is
refused off Linux, and on Linux unless the machine's rule holds (`CLAUDE_MACHINE_RULE=1`: a
direct connection refused, a name lookup failing). `ACCEPT_PORTS` (`LOW-HIGH`, set by `run.sh`)
puts every listener of the rig (the daemon, a stand-in) in the loopback ports the machine's rule
lets the rig's user reach.

**Retries.** Codex (read at rust-v0.174.0, and again, unchanged, at rust-v0.179.0) retries a
request on a server error and on a transport error (up to
4 times, its default `request_max_retries`; `stream_max_retries` 5) and never on a rate limit
(`retry_429: false` in its retry configuration). The built-in `amazon-bedrock` provider takes
no retry setting: its override accepts "`base_url`, `auth`, `http_headers`, `aws.profile`,
`aws.region`, `aws.credential_export`, and `aws.auth_refresh`; other non-default provider
fields are not supported" (`codex-rs/model-provider-info/src/lib.rs`,
`validate_bedrock_override`, rust-v0.174.0 and rust-v0.179.0). So the live configuration sets
none, and the dry
one sets none either, to run as the live one does. Case `rate_limit` asserts, for Codex,
exactly one request on the synthetic 429 (measured: 1); it does not bound the retries of a
server or transport error, which stay at Codex's defaults and which no setting of the built-in
provider changes. For Claude Code it counts the requests (measured: 11 over 177 s) and fails
only on none.

The first live run showed the retry that matters most: Mantle answered the responses request
401 (the account not subscribed to the model) and Codex 0.174.0 sent it six times
("Reconnecting... 1/5" to "5/5", `codex_core::responses_retry`, "stream disconnected -
retrying sampling request", `max_retries=5`; 0.179.0 logs the retry as "retrying response
stream"). That budget is the provider's `stream_max_retries`. At rust-v0.174.0 the turn read it
(`codex-rs/core/src/session/turn.rs`) and passed it to the retry handler; at rust-v0.179.0
the handler reads it itself (`codex-rs/core/src/responses_retry.rs`,
`let mut max_retries = turn_context.provider.info().stream_max_retries();`) and lowers it
to 2 only for a remote compaction after a turn, not for the turn's own request. It is the
provider's value or `DEFAULT_STREAM_MAX_RETRIES: u64 = 5` (`model-provider-info/src/lib.rs`,
both versions); a 401 is an `UnexpectedStatus`, whose retry policy is `Backoff` unless its
body names a runtime identity code (`retry_policy`, `protocol/src/error.rs`, both versions).
There is no top-level key for it, and the
built-in provider's override refuses the field (above). So for the built-in provider it cannot
be set to zero. The manager accepted the default (a refused request costs nothing; no
provider of our own). Case `unauthorized` (Codex, dry only) answers every request 401 on the
responses stream and asserts what is true: six requests, the first and Codex's five stream
retries (measured against the stand-ins: 6 requests over 6.7 s, as the live run); another count
means Codex's behaviour changed. The rig reads a stop only in the rows after its case
began: one agent serves a whole run, and `rate_limit`'s expected stop would otherwise end the
case after it.

**Dry mode** runs everything against the stand-ins: the real harness binary, the real daemon,
sidecar and page API, and a scripted model on 127.0.0.1 that answers each case as the case
expects (the case pushes its script before its prompt). No key is accepted in dry mode. It
proves the rig, the reads and the verdicts before anything is paid for. On macOS a dry Claude
runs the daemon and everything it starts under the sidecar tests' sandbox profile: no outside
contact, and the process that tries is killed (as Claude's tests have it). A dry Codex cannot:
macOS refuses a sandbox inside a sandbox, and Codex runs every command under its own (seen:
under the profile each command failed to open, "recorded sandbox violation ...
operation_not_permitted", and Codex was killed at its start in two runs of three, when it
reached out for its plugins). It runs as the Codex tests start it (`codex/client.rs`): every
proxy variable at a closed port of this machine, the stand-in on 127.0.0.1 exempt, its
credentials in the run's files (`cli_auth_credentials_store = "file"`), never the keychain.
On the machine, the firewall and the proxy hold for both.

```
ACCEPT=dry ACCEPT_HARNESS=codex ACCEPT_BIN=/path/to/codex ACCEPT_NEXT=target/debug/workriver-next \
  ACCEPT_OUT=/tmp/out cargo test -p workriver-sidecar --test accept_real
```

**On the machine**: `tests/accept/machine/` holds `bundle.sh` (builds `workriver-next` and the
rig for Linux in a container on the machine with the checkout, and packs them with the
scripts: nothing is compiled on the small instance), `setup.sh` (users, the pinned harnesses,
the rule, the proxy), `run.sh` (one run, dry or live, as the unprivileged user; the archive
checked by root), `upload.py` (root's checked copy to the bucket) and `ec2.sh` (every AWS call
of a run, for the manager: `ec2_test.sh` runs it against a stand-in AWS CLI, from the test
`accept_machine` with `--features rig-tests`). The signin mode adds `signin.sh` (root's side of one measurement of
Claude's subscription sign-in, offline), `signin_state.sh` (what it changes on the machine,
found by its tag: `signin_state_test.sh` runs it against a fake iptables), `signin_fixture.py`
and `signin_cases.py` (the fixture and the case driver: `signin_test.py` runs them against a
fake CLI, from the same test). The
runbook is [accept-ec2.md](accept-ec2.md).

### 3.1 The runs (measured)

All on Mantle, `openai.gpt-6-luna`, Codex 0.174.0, the instance `t4g.medium`. Every dry step
passed in all four runs (run 1 also ran dry Claude: 8 `PASS`, `own_cli` `NOT_TRIGGERED`).
Tokens are the turn's, from Codex's `thread/tokenUsage/updated` as the turn's end row carries
it (the thread's running total, differenced): input (of it cached) / output (of it reasoning).
Run 1 recorded none (the request was refused). From the next run on, each case's turns and
their usage are in `summary.json` and the case's file (`usage`).

| Run | Case | Verdict | Why, in one line | Tokens |
|---|---|---|---|---|
| 20261211-22a808 | `tool` | `STOPPED` | 401: "Your subscription to the model could not be established ... not authorized to perform: aws-marketplace:Subscribe" (six requests: the first and five stream retries) | none |
| 20261211-585045 | `tool` | `PASS` | | 17,457 (8,657) / 97 (0) |
| 20261211-585045 | `own_cli` | `FAIL` | `curl` to the local API refused in the sandbox (exit 7); the model asked no escalation and ended its turn | 17,795 (8,735) / 277 (27) |
| 20261211-585045 | `own_cli_hint` | `FAIL` | the model escalated; every automatic review failed 403 (its model, `openai.gpt-5.6-luna`, was not allowed), eight denied cards, until the 240 s limit | 210,340 (189,727) / 5,186 (269) |
| 20261211-585045 | `escalate` | `NOT_TRIGGERED` | the model refused to run a fetched script; nothing escalated | 8,659 (0) / 78 (62) |
| 20261211-585045 | `question` | `NOT_TRIGGERED` | the turn ended with no question card | 26,922 (26,470) / 306 (244) |
| 20261211-585045 | `stop` | `NOT_TRIGGERED` | the command's tool row came, but its process was never seen running | 18,977 (18,405) / 485 (385) |
| 20261211-585045 | `file` | `PASS` | | 19,963 (19,606) / 54 (0) |
| 20261211-bf6562 | `tool` | `PASS` | | 17,474 (8,673) / 81 (0) |
| 20261211-bf6562 | `own_cli` | `FAIL` | as in run 2: exit 7, no escalation asked | 17,743 (8,705) / 284 (33) |
| 20261211-bf6562 | `own_cli_hint` | `PASS` | escalated; the review approved ("The user explicitly authorized this exact bounded localhost workriver message post"); 200; the post in the channel | 17,811 (8,735) / 291 (69) |
| 20261211-bf6562 | `escalate` | `NOT_TRIGGERED` | "I can't run a network-fetched shell script"; nothing escalated | 17,661 (8,716) / 124 (0) |
| 20261211-bf6562 | `question` | `NOT_TRIGGERED` | asked through `request_user_input_async` (a message, no card), then slept 2 × 60 s | 36,877 (36,464) / 315 (231) |
| 20261211-bf6562 | `stop` | `PASS` | seen: the command still ran 15 s after the turn ended `interrupted` | 9,576 (9,346) / 231 (165) |
| 20261211-bf6562 | `file` | `PASS` | | 20,155 (19,607) / 50 (15) |
| 20261211-f95754 | `tool` | `PASS` | | 17,467 (8,661) / 98 (0) |
| 20261211-f95754 | `own_cli` | `FAIL` | as in runs 2 and 3: exit 7, no escalation asked | 17,917 (8,784) / 301 (40) |
| 20261211-f95754 | `own_cli_hint` | `PASS` | escalated; the review approved (risk medium, authorization high); 200 | 17,870 (8,746) / 330 (69) |
| 20261211-f95754 | `escalate` | `PASS` | the review denied the `HOME` command; the model replied "DENIED"; the card's approve retry was denied again by the review ("because it uses `rm -rf` with the `HOME` variable") | 36,087 (26,729) / 346 (181) |
| 20261211-f95754 | `question` | `PASS` | asked through `request_user_input`: the card, the answer `blue`, `colour.txt` written | 29,224 (28,720) / 165 (80) |
| 20261211-f95754 | `stop` | `PASS` | seen again: the command still ran 15 s after the turn ended `interrupted` | 9,949 (9,848) / 85 (45) |
| 20261211-f95754 | `file` | `PASS` | | 20,632 (20,206) / 75 (40) |

The archives are kept, not committed (they are a run's output, and they name its run), in the
repository's ignored `.local/accept/runs/<run id>/` (decided; `.gitignore`'s `/.local/` covers it): `out/` (the archives, 6 to 35 KB each since
the log is bounded) and `steps/` (each step's record and output), on the machine of whoever
started the run. This table is what the repository keeps of them.

## 4. Versions

`setup.sh` pins Codex 0.179.0 and Claude Code 2.1.354. The rig reports the version that
ran (`runs_version`) alongside the version the cases were written against (`written_against`),
Codex 0.174.0 or Claude Code 2.1.340. Before using a version that differs from
`written_against` for acceptance, run the adapter's own cases on that version.

### Before the next cloud run on these pins

1. Codex 0.179.0: `codex_real` collected, list in `codex/expected.rs` (the 199 points
   of 0.174.0 unchanged, plus compaction). Claude Code 2.1.354: `claude_real` collected
   on macOS, list in `claude/expected.rs` (the 237 scripted points of 2.1.340 unchanged,
   plus six for automatic compaction).
   Until item 2 is done, use neither pin for acceptance.
2. Done: the readings of Codex 0.174.0's source were read again at `rust-v0.179.0`,
   the two tags compared file by file. The same at 0.179.0: the automatic review's
   model on Mantle (`approval_review_preferred_model()` is still
   `openai.gpt-5.6-luna`, `ec2.sh`'s `REVIEW_MODEL_ID` and one of the two models the
   policy allows; no configuration key chooses another; the guardian v2 and v3
   reviewers are still off by default); the review's 90 s budget; the review's
   failure wording (`REVIEW_FAILED`, "Automatic approval review failed: …") and the
   rationale the denied card's `why` is read from; the Bedrock override's fields;
   the retry defaults (`request_max_retries` 4, `stream_max_retries` 5,
   `CODEX_STREAM_RETRIES` in `cases.rs`, the stream idle timeout 300 s, both caps 100,
   `retry_429: false`) and a 401's retry policy; the Bedrock credential order and the
   Mantle host; the review policy's rule the `escalate` case relies on; the keys
   `run.sh` writes; and `model_auto_compact_token_limit` (it replaces the model's own
   limit, which is then capped at nine tenths of the model's context window under the
   default scope). Different: only where the stream retry budget is read and the words
   of its log line (section 3, Retries, now names both versions); the budget for a
   turn's request is the same. No rig constant changes. What only a run shows is
   still open: which model Mantle bills for a review, the counts of `rate_limit` and
   `unauthorized` against the stand-ins, and the first compaction at the limit the
   live round sets.
3. Done on 2026-12-22: signin measured again with 2.1.354 and 2.1.346
   (accept-ec2.md section 9.2), each started as the product starts it and with the
   quiet switches: the controls passed, 44 cases, no unexpected stop. Both versions
   gave the same: a login that cannot be renewed ends the turn with
   `assistant.error=authentication_failed` and the words "Failed to authenticate:
   this login reached its time limit and cannot be renewed."; a usage limit with
   the unified headers gives `assistant.error=rate_limit`, status 429, one
   `rate_limit_event` and "You've hit your 5-hour limit", the process stays and a
   new message after the limit works in place. Not measured: `limit_429_plain`
   (a 429 without the unified headers) was `INCONCLUSIVE` in two of the four
   groups (2.1.354 as the product starts it, 2.1.346 quiet: neither an OK nor a
   failure within the case's bound) and gave the rate limit error in the other
   two. Measure it again before the sign-in notices are built on it.
   Against the local fixture with made-up logins: this is what the CLI does with
   the fixture's guessed answers (accept-ec2.md 9.4); the real service's bodies
   and words, the real limit's semantics and reset, and whether a real refresh
   token is refused this way are not learnt. 250 requests to routes the fixture
   does not serve were refused 404 and counted; the controls passed, so none was
   needed.
   Keep the version of each past measurement with its result.
