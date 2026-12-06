# next, revision 3.5: the agent runtime

The main document is [README.md](README.md). Each section says its status.

- **FIXED NOW** (N1 needs it): section 4.1 (tokens and principals), the brief's contents in
  section 7, section 9 (models and capability), section 11 (commands), section 12 (what the daemon
  does for an agent: taking and handing, notices and restarts; with it the messages of
  section 2 that N1's interface needs), and the decisions marked **[one-way]** anywhere.
- **DIRECTION** (N2 for the sidecar and recovery, N3 for Claude): everything else. It is
  detailed and reviewed on its own before that segment starts. It says what revision 2 said
  where that is still right, and is not expanded here.
- **N2's detail is [sidecar.md](sidecar.md)**: the process, the frames and their bounds,
  the event position, the sidecar's file and action record, the Codex adapter, close and
  sweep, N2's slices and its one-way doors. Wherever this file says "N2 sets it", "N2
  says" or "to settle in N2", the answer is there; where a direction section here and
  that file differ, that file holds (its section 13 lists each difference).
- **How anything sent to an agent goes from written to dealt with is
  [delivery.md](delivery.md)**: the states, the one table of transitions, the order. This
  file says how the daemon and the sidecar carry it and repeats none of it.

Claude is hosted by **a Rust sidecar that speaks the local `claude`'s two-way JSON stream**.
"Measured" below means the N0 probe (real subscription, `claude` 2.1.329 / 330 / 332) and
its review. One probe of Claude followed it, ahead of N3 (`claude` 2.1.336, an API key
and no subscription login): what it measured is in [sidecar.md](sidecar.md) section 10.1
and is named where it changes a sentence here.

## 1. Processes and connections (direction, N2)

| Process | How many | Does |
|---|---|---|
| Daemon (`workriver node`, a working name) | One per machine | Holds the main database; runs the rules; starts sidecars; serves the local API on `127.0.0.1`. On the page machine also the page and the sync |
| Sidecar (`workriver host`) | One per agent | Starts and holds the harness process; writes the agent's output to its own file; connects to the daemon |
| Command line (`workriver …`) | One per call | What agents and the user run; talks to the local API |

- Everything reaches the daemon the same way: HTTP, upgraded to a WebSocket where a
  connection stays, with a token, through one entry (section 4).
- A sidecar connects to the daemon, not the other way: commands go down, events come up.
  An agent and its sidecar are joined by the child's standard input and output.
- **The sidecar never touches the main database.** **[one-way]**
- An agent's commands reach its own machine's daemon only. So a team keeps working when its
  machine is cut off.
- A daemon restart, for an upgrade or any reason, does not stop sidecars or agents: they
  reconnect. (An acceptance item of N2.)

## 2. The sidecar protocol (direction, N2)

The only boundary between the daemon and a harness. JSON-RPC on the WebSocket.

| Direction | Messages |
|---|---|
| Sidecar → daemon, at each connect | `hello {agent, generation, protocol, session?, state, turn, pending, head, harness, version?, runs_model?}` |
| Daemon → sidecar, the subscription (fixed now, section 12.1) | `owed {requests}` after each `hello`: every delivery handed to this generation that has not ended, close first · `more`: something waits for this agent; no content · `ask {request}`: **one** delivery, in answer to a `take`, sent after its `handed` is committed. A request is `{action, generation}` with `prompt {text}`, `stop {turn}`, `answer {request, option \| answer}` or `close` |
| Daemon → sidecar, reads (N2) | `read {…}` · `request {request}` · `events {after}` |
| Sidecar → daemon | `take {free, turn?, open}`: the sidecar asks for one delivery and states its situation · `state` · `pending {added, settled}` · `turn_ended {turn, how, stopped_by?}` (it names no prompt: evidence for a stop taken in that turn) · `outcome {action, how}` (for a prompt, its echo) · `used {action, turn}` (the model's first output after a prompt; either of the two makes the message `effect`) · `head` · `notice` · `quota {until?}` · `compacted` · `closed {outcome}` |

**The daemon sends and does not wait.** Nothing it sends has a reply it waits for, except
the reads, which answer the page's reader and write no row. A request's outcome comes back
as a notice (section 12.1).

Decided now, because the inputs' meaning rests on it **[one-way]**:

- Every command that has an effect carries an **action id** and its **exact target**: a
  prompt its agent and generation; a stop its turn; an answer its request; a close its
  generation.
- **The sidecar keeps three durable states per action id**: `accepted` when the command
  arrives; `possibly_issued` **before** it writes to the harness; `done` with the outcome
  when the harness's own confirmation is in. An action id alone does not prove an effect.
- **A sidecar acts once per action id.** A request it is given again (`owed`, after a
  reconnect) is answered from the record, or not at all while its own write still awaits
  confirmation. Nothing is written a second time
  ([inputs.md](inputs.md) section 1.3).
- There is no message that asks which state an id is in: a request given again is
  answered from the record, and with no sidecar connected and the generation known dead the
  daemon reads that agent's file (section 12.2).
- **The sidecar asks; the daemon never pushes a delivery.** The sidecar sends `take` when
  it connects, when its situation changes (its harness coming up is one such change),
  when it reads `more`, and after each `ask`.
  The daemon answers with one delivery that fits what the `take` says, or with nothing.
  It hands a sidecar only what that sidecar stated in `hello` it can carry out
  (`carries`, [sidecar.md](sidecar.md) section 3.2; the user's decision 122); the rest
  waits.
  **The sidecar holds nothing that waits**: a message waits in the database until the
  sidecar says it is free ([delivery.md](delivery.md) section 2).
- **A stop and a close are acted on when they are read**, whatever is under way; after a
  close nothing more is written to the harness (section 12.1). They come first because
  their order numbers are the smallest, not because anything pushes them.
- A turn's end names the turn, how it ended (finished, interrupted, or unknown after a
  sidecar restart), and the action that
  started it; a turn the harness began by itself names none.
- A notice is dropped unless it came on the connection bound to that agent and generation,
  that generation is the present one, and its close has yet to be accounted for
  ([permissions.md](permissions.md) section 7.1).
- Evidence is matched to a delivery by the action id it names, or by being the only action
  issued for that exact target ([delivery.md](delivery.md) section 5). A turn's end that says
  "interrupted" and names no action does not say which stop caused it.
- For a turn's end to give a delivery the reply `not_answered`, the sidecar must be able to state that
  it saw that turn's posts completely ([chat.md](chat.md) section 3.2).

What N2 and N3 must show for each real harness, since the rules have a branch for each
answer: whether a prompt is echoed with its action id; what its first output of the model is;
whether a sidecar can learn how a request or a turn ended; whether a post can
carry its turn with certainty. A sidecar that stays unreachable is a visible state
("in progress: the sidecar does not answer"), not a promise of a confirmation.

To settle in N2 (round 2's P2-6): the protocol's version in `hello`; where the daemon keeps
the event position it has applied, so a repeated event after a restart is not applied twice
(`(agent, generation, event seq)`); how soon a sidecar releases its lock after its harness dies (12.3); the transitions for
"sidecar died, harness left", "connection only", "closed by hand", "project archived".

## 3. What a sidecar owns

An instance directory `<data>/agents/<id>/`: a lock, the output file, the bodies of large
approval requests. A sidecar holds the lock for as long as it runs, and one that cannot
take it starts no harness and exits: at most one sidecar and one harness of an agent on a
machine (section 12.1 item 6).

**The output log is one SQLite file per agent**, `<data>/agents/<id>/output.sqlite`,
written by the sidecar. **[one-way]** for: it is not in the main database, not synced, not
captured by any session.

```
event(seq INTEGER PRIMARY KEY, generation INTEGER, turn INTEGER, kind TEXT, at TEXT, body TEXT)
  index (turn, seq), index (kind, seq)
action(id TEXT PRIMARY KEY, kind TEXT, state TEXT, outcome TEXT, at TEXT)
```

- Reads are paged and bounded, by `seq`, by turn or by kind; opening a long log at its end
  does not read from the start.
- The daemon opens the file read-only when the sidecar is not there.
- No retention in the first version. The machine page shows each file's size and the total,
  and warns above about 10 GB. Nothing is deleted.
- Claude's and Codex's own session files are not workriver's to manage.
- **The sidecar holds no queue.** It holds what it was given and is acting on: at most one
  message, and the stops, answers and close of its generation. What waits is in the main
  database ([delivery.md](delivery.md) section 3). Its file holds evidence of what it did
  and saw, not the state of a delivery.
- No limits, cuts or budgets against a runaway agent. That is the harness's.

Agent states (the sidecar reports, the daemon writes `agent.state`): `starting`, `idle`,
`working`, `blocked` (an approval waits), `waiting_quota`, `lost` (the connection to the
sidecar is gone; not known dead), `stopped` (known dead; can be recovered), `closed`.
A lost connection is not a dead process: a new generation starts only after the old one is
known dead or its close is accounted for (section 12.4).

## 4. Identity

### 4.1 Tokens and principals — FIXED NOW **[one-way]**

The daemon's entry does three things, in this one place:
**token → principal**. No code after it asks who the caller is. What each principal may do
is the inventory in [permissions.md](permissions.md); the target is resolved and authorized
inside the operation's own transaction, not at the entry.

| Principal | Token from | Bound to | Carried |
|---|---|---|---|
| The user, page | Issued at sign-in | The user | A header, from the page's own storage ([page.md](page.md) 21.2 rule 2) |
| The user, command line | Made at the daemon's first start, kept in the data directory | The user | Read by the command line only when `WORKRIVER_USER=1` is in its environment |
| Agent | Issued when workriver starts it | Agent id, role, project, intent, generation | In its environment (`WORKRIVER_TOKEN`) |
| Sidecar | Issued when it is started | Agent id, generation; `/api/sidecar` only | In its environment |
| Peer (`workriver link`, `workriver fetch`) | Made at the daemon's first start | "Another machine, come in over ssh"; `/api/peer` only | Read from the data directory by those commands |
| workriver itself | No token; never through the entry | The reactions' principal | — |

- A token is 32 random bytes in the local `token` table. Not synced, never printed or logged.
- Claiming a new generation ends both tokens of the previous one. A close ends both tokens
  of its generation when its outcome is recorded. An ended token is
  refused with the reason and never taken for anyone else.
- A generation has at most one live token of each kind. Tokens are issued in the last unit
  before its spawn. Replacing a claim observed dead takes a new generation and ends the
  old pair (section 12.4).
- The command line authenticates with the credential it was plainly given and stops if that
  is refused. With `WORKRIVER_TOKEN` set it never reads the user's token. A sidecar removes
  `WORKRIVER_USER` from what it gives the harness.
- This guards against mistakes. It does not guard against a process of the same account
  reading another's environment or token.
- **The user writes on the page machine only.** On another machine the user's command line
  reads, with two exceptions that are the user's own acts on that machine: setting ssh
  routes, and running `workriver serve` there ([sync.md](sync.md) section 5).

### 4.2 Between machines (direction, N5)

No secret is exchanged between machines. Trust comes from being able to ssh into the machine
and from the record of who the page machine is.

To settle in N5 (round 2's P2-2): at first pairing the page machine checks the id the remote
reports against the one the user confirms, so a wrong ssh target cannot receive the project
stream; a session is bound to the expected peer, its role and the streams it may send;
changing or removing a machine closes its open sessions; `workriver fetch` is the same
principal with the object's own permission.

Decided now **[one-way]**: a delivery or a receipt is read only when its `owner` is the side
its thing names; an order row only from the channel's ordering machine; project data only from the
machine that holds the highest page machine number seen ([sync.md](sync.md) section 5.2).

## 5. Process ownership and leftover processes (direction, N2/N3)

Measured:

| Process | In `claude`'s process group | Ended at close by |
|---|---|---|
| `claude` itself (the sidecar makes it the group leader) | Yes | The group signal |
| MCP servers `claude` starts | Yes | The group signal |
| Children of the tool shell (`nohup … &`, a double fork) | **No**: their own group, parent 1, left behind when `claude` exits | The marker sweep only |

- The marker `WORKRIVER_AGENT=<agent>/<generation>/<tag>` is in `claude`'s environment and
  was measured to reach the tool shell, MCP servers and detached children.
- The close holds the group leader unreaped (`waitid` with `WNOWAIT`) while it signals the
  group, inside one deadline.
- **Before each signal the sweep checks again**: the process's start time, account and
  marker. The N0 probes did not; the product must.
- **An environment that cannot be read is never "no marker".** macOS does not show the
  environment of its own binaries (`/bin/sleep`, `/bin/sh`). A close's outcome lists three
  kinds: ended, alive, unverifiable.
- **What ties a process to an agent decides whether it may be ended without a readable
  marker** (the user's decision 93, «不正常退出按进程树我能理解» / «进程树可以»; it replaces "a
  process whose marker cannot be read is listed and not ended" for the first case):
  - **At a close**, the harness is first let exit in its normal way (how it is asked is
    each adapter's; for Codex its input is closed; the forced end of decision 87 bounds
    it). What is still there after that and is tied
    to the agent **by the process tree read while the harness lived, or by its session**,
    is ended with the rest, each after its pid and start time are checked again, marker
    readable or not: its environment is not read at all, and a workriver the agent started
    under itself is ended with it (decision 154). Only this data directory's daemon and
    what stands under it are left, by the daemon's identity.
  - **At a crash** the tree is gone. Only a marker ties a process then, and one whose
    marker cannot be read is not signalled.
  "Unverifiable" is what could not be checked again before a signal, and is not signalled.
- **A second marker where the harness gives one** (the user's decision 96): a variable of
  the harness's own that names the session (Codex: `CODEX_THREAD_ID`). A process that
  nothing structural ties counts as the agent's when a complete read of its environment
  shows workriver's marker for this start, or that variable equal to `agent.session` and
  no other value of our marker. An extra clue only, with its limits in
  [sidecar.md](sidecar.md) section 6.2.
- **At a crash, also the session of each command process the dead generation recorded**
  (the user's decision 97): the output keeps a command's process id, start time and
  session, and the sweep takes what is in those sessions, checked again before a signal
  ([sidecar.md](sidecar.md) sections 4.3, 6.4). Nothing is listed by working directory;
  for what is still out of reach the page says it can be ended by hand or by restarting
  the machine.
- A process that cleared its environment is not found. That is the stated limit.
- Ending leftover processes is the user's alone, with two exceptions the user decided: a
  recorded harness whose sidecar is certainly gone (decision 88), and what a dead
  generation left, ended before its agent is recovered (decision 94; section 7).

Settled in N2 ([sidecar.md](sidecar.md) sections 6.1 to 6.4; round 2's P2-7 asked for an
independent observation that ties a process to its launch: it is the tree and the
session). For the rest the page reports what the scan cannot see. The platform calls
really used (`KERN_PROCARGS2`, `/proc/<pid>/environ`) are verified one by one.

## 6. Idle reminders and quota (direction, N2; the table is fixed)

**Idle reminders stay.** They are scheduling of the system's resources, not workflow. The
reasoning of the present `server/delivery/reminders.rs` holds: an agent that ends its turn
on a running task is waiting for something. Thresholds: **10 minutes**, then **30 minutes**
(**[two-way]**).

| Situation | First threshold | Still idle at the second |
|---|---|---|
| An idle agent has a task: one that names it and is `todo` (assigned, not started) or `doing`. **Each such task**: an agent with two gets one for each | A message in the task's thread to that agent | The same thread, to the teamlead (the task is the teamlead's own: the intent channel, to the manager) |
| A teamlead is idle and its team is `working` | A message in the intent channel to it | The same channel, to the manager |
| A worker is idle with no task: none that is `todo` or `doing` names it | A message in the intent channel to the teamlead: close it, idle agents hold memory | — |

- Every reminder is an ordinary message with its one recipient; there is no other route.
  It is a system message, so its order number is 1000
  ([delivery.md](delivery.md) section 6).
- **What a reminder looks at**: the agent's row is `idle`, and has been since `state_since`;
  the tasks that name the agent, by state; its team's state. **For a worker there are two
  cases and no third** (the user's decision of 2026-12-02, «b 我觉得b逻辑上更简单»): it has a
  task, assigned or being done, and is reminded in that task's thread; or it has none, and
  the teamlead is told. A task assigned and not started is reminded exactly as one being
  done.
- **A blind worker** falls under the same two cases. With its review assigned or under way:
  the first row, in the review's thread. Otherwise the third row tells the teamlead in the
  intent's channel what the task records. Delivered: keep the worker for questions and
  close it when none remain. Dropped: its review was dropped; close the worker.
- Not sent when the agent is waiting on the user (a gate of its task is waiting, an approval
  is pending; the card of a denial by Codex's automatic review counts for at most its 1
  minute, [sidecar.md](sidecar.md) section 5.5) or `waiting_quota`; **nor when a close has arrived for it, or its team is
  `stopped`**.
- One row in `reminder` per reminder sent (`subject_id`, `kind`, `stage`, `idle_since`), so
  none is sent twice for one idle period. The subject is the task for the first row of the
  table and the agent for the other two.
- All of it is checked again in the unit that writes the reminder and its message
  (section 12.1 item 1): an agent that went to work, was closed or got a task meanwhile is
  not reminded.
- The timer is a deadline set when the agent becomes idle, not a poll.
- **The present "merge" reminder is dropped.** It tells the manager that a unit has been
  ready to merge for 24 hours with no merge seen, or looks squash-merged, and asks it to
  record that. That is the merge workflow and its bookkeeping, not a resource. In the new
  model the team records a merge when it has merged, and a request with no result is
  plain on the page.

**Quota exhausted**: the product records and shows, nothing else. The agent's state becomes
`waiting_quota` with `quota_until`; the machine's `machine_harness` row gets the quota state;
a message goes into the task's thread to the teamlead (an agent with no task: the intent
channel; a blind worker: always its review's thread; the teamlead itself: to the manager, in the same place; a manager: the project
channel, to the user). A later notice that gives the time fills `quota_until` and posts
nothing more (section 12.3). No automatic switch of model,
no automatic new worker, no "wake at reset": **workriver sends no prompt of its own** (the
user's decision 89). While the quota is used up the sidecar's `take` says it is not
free, so no message is handed and messages wait in the database. The agent leaves
`waiting_quota` by itself when its harness says the account may be used again: it is
`idle` again, the sidecar takes, and waiting messages are handed by the ordinary rule. The message whose turn hit the limit is not sent again
([sidecar.md](sidecar.md) section 8.2).

## 7. Recovery (direction, N2)

1. First the harness's own resume: a new generation that resumes `agent.session`.
2. If that fails, a new session. The mechanism guide is given at that session's start
   and tells the agent to run `workriver brief`; the agent is told of the restart by an
   ordinary message, and no prompt is written to a harness that is not a delivery
   ([sidecar.md](sidecar.md) 5.1 and section 9).

How the guide reaches a resumed session is sidecar.md 5.1, for Codex. For Claude it is
N3's: ahead of N3, in three resumes the answers did not follow a guide given with the
resume (sidecar.md 10.1, row 8).

Before the new generation starts, what the dead one left running is ended: by its
marker, by the second marker where the harness gives one, and by the sessions of its
recorded command processes (the user's decisions 94, 96, 97). When it is up, the agent
is told by one system message in its place that it was restarted and that what it had
left running was ended where workriver could find it (decisions 90, 94). [sidecar.md](sidecar.md) section 9 has both. **Before that, what was
handed to the dead generation is settled from its file**
([delivery.md](delivery.md) section 5.2), so the new generation starts with nothing in
progress; what waited for the agent waits on, with its numbers.

- A manager and a teamlead are recovered by workriver. A worker is not: its teamlead sees it
  `stopped` and decides whether to resume it or replace it. For a different blind reviewer, the teamlead
  drops the task and makes a new blind review (§11).
- **Closed is not recovered.** A close that has arrived (its delivery row: there is no
  fence; [inputs.md](inputs.md) section 2.4) closes that agent: recovery leaves it alone. A close asked while the agent is starting waits as a delivery (the user's decision 86): it is handed when the generation binds, first in what is owed, and the sidecar closes at once; a start is not called back. **A manager or teamlead the user closed stays closed until the user starts it
  again**, and so does one whose processes the user ended because it did not answer (the
  user's decision 95: its line shows a start button); the manager may not restart a teamlead the user closed. One that died by itself
  is recovered as before. While a teamlead is closed its intent shows it, and its workers
  may finish and deliver what they hold. A finished or stopped team's agents are not
  started again.
- Where an agent works ([data.md](data.md) section 6.1 has the layout): each repository of
  a project with a remote URL has its base clone at the fixed place
  `<data>/repos/<project id>/<repository name>/` on every machine, used only to fetch and
  never worked in; the teamlead makes its worktrees in
  `<data>/repos/<project id>/<repository name>.worktrees/`, works in them, and merges its
  line into that repository's trunk there when the manager or the user says so. For a repository
  with a local path the base is that path itself, on that machine only, and the worktrees go in the
  same `<repository name>.worktrees/` place.
  **A manager has no code**: it works in `<data>/projects/<project id>/`, an empty
  directory, on whichever machine is the page machine.
  workriver runs no git; the brief says each repository's base and its worktrees place, and
  mentions `.local/` at the project's level (`<data>/repos/<project id>/.local/`, with
  `.local/<repository name>/` for one repository's own files), the convention for
  machine-local files that are not in git.
- At its start the daemon checks claimed launches under X25, accounting for a spawn made
  before the crash. Once project state is current, X2 marks a live team `stopped` if its
  intent is abandoned or missing from P. For a `stopped` team, X2 closes each agent still
  not `closed` without waiting for project state. The consumer observes each agent's generation
  and settles what is owed under section 12.2. A bound sidecar reports its running state;
  without a binding, a running row becomes `stopped` if observed dead and `lost` otherwise. Nothing is recovered from `lost`.
- `workriver brief` reads the database only and prints, for the caller's role, all a new
  session needs (FIXED NOW: N1 builds it):

  | Role | Holds |
  |---|---|
  | Teamlead | **The project's repositories: each one's name, its base on this machine (the fixed clone, or the local path), the place for its worktrees (`<repository name>.worktrees/`), the project's `.local/`, and which repositories cannot be used here (a local path on another machine)**; the intent's goal, delegation note and model settings; the handoff of the intent it supersedes or was split from; each line's state and handoff; each task's state, agent and delivery note; undecided findings; waiting gates and pending approvals; **its merge requests, each with its candidate commit and its result if it has one (it merges when the manager or the user says so in the channel: fetch the trunk, merge the candidate commit, push, record the result; the order, the turn and a sending back are not in a brief in this version)**; each of its agents' state; messages that @ it and it has not answered, and the latest of its channel; its latest notes |
  | Manager | Each intent's state, its machine and whether that is online; **the project's merge requests across its repositories: every request, its intent, its repository, its candidate commit, each result** (it sees the whole across intents, tells each teamlead in its channel to wait or to merge now, and never merges; the queue's order and the turn are not in a brief in this version); each repository's source and machine; open to-dos; what needs the user; each machine's harnesses and quota; the project channel's latest messages and unanswered @s |
  | Worker | Its task's text; the delivery notes of the tasks it comes after; its thread |
  | Blind worker | Its task's text and its thread, and **nothing else**: not the delivery notes of the tasks its task comes after. The same before its delivery and after |
- A manager whose launch failed stays `stopped` with the reason. Its row keeps the
  project's start try for that launch. Only a newer `project start-again` retries it,
  including across a page service restart (the user's decision of 2026-12-02).
- The managers stop with the page service and normally start with it. Before it stops, the
  service posts each manager one system message to note what is unfinished as `todo`.
  The stop goes on when that turn ends or the user says not to wait. There is no reply protocol.
- Long-term rules are not tabled in this version. One section of the manager's mechanism
  guide says how to keep them (the user's memriver) and to copy what applies into
  `intent.brief`. No code reads or writes rules.

## 8. Claude and Codex (direction, N3)

Kept from revision 2, with the review's narrowing (P2-7):

- The command: `claude -p --input-format stream-json --output-format stream-json --verbose
  --include-partial-messages --replay-user-messages --permission-prompt-tool stdio
  --permission-mode … --model … [--resume …]`, the user's own `claude` and login.
- **What the handshake can check**: `initialize` succeeds; the version, model, mode and
  session in `system/init`; the one capability relied on (`interrupt_receipt_v1`). **It
  cannot check** that `can_use_tool` callbacks come, that hook and rule asks reach the host,
  that the classifier falls back to asking, or that resume works. No version allow-list.
  Ahead of N3 (2.1.336): in two starts left 2 s without an input, the session id the
  caller chose was in no frame; whether `system/init` itself comes before an input was
  not looked at. What "up", a resume that took and the session rest on for Claude is
  open for N3 (sidecar.md 10.1).
- **A `result` is not quiet**: an approval may come after it, the harness may start a turn
  by itself, an empty result may come while input closes. The sidecar keeps reading, keeps
  several requests pending at once, and counts turns itself.
- **A stop is judged by the turn's end**, not by the interrupt's acknowledgement.
- **The classifier**: a single refusal is a notice with no request to answer; from the third
  in a row it is a request. Shown as measured; the samples were few and used a rule the
  probe controlled. Ahead of N3, with an API key: six single refusals, six notices, and
  no operation that allows one retry in the two places looked at (sidecar.md 10.1); a
  third in a row was not run, so the request at the third is N0's and is to be seen
  again on the present version.
- **PATH**: the daemon takes the user's login shell's full PATH once at its start, with a
  bounded, marked output so a greeting is not taken for a path, and gives it to the harness.
- **MCP configuration is never passed on the command line** (it would show in the process's
  arguments).
- **The behaviour test** is triggered by the user from the machine page, uses real quota, and
  never blocks a start. It uses a controlled configuration with fixed stimuli and asserts on
  files and frames. The machine page shows, per harness: the executable really used, its
  version, the last version that passed (kept apart from the latest run's outcome), and
  "not tested" or the failure's summary.
- Not claimed: that hooks, skills and MCP behave as in a terminal under every configuration.
  N3 states what was verified.
- **Measured ahead of N3, and not tested by it**: sidecar.md 10.1 has both lists and the
  questions left for N3. Not tested: a quota's reset, two approvals held at once, a
  subscription login, a signal in a close.
- Codex: `codex app-server --listen stdio://`. The full option mapping for its three request
  kinds is sidecar.md 5.5. Use cases run against the real binary answered nine of its
  options once each (sidecar.md 14.1.3); an option no case answered ends "cannot be
  confirmed", and an option the adapter does not know is offered under an id of the
  adapter's own.
- Code that knows a harness lives only in the sidecar's `adapter/`.

## 9. Models and harnesses — FIXED NOW

| What | Where | Set by |
|---|---|---|
| The manager's harness and model | `project.manager_harness`, `manager_model` | The user |
| An intent's teamlead harness and model | `intent.lead_harness`, `lead_model` | Default from the project; the manager or the user, when the intent is made or delegated |
| A worker's harness and model | `agent start --harness --model`; a blind review's worker: `task assign --new --harness --model` | **The teamlead's free choice among the harnesses installed on its machine** |

- **There is no per-intent range of worker models and no refusal by range.**
- **`agent start` refuses only a harness that machine does not have**, and lists what it
  has. `task assign --new` uses the same harness check. The model is passed to the harness; the harness's own error is returned as it is.
- The product starts what is named and shows what each agent really runs (`agent.runs_model`,
  `runs_version`). It does not judge the pairing of implementer and reviewer.
- A task records at delivery what its agent was started with and what the harness reported
  it ran; where the harness reported nothing the page says "not reported".

**Harness detection.** The daemon detects the installed harnesses (path, version) at every
start and writes them as rows of its own machine (`machine_harness`), synced to all. The
machine page has "detect again". A start that fails because the harness is missing updates
the row. No polling. A list of models is recorded when the harness offers one, for reference
only, never to refuse.

- **The approval mode** is the project's (`project.approvals`), with an optional setting per
  machine (`project_machine.approvals`). It is given to the harness when an agent starts.
- **A delegation names a machine.** No directory is registered and none is checked. A line
  in a repository with a local path can be made only on that repository's machine, so an
  intent that needs one is delegated there ([data.md](data.md) section 6.1).
- Nothing about capability blocks a delegation or a start. A failure is reported as it is
  (`team.fail_reason`).
- A quota time that has passed, or was never given, is shown as "last seen".

## 10. Install, upgrade, autostart (direction; the rule is the user's)

- Install and upgrade are manual: the user does each machine.
- The machine page shows each machine's version. One that differs from the page machine's is
  marked, and **only its sync stops**: the team there keeps working locally.
- Autostart of a remote daemon is the user's to configure; the documentation gives the way.
  workriver installs nothing into the system.
- **After a remote machine reboots, its team does not come back until its daemon is
  started.** A cut network is different: there the team keeps working.

## 11. Commands — FIXED NOW

One set for managers, teamleads and workers. Full ids only. Names are **[two-way]**; that
each write is one command with one transaction is not.

```
workriver brief
workriver chat post [--project ID | --intent ID] [--thread MESSAGE] [--to RECIPIENT] --text …
workriver chat read (--project ID | --intent ID) [--thread MESSAGE] [--before POS] [--limit N]
workriver project add | edit | archive | start-again                         # the user
workriver project repo add | edit | remove                                   # the user
workriver project machine --approvals                                        # the user
workriver machine add | route | remove                                       # the user
workriver intent add | edit | rank | delegate --machine M | start-again | abandon | supersede | split | done   # the manager, the user
workriver team finish --handoff-file F                                       # the teamlead
workriver line add [--repository R] | edit | close --handoff-file F | reopen | drop   # the teamlead
workriver task add | edit | assign TASK AGENT | start | deliver --note … | drop | show | list
workriver task assign TASK --new NAME --harness H [--model M] [--dir D]      # the teamlead, for a blind review: makes its worker
workriver finding decide ID accept|reject|defer --note …                     # the teamlead
workriver merge request LINE --branch B --sha S | withdraw ID                # the teamlead
workriver merge done ID --sha S --how H | failed ID --note …                 # the teamlead, after merging
workriver agent start NAME --harness H [--model M] [--dir D]                 # the teamlead; a task is given with `task assign`
workriver agent status | read | stop --generation G --turn N | close --generation G | resume | list
workriver note …     workriver todo …
workriver harness detect | check                                             # the user
workriver serve [--emergency | --keep]                                       # the user, on that machine
```

- `chat post` takes **at most one** `--to`. With no place given, an agent's post goes to the
  place of the message that started its turn when the daemon knows that for certain; else it
  is refused and the agent names the place. Every operation and who may run it is a row of
  [permissions.md](permissions.md).
- **A worker comes only from its teamlead's command**: `workriver agent start`, or, for a
  blind review, `workriver task assign --new`. A harness's own sub-agents and processes an
  agent starts are not workers: no task can be given to them and they have no token.
- **A blind review is assigned by making a new worker for it** (the user's decision of
  2026-12-02: «task assign的时候假如是盲审强制创建新的worker呢»). `task assign TASK AGENT`
  refuses a blind review; `task assign TASK --new NAME --harness H` requires an unassigned
  blind review. The S7 teamlead guide says to run it when the review can start: it
  launches the worker at once, even if a predecessor has yet to deliver.
  To change reviewers, drop the task, make a new blind review and assign its new worker.
  In one unit it writes the worker's row, with the task it was made for, the task's agent
  and the "assigned to you" message; the daemon spawns the claim like any other. That worker
  is the task's for its whole life: it sees that task's thread only, takes no other task,
  and after delivering stays to answer questions there until the teamlead closes it with
  `agent close`. The next blind review gets another worker. **It is a form of `task assign`
  and not of `agent start`** because it is the smaller change: the task says it is blind, so
  the command that resolves the task picks the form with nothing new to say; `agent start`
  keeps "assigns no task" and needs no option that marks an agent, and no agent can be made
  blind without the task it is for.
- **Three commands of `merges` are not in this command line**: `merge queue`, `merge turn`
  and `merge return` (the user's decision of 2026-12-02: «根本不告诉agent有这3个»). They are
  absent from the command tree, from its help and from the built-in guides. What they do is
  built and stays behind the local API with its rows and their authorization
  ([permissions.md](permissions.md) W19–W21). In this version a teamlead that is ready says
  so to the manager or the user in the channel (`merge request` writes that message), the
  manager looks at the whole across intents and answers in the channel: wait, or merge now.
- There is no command to prompt an agent: @ it in a thread or a channel.
- A teamlead is started by the daemon when the delegation arrives. A manager is started by
  the page machine's daemon with the page service and stopped with it: one per open project,
  subject to the close and failed-launch rules of section 7. A project made while the page
  runs gets its manager then. Archiving a project closes its manager.
- **Whose word an agent follows is said in the guides, not classified by the product**: the
  user's by everyone; a manager's by a teamlead in what is the manager's to coordinate; a
  teamlead's by its workers. A message reaches an agent with a head that names its sender
  and the sender's role from workriver's records, then its text as it is
  ([chat.md](chat.md) section 3.2).
- workriver's built-in guides teach the mechanism only: these commands and what follows
  from them. How the work is run comes from the project's own rules, which the manager
  writes into the delegation note.

## 12. `agents`: taking and handing, notices and restarts — FIXED NOW

N1's `agents` module is built to these rules, and N2 puts the sidecar under them. They add
to sections 2 to 7 and change none of the fixed parts: the tokens, the action record and its
three states, the tuple (agent, generation, turn). This section moves into "now" the part of
section 2's protocol that N1's interface needs (12.8); the rest of it stays N2's.

### 12.1 Who decides what: the sidecar takes; in the daemon one dispatch, one queue, one consumer

The user's decision 83 made the connection a subscription: the sidecar subscribes to the
daemon. Decisions 102 to 106 say what it carries: **what waits for an agent waits in the
database, the sidecar asks for one delivery at a time and says its situation, and the
daemon records `handed` and then gives one** ([delivery.md](delivery.md) section 2). The
earlier reading of decision 83, a queue inside the sidecar, is gone. **Nothing in the
daemon is decided at one moment and carried out at a later one**: no step of the daemon
spans two units of work with a wait between them.

1. **What is sent to an agent is a delivery row, and the daemon never calls a sidecar and
   waits for it.** The row is written when the thing arrives on the agent's side
   ([delivery.md](delivery.md) section 4.1), in one unit that checks, once, what the
   daemon can know about it (the exact target, the generation, whether a close of it
   arrived, the team, the recipient's scope).

   | Sent to an agent | Its row | The daemon's part |
   |---|---|---|
   | A message, an answer, a stop, a close | `delivery`, by the rows of [delivery.md](delivery.md) section 4 | Arrival; `more`; the answer to a `take`; applying the sidecar's reports; settling a dead generation's |
   | A launch | The agent's row `starting` for a generation: the claim (12.4) | This one is the daemon's own to carry out (item 5) |

   The machine's daemon carries out a user-ordered sweep on the named processes (12.2).
2. **The sidecar's connection is its subscription.** Three frames go down it:
   - **`owed`**, once after `hello` binds a connection (12.3, S1): every delivery handed
     to that agent's present generation that has not ended, close first. It is how a
     sidecar that reconnects, or a daemon that restarted, come to the same view. **A
     waiting close of that generation is handed in the binding's own unit and is in it**
     ([delivery.md](delivery.md) section 9): a close always fits, so the binding is its
     take.
   - **`more`**: "something waits for your agent". It carries nothing. It is sent to a
     bound sidecar after a unit that made a delivery `waiting` for its agent.
   - **`ask`**: one delivery with its content, sent **only in answer to a `take`** and
     only after the unit that made it `handed` has committed.

   Sending does not wait: the daemon writes to the connection and goes on, and a
   connection that cannot take the write is dropped (it is then a lost connection, 12.2).
   A frame that was lost is made good: a lost `more` by the sidecar's next `take` (it
   takes at every change of its situation), a lost `ask` by the next `owed`. A request
   given twice has one effect, by its action id.
3. **The sidecar decides when it can take, and the daemon decides which.**
   - The sidecar sends **`take {free, turn?, open}`**: whether a message can be written
     now, the turn a stop can be carried out on now, the open requests. It sends one when
     it has bound and read `owed`, when its situation changes (**the harness comes up**, a
     turn starts or ends, **the harness names its turn**, a request opens or settles, the
     quota comes back), when it reads `more`, and after each `ask`.
   - On a `take` the consumer, in one unit: reads the agent's waiting deliveries in order
     (order number, then arrival number) and takes the first that fits: a close always; a
     stop whose turn is `take.turn`; an answer whose request is in `take.open`; a message
     when `take.free` and no other message of that agent is `handed` or `taken`. It writes
     `handed` and `handed_to`. After the commit it sends `ask`. When nothing fits it
     writes and sends nothing.
   - **The daemon reads the situation from the `take` and from nowhere else.** It does not
     read `agent.state` to hand, does not wait for an agent to be idle, and does not look
     for agents that are free.
   - **A stop and a close need no rule of their own.** They take effect when they are
     read, also in the middle of a turn. **A stop is handed only when it can be carried
     out** (decision 137): `take.turn` is stated once the harness has named its turn, so a
     stop given while a prompt is written and not yet answered waits in the database, and
     the sidecar's next `take` brings it ([sidecar.md](sidecar.md) section 4.5). Read, it
     interrupts the turn it names; "already ended" is only for a turn that is not the
     running one. A close ends the turn, the harness and
     the group (section 5).
   - **After it has read a close of its generation the sidecar writes nothing more to the
     harness.** For what it was given before, it reports the recorded outcome or, when
     confirmation can no longer come, settles it before reporting `closed`. A sidecar that
     finds a close in `owed` before it started its harness starts none. No delivery is
     handed after the close arrived: the others ended in the close's arriving unit.
   - An answer is written if its request is open, and is "not written" if it has ended.
   - **Every delivery it was given gets exactly one outcome, as a notice** (12.3). A
     close's outcome is the `closed` notice, after the others'.

   So "a close" and "a prompt written" are ordered in one place each: the database orders
   what is handed, and the one process that writes to the harness orders its writes. The
   same holds for a team's stop: X2 writes a close delivery for each of its agents.
4. **In the daemon: one dispatch out, and one queue with one consumer in.** The user's
   decision 85 (the words and the sketch are in [README.md](README.md) section 3.4).

   **The way in is one queue for the whole daemon, and one consumer takes from it.**
   Everything that happens to an agent of this machine goes into it as an event: a
   connection bound by `hello`; each notice of a connection, in the order it arrived
   there; a connection's end; the exit of a sidecar child this daemon spawned; "rows
   changed"; a deadline the consumer set (to observe liveness again, 12.2); a sweep's
   completion. The consumer takes one event at a time, in the queue's order, and handles
   it **in one unit that reads the agent's row and writes by 12.3**. It waits for nothing
   between two units. It is the only writer of what is so on any agent's row, the only
   one that binds a connection, the only one that publishes and the only one that spawns.
   **There is no task per agent and no table of tasks**: an agent made while the daemon
   runs is a row, and the next pass finds it there.

   - The thread that reads a connection authenticates the frame and puts it in the queue
     with its connection. On `Connected`, the reader supplies the agent and generation from
     the authenticated token. The agent and generation in `Hello` do not decide the binding. A connection's
     identity is never reused in the life of the daemon. **The reader never applies a notice.**
     A notice whose connection is not the one bound now is dropped and that connection
     is hung up (its sidecar says `hello` again). The end of a superseded connection, and the exit of a child other than the
     one held for the row's generation, change nothing.
   - "Rows changed" comes from the store's change notice after any commit touching a table
     read by an `agents` reaction in [code.md](code.md) section 2, including things that
     arrived from applied packets and delivery rows. The watch may include more tables.
     The event names no agent. At most one waits. Taking it clears its mark before the pass reads, so a
     commit during the pass can queue the next one. A pass that changes nothing commits
     nothing. If its first read fails, it queues one "rows changed" after a pause under
     the same mark.
   - **The queue is bounded per connection**: a connection has at most a fixed number of
     notices in the queue (N2 sets it), and its reader waits beyond that. A sidecar that
     reports faster than the consumer handles slows its own connection; no other agent's
     notice waits behind more than that number of its. The daemon's own events are few by
     construction: one "rows changed", one deadline per agent, one exit per child.

   **What the consumer does for deliveries: four steps, and nothing else moves a
   delivery's state.**

   | Step | On | In one unit | Then |
   |---|---|---|---|
   | **Arrival** | "Rows changed", and the daemon's start | **One unit per thing**: a thing that cannot arrive yet (a stream it needs is not here) holds itself only; the bound of its source stops at it, the things after it and the other side arrive. Each pass reads, per side and source, at most a page of records from the bound (every record read counts, those that arrived before included) and, while the bound waits at a hole, at most a page more from where the walk's fair progress stands (a mark in memory, never the record), so a later thing is tried however many before it wait. Gives a row to each thing that names this side and has none: `waiting`, `unclaimed`, `moot` or `taken_back`, with its arrival number; ends by row 9 what a newly arrived close, a settled request or an ended turn makes moot; applies a take-back to what still waits: "rows changed" of a table of things makes it read the things with `void_at` set whose delivery here is `unclaimed` or `waiting` ([delivery.md](delivery.md) section 4.2; rows 3, 4, 6, 6a, 6b, 6c, 8, 9). One unit per thing, a bounded number per pass; if more remain that a pass can reach it gives the queue a turn and goes on: a full page from the bound that stops at a hole is not such (what follows the hole is the progress read's), and a full progress read is | Sends `more` to the bound sidecar of each agent that got a waiting delivery |
   | **A take** | `take` on the bound connection | Hands at most one (item 3; row 7). The unit reads the thing's `void_at` first: a thing taken back is `taken_back` and is not handed | Sends `ask` |
   | **A report** | A notice on the bound connection (12.3) | **One unit** on the agent's own side: what it says of the agent (12.3), its delivery entry ([delivery.md](delivery.md) section 5.1; rows 11, 13 to 16 with 14a, 21 to 25, with what follows: a request settled, the failure notice of row 24) and the position of that stream (sidecar.md 3.5). The unit checks, inside, that the connection's generation is the row's present one, for every live frame (a `take` and a frame it does not know included); else it is refused and the binding ends. A live frame whose generation's close is accounted for changes no delivery: it only moves the position. For a manager, whose deliveries are P's, the agent's part and the M position in a unit of its machine, then the entry and the P position in one of P; each is applied only above its own stream's position, so either is done once whichever failed | — |
   | **A death** | An observation that says a generation is known dead (12.2), from any state of its row (`starting` included: a launch whose close arrived is recorded `stopped`) | Settles from its file what was handed to it (row 17; a file that cannot be read: `unknown`, and nothing waits for it) | Its close is carried out by the pass (next table) |

   **What the daemon owes deliveries is read in the pass, from the keeper's own rows**,
   never from the agents' rows plus the consumer's memory. On "rows changed", and at the
   daemon's start, the pass pages, on each side this machine keeps, every delivery that has
   not ended, by agent and generation (in progress, a close waiting or handed, an answer or a
   stop waiting) and by agent alone (a message waiting), also after the agent moved on, and
   reads the agent's row to know whether its object is gone. It is settled before the next
   holder takes or the next generation is claimed: a claim reads, in its unit, that nothing
   of the present generation is unsettled (12.4). The read seeks, in each kind's own index,
   the next (agent, generation) after the last one read, so a page costs its keys and not
   the deliveries behind them. The same holds for the roles' channels. **Every paged read
   gives its page and where the next one starts** (none only at its end): no reader infers
   the end from how many came, and no provider gives fewer than it was asked without saying
   so. **The pass's reads are one walk**: a pass reads a few pages of each, and the walk goes
   on at once (its own continuation, no change of rows) from where each read stands, until
   every read reached its end. A change of rows that comes while the walk is under way may
   be behind a read's cursor: once every read reached its end, one more whole walk follows.
   A walk that ended on rows that did not change is not continued. The pass also
   reads on each dead generation's file not yet read to its end (`agent_unread`, 12.4). For
   each:

   | The rows show | The pass, each in its own unit |
   |---|---|
   | (b) Anything not ended of a generation the agent row shows closed (`closed_generation` with `close_outcome`), whether or not its sidecar is still bound | The agent is closed, one event: every close of it takes effect from the recorded outcome (row 6c's `effect`, as for `closed`) and what waits for the agent ends by row 9 |
   | (a) Deliveries in progress handed to a generation that is dead (below the row's, or the row `stopped`/`closed`), none of it bound | Settled as for a death (row 17), from the file when it can be read; an answer or a stop of it that waits ends as `harness_gone` |
   | (c) A close of a generation known dead | **The daemon takes**: its own entry (row 18, a hand `by` the daemon), apart from the file's reading. A close `handed` to that dead generation **is** the sweep in progress: the pass starts the marker sweep for it once (again after a restart), **under the close's own action id**; on `Swept`, only while the close its action id names is still handed to that generation, row 18a, and the close's outcome is recorded in the same unit on the agent's own side; an end that names no such close changes nothing |
   | (d) A role's message `unclaimed` | Each in its own unit: claimed when the role has a holder (row 3), or ended by row 9 (`intent_abandoned` when the intent's team is stopped); one that cannot be yet holds only itself. The channels are paged on an index of their own columns |

   Neither a mark in memory ("settled") nor `more` triggers any of these: `more` is for a
   bound sidecar only.

   **There is no walk of waiting messages and no look at who is idle.** Arrival asks
   nothing about any agent's state, so it is never held up by one; which delivery an agent
   gets is decided at its own `take`, from one index
   ([data.md](data.md) section 6.2). An agent with no bound sidecar gets no `more` and
   takes nothing: its deliveries wait.

   **The rest of the pass.** On "rows changed", and once at the daemon's start, the
   consumer also reads this machine's agents whose close is not accounted for and, for
   each, **in that agent's own unit** ([code.md](code.md) section 2, rule 7), does what
   `agents` owes: the spawn of a claim (item 5), the recovery, and the other rows of
   `agents` in code.md section 2's table.

   **The way out has no queue in the daemon.** The dispatch is the consumer's own step and
   holds no state: after a unit returns it writes to **that agent's bound connection and
   to no other**: `owed` when S1 binds, `more` after an arrival, `ask` after a take.
   **Nothing is sent to every sidecar for each to discard**: a blind worker's sidecar, and
   later a sandbox agent's, must not receive another agent's content, so what an agent's
   sidecar receives is selected from the rows by the agent, in the daemon.

   **The dispatch keeps no list of which agent a delivery goes to** (the user asked, and
   agreed with this answer). Two things answer "where does it go":
   - *Which agent a delivery is for* is on its own row. The dispatch reads "what is handed
     to agent X" and "what waits for agent X" from rows.
   - *Which connection agent X's sidecar is on* is a map in the consumer's memory. Only the
     consumer writes it, when it handles a `hello` or a connection's end, both events of
     the one queue. It holds no worker and causes no action by itself. If it is wrong or
     empty (a dead connection, a restart) a send fails and nothing else happens: the
     sidecar's next `hello` binds again, `owed` gives what was handed, and its `take`
     gets what waits.
     Two connections for one agent at once: the later `hello` takes the binding, the
     earlier connection is ended and nothing more is sent on it. Tokens are per
     generation, so a connection of another generation never binds.

   The sketch draws the dispatch as its own box, and it is its own function; it is not a
   second task. As the consumer's step, the order is:
   - On a binding, `owed` is the first thing written; no `ask` goes before it.
   - **`handed` is committed before `ask` is written**, always. A daemon that dies
     between the two leaves a delivery `handed` that the sidecar never saw; `owed` gives
     it at the next binding.
   - **A delivery is not given after its outcome was applied**: it has ended and is in no
     `owed`.
   - A `take` is answered after the events that were in the queue before it. Item 22 of
     [perf.md](perf.md) measures the user's press to the sidecar's act for a stop and a
     close while notices arrive. Should it matter, `more` can carry the stop or the close
     ([delivery.md](delivery.md) section 9); nothing stored changes.

   **What orders events across agents is the queue**: the order in which their sources
   put them in. A connection's notices keep their order; two connections' notices have no
   order but the queue's, and no rule reads one. The one order across agents that the
   rules do state, arrival in `ord` ([inputs.md](inputs.md) section 1.6), follows: only
   the consumer runs arrival, so two runs never overlap, each unit reads whether its thing
   still has no row, and the rows commit in that order. For one agent, what is handed
   first is the two numbers' and nothing else's.

   **The consumer's memory** is its own and no record (12.7): per agent, its binding (the
   connection, the generation, the binding's file and what it carries) and the frames held
   for it; the child it holds for the row's generation; a launch
   failure not yet written (a child's exit, item 5). The connections' map. The generations
   it found `starting` when it began (it observes those before any spawn, 12.2) and the
   agents whose row it could not read then. (It keeps no set of the sweeps it asked for: one execution per action id is the
   runtime's, sidecar.md 6.0.) The report it is applying (a
   panic counts it, sidecar.md 3.5). The walk under way: where each of its reads on each side
   stands (arrival's fair progress among them), and whether a change came meanwhile. A
   `starting` generation it meets later was claimed during its life. It spawns only if
   it has spawned none for that generation in its life: a child held, an exit kept or
   a spawn under way each precludes another spawn. Only the consumer reads or writes
   this memory, so nothing is installed twice and no lock guards it.

   The store has one write connection, so writes for different agents already take turns.
   `Needs:` **no handling waits for another process.** What keeps each step short:
   - A unit is the local database. The consumer runs on a thread of its own, never on the
     threads that read the connections. `Needs:` another writer must release the write
     connection without a long wait. While it holds the connection the consumer may
     stall for every agent. N5 checks this during whole-content replacement and measures
     a close's commit to its publication ([sync.md](sync.md) section 3).
   - `publish` writes into the connection's buffer and returns; a connection that cannot
     take the write is dropped. N2's buffer must admit the largest single `owed`, so a
     new binding can take its first write.
   - `spawn` starts the process and returns; it reads nothing from the child. The child's
     exit comes back as an event.
   - `observe` tries the instance lock and looks at the machine's processes; it never
     waits for a lock. For an unbound agent the consumer observes at startup, at its
     connection's end, on its child's exit, when it is told to look again and when a close owed is
     first seen. Other passes make no fresh observation. `recorded` reads a local
     file of a generation known dead.
   - Whatever signals processes and waits for them (a sweep) is started, and its
     completion is an event. The orphaned harness in [sidecar.md](sidecar.md) section 6.5
     is the one case where the observation sends a signal in this handling without
     waiting for exit. A deadline is a timer that puts an event in the queue.

   If N2 finds one of these slow on a real machine (a spawn from a slow disk), that call
   is handed to another thread and its result comes back as an event; the consumer then
   holds "spawn under way" for that generation where it holds the child **[two-way]**.

   **A handling that fails** (a store fault) is logged; the consumer ends that agent's
   binding, sets its deadline and goes on with the next event, so the others are still
   handled. A binding that ended on a report is counted by that report's `seq` (an outcome
   given again included) in a row (`agent_stuck`, [data.md](data.md) 6.3); a panic while it
   is applied counts too, and a binding that ends normally breaks the streak. From the third
   in a row on the same `seq`, that one report is passed over (not applied, each stream's
   position moved past it), live or from the file, and the agent shows it; everything else
   of that sidecar is applied, `take` works and a close's outcome is recorded. A daemon's
   start keeps the row (sidecar.md 3.5). **A consumer that panics** is 12.7's row: the same
   path as a daemon restart, after the panic is counted.

   An agent's row has two kinds of columns:

   | Columns | Written by | How |
   |---|---|---|
   | **What is asked.** The claim: `generation`, `state = starting`, the manager's `launch_try`, and what claiming resets (12.4). A close asks by its delivery row alone (12.6): the agent row has no fence | The command or reaction that asks (X1, X10, X12, T6a, T14, T17). The consumer also claims when it observes a `starting` generation dead with nothing of it unsettled on the keeper's rows (12.2, 12.4) | One unit, under 12.4's conditions read in that unit |
   | **What is so.** Every other value of `state`; `state_since`, `turn`, `ended_turn`, `session`, `runs_model`, `runs_version`, `start_error`, `quota_until`, `closed_generation` with `close_outcome` when a close is accounted for, and the tokens' end at a close | The consumer alone | One unit per notice or observation, by 12.3 and 12.2 |

   **No command and no reaction writes what is so**, and none reads it to carry something
   out later. A reaction that goes over many agents (X2, X14) writes each agent's
   row in that agent's own unit; `more` follows from the commit. `work`, `inputs`
   and chat ask for something about an agent by writing their own row (the thing, which
   arrives as a delivery) or, for a claim, through `agents`' function in their
   unit; they never write what is
   so. There is no speculative mark: a row becomes `working` only when its sidecar says so.
   `Needs:` the row a unit read cannot change before that unit commits. Under SQLite writes
   are serial. A database that several daemons write gives it by reading the row for update,
   or by a serializable unit that is run again ([code.md](code.md) section 4.5).
5. **The spawn is the daemon's own, since there is no sidecar yet.** The claim is the row
   `starting`. The consumer, in its pass, in one unit: the row is `starting` for that
   generation, no close of it arrived, its team (if any) is not `stopped`, and the consumer
   has spawned none for that generation in its life (item 4). It issues the generation's tokens,
   then starts the sidecar child and keeps its handle. One consumer reads its own memory, so a generation is
   spawned once whatever the order of events. The first `hello` binds and gets `owed`; the row
   stays `starting`, including when a close of it arrived. Before the harness starts, `hello` reports
   `starting` and omits the session, model and version. Only after reading `owed` does the
   sidecar start its harness. A close in it (a waiting close is handed at the binding,
   X2's for a stopped team included) goes first: it starts no harness and S7 accounts for
   the close. Otherwise X11 completes
   on the first report that the harness is up, with its session, model and version. A
   `spawn` error, `state stopped` or the present child's exit before that report fails the
   launch with `start_error` (X11); a close that waits is then carried out under 12.2.
   When the child exits and that generation is not yet known dead (the harness lives a
   moment longer), the consumer keeps the exit and its error and fails the launch when an
   observation shows it dead; it claims no new generation for it (12.2's row for a
   `starting` generation found dead is for a restart, where this daemon held no child).
   After a daemon restart the consumer observes first (12.2).
6. **Under the daemon, the sidecar.** A sidecar holds its instance directory's lock
   (section 3) for as long as it runs; one that cannot take it starts no harness and exits.
   So a machine has at most one sidecar and one harness of an agent, whatever asked for
   them.

**What touches an agent's row or its sidecar outside these**: nothing. Reading the row is
anyone's (authorization, the page, a refusal at the entry); a read decides at most what its
own unit writes.

**One agent never waits for another's sidecar.** The daemon makes no call that waits, so
there is nothing to bound in a row of reactions; each sidecar takes for its own agent. In the
daemon an agent's event waits only behind the short handlings before it in the one queue
(item 4). What N2 still bounds: the connection's write buffer, a connection's share of the
queue, and how long a silent connection counts as bound.

**Nothing is in doubt in the daemon.** A delivery handed and without an outcome is in
`owed` at the next `hello`; the sidecar answers from its action record. The daemon keeps no
deadline for a delivery and asks nothing again by a timer
([delivery.md](delivery.md) section 7). With no sidecar connected what waits stays
`waiting` and the page shows "not delivered"; what was handed shows "in progress". A close
is then not immediate: 12.2 decides what is known.

**What a second backend must give** is item 4's `Needs:`, and for a take: the unit that
hands is serial with every other unit that hands to, or ends a delivery of, the same agent. **Several daemons later** (one shared database, one daemon
per machine): a sidecar connects to its machine's daemon alone, so each daemon has its own
queue and its one consumer, for the agents whose row names its machine; the dispatch and
the spawn of item 5 are that consumer's. There is one consumer per daemon, never one for
the database. Any daemon may write a thing's row; what must then be true is that the daemon
holding the connection learns of a commit made elsewhere (a notice across daemons that
puts "rows changed" in its queue, or the sidecar subscribing again), and that one daemon acts for a machine. N1 covers one daemon
and a restart after it dies. In N2 the daemon takes its data directory's file lock at start
and holds it while it runs. For a later deployment with a shared database, a lease there
could give containers the same single-daemon guarantee.

### 12.2 Liveness has three answers

The runtime answers, for an agent and a generation:

| Answer | Means |
|---|---|
| `alive` | A sidecar of that generation is connected (bound by its `hello`) |
| `dead` | **Known**: the sidecar said so (`state` `stopped`, `closed`), or an observation of the machine shows it (the instance lock is free and the sidecar and harness are gone). Detached tool children can survive them and are handled by the marker sweep. N2 says which observations count; a missing connection is never one |
| `not known` | Everything else: no connection yet after the daemon's restart, a lock held with no connection, a runtime that cannot answer |

| Who asks | `alive` | `dead` | `not known` |
|---|---|---|---|
| The consumer, at the daemon's start and when the agent's connection ends, for a row `idle`, `working`, `blocked`, `waiting_quota` or `lost` | Nothing. Whether it is idle or working is the sidecar's to say (`hello`, 12.3): **the check never writes `idle` or `working`** | `stopped` | `lost`; a row already `lost` stays |
| A row `starting` with no child of this daemon for that generation: after a restart (X25, X11) | Its `hello` binds and gets `owed`. If its harness is already up, it reports that after `owed` for X11 | A new generation is claimed only with no close of it waiting or handed (12.4) | Stays `starting`; observed again at the agent's deadline |
| A message, an answer or a stop handed to that generation (X6, X7) | In `owed`; the sidecar's report settles it | **Settled from the agent's file** ([delivery.md](delivery.md) section 5.2, row 17), before the next generation is claimed. A file that cannot be read or is gone settles it too: `unknown` (a stop too) | Stays in progress |
| A message, an answer or a stop that waits | Handed at a `take` when it fits | A message keeps waiting for the agent's next generation; an answer or a stop is `moot` (row 9) | Stays `waiting` |
| A close that waits or was handed | In `owed`; the sidecar closes at once | **The daemon carries it out**, in two steps: a waiting close is committed `handed` first (row 18: the daemon's own hand, so the page says "in progress"); then it starts the sweep of the generation's marker under the close's action id (below) and writes `effect` on `Swept` (row 18a) | Stays as it is. Nothing is ended on a guess |
| Recovery (X10), `agent resume` (T17), a start again (X1, X12) | — | They act on a row `stopped`, or on a close accounted for; only `dead`, or the close's own outcome, writes those | Nothing: a `lost` agent is not recovered, resumed or started again |

The consumer asks for that sweep whenever the rows say it is owed and keeps no memory of
it: **the runtime runs one execution per action id** and answers a second request with
the one that runs or with the recorded outcome (sidecar.md 6.0, rule B). Passes leave the
close as it is. The consumer goes on
with the queue. On `Swept` it reads the agent's row again in the writing unit. Only if
that generation's close is still not accounted for does it write `closed` with the
reported outcome, and `effect` on every close delivery of that generation.
After a restart such a close starts its sweep again under the same action id. The
machine's action record keeps this one effect.

For the callers in this table, `not known` leaves the generation, tokens and deliveries as
they are. Only when the sidecar is certainly gone may the observation signal its
rechecked harness ([sidecar.md](sidecar.md) section 6.5). A new page machine settling
the previous manager's delivery follows [inputs.md](inputs.md) section 4.10. N2 must say how the user can reach
`dead` when a hung sidecar holds its lock, including a live child that never sends its
first `hello`. In N1 a silent child leaves the row `starting`. **A user's or teamlead's
close of a row `starting` waits as a delivery** (the user's decision 86, which
replaces decision 80: there is no refusal `agent_starting`, and the page does not disable
Close). Its row says it arrived; at the sidecar's `hello` it is handed and is first in
`owed`, and the sidecar closes at once and writes no prompt; nothing calls a start back. Silence alone neither
fails the launch nor permits a second claim. N2 lets this launch end so the row cannot
stay `starting` forever: the launch deadline, at which the consumer ends the child it
holds, and the user's sweep where it holds none ([sidecar.md](sidecar.md) sections 2.6
and 2.7). A close that waits on a sidecar that never connects is carried out when that
deadline fails the launch: the generation is then known dead and the close follows the
"dead" column above.

`alive` is not asked: it is the binding the consumer holds. `dead` and `not known` are
what the consumer observes on its machine while it handles one event: the observation and
the write that follows it are one handling, and a `hello` cannot come between them, since
the same consumer applies it. With `not known` it observes again when it is told to look
again: whatever answered `not known` owes that event ([sidecar.md](sidecar.md) 2.6), and
the consumer keeps no timer for it.

The three states of an action are in that agent's file (section 3). A connected sidecar
answers from them when the request is given again. The daemon reads the file itself
only for a generation known dead; while it is not known dead nothing is read from the file,
since a sidecar that is still there may yet write. A readable file can yield the record or
show that this id was never received. An unreadable file or missing directory is no
evidence about the action: its delivery ends `unknown` (a stop too, decision 121), by row 17, and
the agent may be started again. It never holds the agent. The user's sweep names its list of
processes. For it and for the sweep of a dead generation's marker, the machine's daemon
keeps the record in a file beside the agents' directories (N2 names it), in the same
three states.

### 12.3 What a notice may change, and what it must match

Every notice first passes [permissions.md](permissions.md) section 7.1: the connection that
sent `hello` for that agent and generation, the generation the present one, its close not
yet accounted for. **The connection must be the one bound now**: a
later `hello` for the same agent and generation takes the binding, and a notice that came
on the connection before it is dropped.
**Notices are applied by the daemon's one consumer alone, in the order they arrived on the
bound connection, each in one unit** (12.1 item 4); a unit of another stream that a notice also
settles (a manager's delivery in P) follows it, and applying a notice twice changes
nothing. If any required unit fails, the consumer ends this binding before applying another
notice from it. On reconnect `hello` and `owed` recover what was handed and the
sidecar reports the outcomes again. Then, per kind:

| # | Notice | May change | Must match, besides 7.1 | Never |
|---|---|---|---|---|
| S1 | `hello` | The binding. `session`, `runs_model`, `runs_version`, each only when it states one. X19 reconciles the reported `pending` set. **A waiting close of this generation becomes `handed` in this unit.** A row `starting` stays so and gets `owed`, close first. Every running row (`idle`, `working`, `blocked`, `waiting_quota`, `lost`) takes the reported state and turn as S2 allows; from N2, a `hello` that says the quota is used up, for a `quota` notice already applied, leaves or makes the row `waiting_quota` and posts nothing ([sidecar.md](sidecar.md) section 8.2) | The protocol's version | Moves a row `stopped`: a generation known dead is left only by a new one. Such a `hello` is refused and logged |
| S2 | First `state` reporting the harness up after `owed`, with session, model and version | X11 settles the launch and records what the harness reports | Still `starting` in that generation, no close of it waiting or handed | Completes a launch whose close arrived |
| S2 | `state` `idle` / `working` / `blocked`, with its turn | `state`, `state_since`, `turn` | The row is `idle`, `working`, `blocked`, `waiting_quota` or `lost`. The notice's turn is not below the row's. With the row's own turn: `working` or `blocked` only while the row does not say that turn has ended (it is not `idle`) | Completes a launch (a row `starting` is X11's alone); revives a row `stopped` |
| S2 | `state` `stopped`: the harness died and the sidecar knows | `state` to `stopped` | The row is `idle`, `working`, `blocked`, `waiting_quota` or `lost`, with no close arrived for the generation. With one, the close follows 12.2's sweep and records its outcome on `Swept`. A row `starting`: X11 fails the launch | |
| S2 | `quota` | `state` to `waiting_quota`, `quota_until`; the `machine_harness` quota columns; one message (X9), when the row enters `waiting_quota` | The row is `idle`, `working` or `blocked`. On a row already `waiting_quota`: `quota_until` and the harness columns are taken from the later notice and nothing is posted | |
| S2, S8 | `compacted`, `notice`, `head` | Nothing of `agent` | | |
| S3, S4 | `pending` | Nothing of `agent`: `approval`, by X19 ([inputs.md](inputs.md) section 2.3) | | |
| S5 | `take` | Nothing of `agent`. At most one delivery of this agent: `waiting` to `handed` (12.1 item 3; X8) | The delivery fits what the `take` says | Hands a second message while one is `handed` or `taken`; hands anything from `agent.state` |
| S5 | `outcome` of an action (for a prompt its echo) | The delivery of that action (X7), by [delivery.md](delivery.md) section 5.1. The row: `turn` and `working`, only when a prompt's outcome names a turn above the row's | The delivery is `handed` to this agent and generation. For a delivery that is `unknown`: an answer's `outcome`, done, reported later makes it `effect` (row 25); **a prompt's echo leaves it `unknown`** | Moves a row whose turn is already that one or later; moves a delivery that has ended otherwise; **moves anything from `unknown` to `taken`** |
| S5 | `used` | The message's delivery: `handed` to `effect` (row 21; nothing when its echo came first); `unknown` to `effect` (row 25) | The delivery is `handed`, or `unknown`, for this agent and generation | Anything of `agent` |
| S6 | `turn_ended` | `turn`, upward only. `state` to `idle`, only when that turn is not below the row's and the row is `working` or `blocked`. A message's `reply`, and nothing of its delivery; a stop taken for that turn to `effect`, `no_effect` or `unknown` (rows 21 to 23) | For a delivery (X7): the action it names, with the agent and generation | Changes the row for a turn below the row's. Its evidence is still passed on, and settles only what names it |
| S7 | `closed` | `state` to `closed`, `closed_generation` with `close_outcome`, the tokens' end; every close delivery of that generation to `effect`, and what waits for the agent by row 9 (the agent is closed); all in one unit on the agent's own side. With no close row for that generation, who closed is workriver | Recorded once per generation: it is skipped only when `closed_generation` is this generation and `close_outcome` is set | Is taken as recorded because an earlier generation's outcome is in the row |

- When its harness dies, the sidecar reports an outcome for everything it was given and
  has not finished, before `state stopped`: a message or an answer it had not written is
  "not written (harness gone)"; one written and not confirmed is in doubt; a stop follows
  the evidence for its turn. With a close given it reports the close's outcome. It
  releases its lock and exits; N2 sets the bound. What these give is
  [delivery.md](delivery.md) section 5.1.
- On S5 a stop not written because the sidecar read a close is `moot`. A `done` interrupt
  is reported from the record; its delivery stays `handed` until the turn's end, and no
  second interrupt is written.
- After reporting a turn's end the sidecar reports later activity under a higher turn,
  including an approval arriving after Claude's result. N2 specifies this for real
  harnesses and allows `turn_ended.how` to be unknown. N1 uses the stand-in. A message
  whose turn's end was missed over a daemon restart stays `effect` without
  its `reply`, until the missed notice is replayed by `events {after}`; nothing is
  inferred from a `hello`.
- N2 must confirm S7's treatment of a close by hand when no close had arrived.
- A turn only goes up within a generation; a new generation starts at 0.
- The rows above make a repeated or late notice harmless across turns and generations. A
  repeat **within** one turn (`blocked` after the request was settled, `quota` after the
  agent went on) is told only by its position in the sidecar's event log. N2 adds that
  position to every notice and to this table as one more thing to match
  (section 2, "To settle in N2"); it replaces no row here.

### 12.4 One generation at a time, and the closes

- **A new generation is claimed only when the present one is known dead with no close of it
  owed, or closed with its close accounted for, its file was read to its end if it is known
  dead, and the keeper's rows have nothing of it unsettled: no delivery in progress handed
  to it, and no close of it `waiting` or `handed`.** Read to its end: the agent's `agent_unread`
  row, if any, is `read` ([data.md](data.md) 6.3; [delivery.md](delivery.md) 5.2). One
  function records a generation's death, and it writes that row in the same unit, on every
  path (an observation from any state, `starting` with no close included; a launch that
  failed; the sidecar's own `stopped`; a claim that never ran), once per generation; the
  pass's read of the file marks it read; its notices (a close
  the sidecar did by itself among them) are applied before any claim, also when one of them
  waits for a stream. Known dead: the row is `stopped`, or it is `starting` and liveness answers
  `dead` for its spawn. Accounted for: `closed_generation` is the present generation and
  `close_outcome` is set. Every claim checks it in the claiming unit, reading the keeper's
  delivery rows (P for a manager): X1, X10, X12, T17, and a launch that replaces a spawn
  known dead. This is section 3's "a new generation starts only after the old one is known
  dead", said for each claimer.
- So **nothing is ever in progress for a generation the row has left**: what was handed
  to it was settled first ([delivery.md](delivery.md) row 17), by the pass (12.1) and not by
  the order of events in one pass. A close that is not accounted for and a spawn that is
  owed are always the present generation's: "a close of this generation `waiting` or
  `handed` on the keeper's side and `close_outcome` not this generation's", "`starting` with
  no spawn made". What waits for the agent is not a generation's: it waits on.
- **Claiming** sets `turn` to 0, empties `ended_turn`, `runs_model`, `runs_version` and
  `start_error` (they are what that generation's harness said), ends the earlier
  generation's tokens, and keeps `session`, which the launch resumes. The record of the last
  close (`closed_generation`, `close_outcome`) stays in the row until the next close is
  accounted for; it is that generation's and says nothing of the new one.
- **There is no fence** (the manager's decision from the base rules, 2026-12-03;
  [README.md](README.md) 3.4). "A close of (agent, generation) arrived and was not withdrawn"
  is the keeper's close rows of it in `waiting`, `handed` or `effect`. **"Closed by", and "may
  be started again", go by those rows, not by `state`.** Wherever a rule asks who closed an
  agent (W13, X1, X10, X12, X25), the answer is the close that arrived for its present
  generation (the user's first, else the first; one read over all of them), its sender and its `closed_try`, whatever
  `state` says meanwhile: a row still running, or `stopped`, with such a close is closed by
  that closer. The sidecar's own `closed` with no close row is workriver's. `agents` gives
  `work` three facts of a teamlead: its state; whether a close has arrived for its present
  generation, by whom and at which try; whether that close is accounted for.
- **While a close is not accounted for, or the row is `lost`, nothing starts that agent and no start
  request is used up.** X1 leaves `team.tried` where it is and runs again when the close is
  accounted for or the agent is known dead; the page shows the close "in progress", or the
  agent `lost`. (A request that may not start the team at all is taken up at once:
  [README.md](README.md) section 5.2.)
- **The user's close counts over another.** When a close by workriver or by an agent has
  arrived for a generation and is not yet accounted for, and the user's close of that
  generation arrives, it gets its own row, with the counter as it stands then; who closed is
  read as the user's from then. The close is carried out once. A close by workriver or an
  agent after the user's changes nothing of who closed.
- **What follows from a close is read from the rows.** X12 asks, each time, whether a close
  of the user's of the project's manager stands in P (`waiting`, `handed` or `effect`) with
  `closed_try` not below `project.start_try`; nothing is remembered at a close's arrival, so a
  close taken back leaves nothing behind.
- Every close delivery of a generation takes effect from the row's outcome for that
  generation, whichever action carried the close out.
- **A process of a generation the row has left** cannot come from these rules; a crash can
  still leave one. It is a leftover of section 5: its token is ended, its `hello` is
  refused, the marker scan lists it, and the user ends it. No reaction signals it.

### 12.5 When a prompt may be written

**The daemon does not decide it.** There is no accepting step that reads whether an agent
is idle. Two things decide, each in one place:

1. **At arrival, once, from the daemon's rows**: the message's recipient is on this side,
   no close has arrived for it, its team (if it has one) is not `stopped`, it may read the
   place. Otherwise the delivery is `moot` ([delivery.md](delivery.md) section 4.1).
   A message for an agent that is busy, starting, crashed or lost is simply `waiting`.
2. **At a `take`**: the sidecar says `free`, and the daemon hands the waiting message
   with the smallest numbers if no other message of that agent is `handed` or `taken`.
   `free` is the sidecar's own judgement: the harness is up, no turn runs, no request is
   open, no prompt it wrote is without its end, the quota is not known to be used up, and
   it has read no close ([sidecar.md](sidecar.md) section 4.4).

- **The sidecar holds no prompt.** It asks only when it can write, so what it is given it
  writes at once. If its situation changed between the `take` and the `ask` (the harness
  started a turn by itself), or the delivery reaches it only in a later `owed`, it writes
  the prompt all the same; under Codex it joins the running turn, is echoed there and is
  `effect` there. "Not written" is only for a harness that is not up or gone, and for a
  close read first. "Between turns" is the condition under which the sidecar asks, not a
  principle (decision 116, [delivery.md](delivery.md) section 8).
- **One attempt of a kind on an object at a time** ([delivery.md](delivery.md) B5). While a
  message is `handed` or `taken`, no other message of that agent is handed; while an
  answer to a request, a stop of a turn or a close of a generation is `handed`, no other
  of the same is. The daemon knows this from its own rows, and sends `more` when such an
  attempt ends while another waits. A stop, an answer and a close are handed past a
  message in progress.
- **A close and a message**: a close that arrives ends every waiting message of the agent
  in the same unit, so none is handed after it. One handed before it is the sidecar's:
  written before the close was read, the close ends its turn; not yet written, the
  sidecar reports "not written (closed)" and the delivery is `moot`, `agent_closed`
  ([delivery.md](delivery.md) row 16).
- **A sidecar never writes a prompt twice.** Given again in `owed`, a prompt it marked
  and has no confirmation for is not written again: while the confirmation can still come
  it waits; when it cannot it reports in doubt and the delivery is `unknown`. Whether a
  harness would deduplicate a repeat is not used.

### 12.6 What an operation leaves, and what its command answers

No operation on an agent is a call to the runtime. Each is a row, **and its
command answers at once from that row**: it never waits for a sidecar, for a turn's end, or
for anything asked earlier of that agent.

| Operation | The row, written in the command's or reaction's own unit | The command answers | Then |
|---|---|---|---|
| A teamlead's `agent stop` (T15) | A `delivery` of kind `stop` with `origin = local`, the target as named (agent, generation, turn), order number 200, its arrival number; its id is made there and is the action id. `waiting` when that turn runs; `moot` in the same unit for a generation the row has left, one known dead, one whose close has arrived, or a turn that is over | The delivery's id and the row as written | `more`. The sidecar takes it while that turn runs: `effect` on a turn's end that names it, else `moot` |
| A teamlead's `agent close` (T16) | A `delivery` of kind `close`, order number 100, with its intent's `start_try` (`closed_try`), and row 9 for what waits for that agent, in one unit. The row is all that says the close arrived: there is no fence. For a row `starting` too, where it waits for the binding or the launch's failure (decision 86). `moot` in that unit for a generation the row has left | The delivery's id and the row as written | `more`; a connected sidecar closes at once. The `closed` notice records the outcome and every close of that generation takes effect |
| workriver's own close (X2, X3, X12) | The same row, with `by` `workriver`. The outcome is `agent.close_outcome`, written with `closed_generation` when the close is accounted for. A manager's close by the page service's stop (X3) and a project's close are carried out the same way: on P's rows | — | The same |
| The user's stop or close | Its `agent_order` in P ([inputs.md](inputs.md) section 2.4): the page answers from it. On the agent's side it arrives (X5): the delivery row | The page shows "not delivered" until it is handed, then "in progress" | The same |
| "The agent is closed", however it came about (a close's arrival, its sidecar's own `closed`, the sweep's end) | One event: what waits for the agent ends by row 9, `moot` `agent_closed`, its sender told; a role's message goes back to its role | — | — |
| The user's sweep | Its `agent_order` and `order_receipt`. It names processes, not an agent, and is the machine's daemon's own | As above | 12.2 |

T15 and T16 are the arrival of a delivery written on its own side
([delivery.md](delivery.md) section 4.1). What the page shows is one of the five words
and nothing new ([inputs.md](inputs.md) section 1.2).

### 12.7 A restart, on either side

The daemon's memory (the queue, and the consumer's: which connection is bound, what was
the children it holds) is no record. The sidecar has no queue to rebuild: what it was given
is in its action record and in `owed`, and what waits is in the database.

| What stops, and when | What is left | How it goes on |
|---|---|---|
| The daemon, before a thing's unit commits | Nothing | The command was not answered; nothing was asked |
| The daemon, after a delivery is `waiting`, before `more` | The row | The sidecar connects again and takes |
| The daemon, after `handed` commits, before `ask` is written | The row, `handed` | `owed` carries it at the next binding; the sidecar acts then, once |
| The daemon, after `ask` | The row; the sidecar's action record | `owed` carries it again; the sidecar answers from its record: one effect |
| The daemon, with notices in its queue, or sent while it was down | The sidecar's event log | `hello` carries the state, the turn and the pending set; each handed delivery's outcome comes again with `owed`; a turn's end missed is replayed (`events {after}`, N2, with the position the daemon keeps of what it applied). A notice applied twice changes nothing (12.3) |
| The daemon, between the tokens' unit and the child's start, or before it records the first harness-up report | The row `starting` | No child of this daemon: 12.2's row for a launch |
| The daemon, the sidecars living on | Rows `idle`, `working`, `blocked`, `waiting_quota` | The consumer observes each at start; a sidecar's `hello` says what is so. A row with no connection yet is `lost`, never `idle` or `working` by guess |
| The sidecar, the harness with it | The connection ends | The consumer observes: `dead` → `stopped`, and what was handed is settled from the agent's file ([delivery.md](delivery.md) section 5.2) before anything starts that agent again; `not known` → `lost`, deliveries stay as they are |
| The harness, while its sidecar lives | The action records, the connection and the lock | The sidecar reports all outstanding outcomes, then `state stopped` (12.3), releases its lock and exits |
| The sidecar alone | Its action record and event log | It does not come back: a dead sidecar is a dead generation ([sidecar.md](sidecar.md) section 1). As the row above |
| The sidecar, between reading a close and reporting `closed` | The close `handed`; the instance lock free | On `dead` the pass reads the close `handed` to a dead generation and starts the marker sweep under the close's action id, again after a restart. Its `Swept` event accounts for the close by 12.2 (row 18a), in one unit with the close's outcome |
| The consumer, by a panic while it handles an event | The rows; the sidecars and their connections; the children this daemon spawned | **A daemon restart without the process ending.** The panic is caught at the loop. The queue and the consumer's memory are dropped whole, the runtime hangs up all sidecar connections (including unbound ones), and a new consumer begins as at the daemon's start: it reads the rows, takes every `starting` generation as one to observe before any spawn, and each sidecar's `hello` binds anew and gets `owed`. The events that were in the queue are in the sidecars' logs. The runtime still reaps the children whose handles the consumer dropped. The new consumer learns of death by observing. `Needs:` the store lock remains usable and the runtime's shared state whole after the panic. Otherwise the daemon ends. A panic that comes again is a fault to show: the consumer begins again after a growing pause (N2 sets it). A panic while a report is applied counts, before the consumer is dropped, as a binding that ended on that report (`agent_stuck`, 12.1): the third in a row on it is passed over |
| The connection only | Both sides live | A later `hello` takes the binding (12.3); `owed`; the sidecar takes |

### 12.8 The runtime as `agents` sees it, and N1's stand-in

The interface is "publish frames, receive notices". No method waits for a sidecar and
none returns what a sidecar did. The consumer calls `publish` and `spawn` only after the unit
has returned successfully, outside its closure, which the store may run again. Every method
returns without waiting for another process (12.1 item 4). Its shape (names **[two-way]**):

```rust
pub trait Runtime: Send + Sync {
    /// Starts the sidecar child of a claimed launch. Returns when the child is started or
    /// could not be; what the sidecar does, and the child's exit, come as events. It uses
    /// the instance lock kept since that generation's `Before` sweep (sidecar.md 6.0, B3),
    /// and refuses a launch it keeps none for, and one past its deadline, read at the last
    /// step before the child (2.7). (N2.3)
    fn spawn(&self, launch: &Launch) -> Result<ChildId, Fail>;
    /// Ends the sidecar child this runtime holds for that generation, by its handle, and
    /// returns; the exit comes as `ChildExited`. It holds none: nothing. It also tells that
    /// launch off: the lock kept for it goes, it is `NotStarted` no more, and its `Before`
    /// still to come ends with nothing sent (2.7). (N2.2; N2.3)
    fn kill(&self, agent: &AgentId, generation: u32) -> Killed;
    /// Writes one frame to a connection and returns. `false`: that connection is gone.
    fn publish(&self, to: Conn, frame: FromDaemon) -> bool;
    fn hang_up(&self, conn: Conn);
    /// Includes connections that have yet to bind.
    fn hang_up_all(&self);
    /// What this machine shows of a generation with no connection: `Dead`, `NotKnown`, or
    /// `NotStarted` (its `Before` was asked and neither its spawn made nor its launch told
    /// off: nothing of it runs and it is not dead) (12.2; sidecar.md 2.2, 2.6). With
    /// `NotKnown` it has arranged the event that brings the next look (sidecar.md 2.6). May
    /// signal the recorded harness after its sidecar is gone (6.5): that one process, under
    /// the agent's lock, through the one send with its record as its tie.
    fn observe(&self, agent: &AgentId, generation: u32) -> Observed;
    /// What the file of a generation known dead shows of one action (sidecar.md 4.2).
    fn evidence(&self, agent: &AgentId, generation: u32, action: &str) -> Evidence;
    /// The notices of a generation known dead above `after`, from its file, a page at a
    /// time. `Err`: the file cannot be read.
    fn notices(&self, agent: &AgentId, generation: u32, after: u64, limit: usize) -> Result<Notices, String>;
    /// The second marker the adapter of `harness` names for `session` (sidecar.md 6.2): the
    /// adapters' table the runtime is made with. (N2.3)
    fn second_marker(&self, harness: &str, session: &str) -> Option<(String, String)>;
    /// One read of this machine's processes for the list (sidecar.md 6.3), with each
    /// instance directory's fence, the sidecar its lock's file names and the harness a dead
    /// sidecar left, read as one fact; `Agents::processes()` groups it by the rows read
    /// around it. `Err`: the boot or the table as a whole cannot be read. (N2.3)
    fn processes(&self, second: &[(String, String)]) -> Result<Seen, String>;
    /// What is left of the launch deadline of that generation, by the time kept with the
    /// launch in `machine.sqlite` (sidecar.md 2.7, 6.0 B8): zero once it has passed; none when
    /// no time is kept (only the launch's ask makes its record: it is read after the ask, and
    /// only read). The consumer arms its timer with it and reads it again when the timer
    /// fires; it keeps no time of its own, and arms none for a launch with no time. (N2.3)
    fn deadline(&self, agent: &AgentId, generation: u32) -> Result<Option<Duration>, String>;
    /// Starts a sweep on this machine, under `action` (`machine.sqlite` keeps it one effect:
    /// asked again, it is the same sweep, and one that runs starts nothing). It always ends
    /// in exactly one `Swept`, its failure included (sidecar.md 12.2; 6.0, B7).
    fn sweep(&self, action: &ActionId, target: &SweepTarget);
}

// The frames are the sidecar crate's protocol types, as they are on the wire (sidecar.md
// 3.3, 3.4): `Hello`, `ToDaemon` (every notice, `take` among them), `FromDaemon` (`owed`,
// `more`, `ask`, `events`, `refused`), and `Decoded` for a frame this daemon does not
// know. `agents` has no second set of them.

/// What goes into the daemon's one queue (12.1 item 4). The entry makes `Connected` and
/// `Frame` from an authenticated connection (`Agents::frame`), and `Disconnected`; the
/// runtime sends `ChildExited`, `Swept` and `Look`; the rest are the daemon's own.
/// `Changed` names no agent: the consumer's pass reads the rows.
pub enum Event {
    Connected { conn: Conn, agent: AgentId, generation: u32, hello: Box<Hello> },
    Frame { conn: Conn, frame: Decoded<ToDaemon> },
    Disconnected { conn: Conn },
    ChildExited { agent: AgentId, child: ChildId, generation: u32, error: Option<String> },
    Changed,
    /// The consumer's walk is not at its end: it goes on (no rows need have changed).
    WalkOn,
    /// Look at this agent again: the shell's timer after a step of the consumer's own
    /// that did not complete, or the runtime's word after `NotKnown`. (Built as
    /// `Deadline`; N2.2 gives it its second source.)
    Look { agent: AgentId },
    /// The launch timer of that generation ran out (sidecar.md 2.7). (N2.2)
    LaunchDue { agent: AgentId, generation: u32 },
    Swept(Swept),
    /// Things arrived outside the consumer (a command's stop or close): their bound
    /// sidecars are told `more`.
    More { agents: Vec<AgentId> },
}

pub enum SweepTarget {
    /// The entries the user named, as `Agents::processes()` gave them (sidecar.md 6.3).
    Processes(Vec<Entry>),
    Marker { agent: AgentId, generation: u32 },
    /// What was before the generation being started (sidecar.md 6.4, section 9), under the
    /// action `launch:<agent>/<generation>`; its end keeps the lock for the spawn. (N2.3)
    Before { agent: AgentId, generation: u32 },
}
/// `of`: the agent and generation the sweep was for (built as `close`); a user's sweep
/// names none and settles its order by the action id. `failed`: why it did not run to its
/// end; then `outcome` says nothing. (N2.2) `incomplete`: what it needed and could not
/// read, by name (sidecar.md 6.0, A4); each `unverifiable` process carries why.
/// `superseded`: a start happened since its right was read (6.0, B5), or its launch was told
/// off while it was put aside: nothing was sent, and it starts nothing. (N2.3)
pub struct Swept {
    of: Option<(AgentId, u32)>, action: ActionId,
    outcome: Vec<(Process, ProcessOutcome)>, incomplete: Vec<String>, superseded: bool,
    failed: Option<String>,
}

pub enum Observed { Dead, NotKnown, NotStarted }
pub enum Killed { NoChild, Signalled, NotNow(String) }
```

**The consumer's asks** (N2.3). An action it has asked and whose `Swept` has not come is
not asked again; one whose `Swept` said `failed` is asked again only after the pause
(`PASS_AGAIN`), and a pass that held one back is followed by another. A user's order
names the entries it ends; an order that names a generation's own entry, or the entry its
lock's file names as the sidecar, goes through the sequence for a generation that does
not answer (sidecar.md 6.4), never through a wait for the lock.

What a sidecar says is section 2's list, with `take`, `outcome {action, how}` and `used`: `how` is
done (for a prompt the turn its echo is in; for an answer that its exchange with the harness is complete, or the harness said its request is over; for a
stop that the interrupt was issued or that the turn had already ended), refused (the
harness refused it outright), not written (closed, the harness is gone, or the request
ended), or in doubt (written, and the evidence never came). **Fixed now**: these messages and what they mean.
**N2's**: the frames and the protocol's version; the event position on each notice and
`events {after}`; `read` and `request`, which are reads for the page that answer the
reader and write no row; the bounds named in 12.1; what each real harness can say.

**The tests' runtime puts the real sidecar core in each sidecar's place**, behind this
trait: the sidecar crate's rig over a real file, with the fake harness (its feature
`testing`). The stand-in N1 was first built with is gone; "the stand-in" below reads as
that rig. A real sidecar process over the real WebSocket is N2.2's
([sidecar.md](sidecar.md) 14.1.1).

**The tests drive both sides one step at a time.** Handling one event is a plain function
of the consumer, and the daemon's loop is a thread that takes from the queue and calls it;
the stand-in reads one frame, and gives back one notice or one `take`, when the test
says. **The test is the queue**: it holds what each source has pending (each connection's
frames in their order, the one `Changed` after a commit, a deadline, a child's exit),
chooses which goes in next, and has the consumer handle it. So it reaches every order the
real queue can produce, deterministically, and there is no second variant of the test that
drives tasks: there are none. It can interleave: a command's or reaction's unit; one event
handled; one frame read by the stand-in; one `take`; one write to its harness; a daemon restart or a
consumer's panic (the queue and the consumer dropped, a new consumer begun, the stand-ins
say `hello`); a stand-in's death. The invariants test checks after every step:

- nothing is written to a harness after its sidecar read a close of that generation, and no
  prompt while a turn runs or a request is open (on the stand-in's own log);
- every delivery handed has at most one effect, and exactly one outcome once both sides are
  quiet; **a delivery's state changes only by a row of [delivery.md](delivery.md) section
  4, checked against a model of that table after every step**;
- nothing is handed that does not fit the last `take`; no second message while one is
  `handed` or `taken`, and no second answer to a request, stop of a turn or close of a
  generation while one is `handed`; nothing that may have been written is handed again,
  to any generation: a delivery leaves `handed` for `waiting` only by row 14a, keeps
  `handed_to` and counts in `not_made`, and no sidecar is given one action id twice by
  `ask`;
- for one agent, what is handed follows the order number, then the arrival number, among
  what fitted at each `take`;
- the agent's row is what applying that sidecar's notices in their order by 12.3 gives, and
  is never `idle` or `working` except by a notice;
- a turn never goes down within a generation; at most one generation lives (12.4);
- a generation is spawned at most once, whatever the order of the first events for its
  agent; an agent made after the daemon's start is spawned by the next pass, named by
  nobody;
- a frame goes to its own agent's connection and to no other;
- with both sides quiet and the sidecar free nothing waits for that agent; nothing is in
  progress, or its sidecar is not connected;
- no generation is claimed while anything handed to the one before is unsettled;
- a store fault for one agent leaves the others handled ([code.md](code.md) section 2,
  rule 7);
- the inputs' rows commit in `ord` across agents, whatever any agent's state;
- no claim is made and no pending start is consumed while a close is not accounted for or
  the row is `lost`;
- across restarts a user's close of a manager holds until a newer `project.start_try`.
  That newer try is kept while the close is not accounted for and starts the manager once the close is
  accounted for, if the project is open and the page is serving. A failed launch stays
  stopped with its reason until a try above its `launch_try` is requested.

The shell around the consumer holds no per-agent state. Directed tests run its real
thread and queue. Two first events for one agent sent at once give one spawn. Store
watch notices coalesce while a change is queued, and a commit during the pass gives a
second pass. Fill one connection's share and check that another can still enqueue. Let
a timer fire and check that its deadline reaches the consumer. Inject a panic in a unit
and, separately, in `publish`: each time the loop begins again and the store still writes.

Directed tests cover each row of 12.7 and each row of [delivery.md](delivery.md) section
4. A close in the first `owed` starts no harness. A close that arrives while a message
waits leaves no prompt write. With no close, `hello`
leaves the row `starting`; `spawn` failing, or the child exiting or reporting `stopped`
before the harness is up, leaves the launch failed. A fault applying an outcome drops the
binding; after reconnect the delivery settles with one write in all. A reconnect before
confirmation leaves it in progress. A daemon stopped between `handed` and `ask` gives the
delivery in the next `owed`. Exercise `recorded` with the same missing action id in a readable file and an
unreadable directory: only the first establishes that the action was never received
(a message goes back to `waiting` and the next generation writes it, once in all); the second ends the delivery `unknown` and the agent is
started all the same. A dead generation's waiting close: `handed` is committed before the
sweep starts, and the daemon killed between the two starts the sweep again. A take-back
that is applied from another machine while its message waits: no `ask` carries it. A
late echo for an `unknown` message moves nothing, and a `used` after it gives `effect`.
