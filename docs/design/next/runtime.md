# next, revision 3.4: the agent runtime

The main document is [README.md](README.md). Each section says its status.

- **FIXED NOW** (N1 needs it): section 4.1 (tokens and principals), the brief's contents in
  section 7, section 9 (models and capability), section 11 (commands), section 12 (requests,
  the sidecar's queue, notices and restarts; with it the messages of section 2 that N1's
  interface needs), and the decisions marked **[one-way]** anywhere.
- **DIRECTION** (N2 for the sidecar and recovery, N3 for Claude): everything else. It is
  detailed and reviewed on its own before that segment starts. It says what revision 2 said
  where that is still right, and is not expanded here.
- **N2's detail is [sidecar.md](sidecar.md)**: the process, the frames and their bounds,
  the event position, the sidecar's file and action record, the Codex adapter, close and
  sweep, N2's slices and its one-way doors. Wherever this file says "N2 sets it", "N2
  says" or "to settle in N2", the answer is there; where a direction section here and
  that file differ, that file holds (its section 13 lists each difference).

Claude is hosted by **a Rust sidecar that speaks the local `claude`'s two-way JSON stream**.
"Measured" below means the N0 probe (real subscription, `claude` 2.1.329 / 330 / 332) and
its review.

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
| Daemon → sidecar, the subscription (fixed now, section 12.1) | `owed {requests}` after each `hello` and whenever the set is refreshed: all that is owed, close first · `ask {request}`: one more. A request is `{action, generation}` with `prompt {text}`, `stop {turn}`, `answer {request, option \| answer}` or `close` |
| Daemon → sidecar, reads (N2) | `read {…}` · `request {request}` · `events {after}` |
| Sidecar → daemon | `state` · `pending {added, settled}` · `turn_ended {turn, how, by_action?}` · `busy {action}` · `outcome {action, how}` (for a prompt, its echo) · `head` · `notice` · `quota {until?}` · `compacted` · `closed {outcome}` |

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
- A repeat of a `done` id gets that outcome. An id only `accepted` is written when its
  target allows it (section 12.5 for a prompt). An id
  `possibly_issued` is issued again only under the three conditions of
  [inputs.md](inputs.md) section 1.3; otherwise never.
- There is no message that asks which state an id is in: a request published again is
  answered from the record, and with no sidecar connected and the generation known dead the
  daemon reads that agent's file (section 12.2).
- For a prompt the sidecar checks its action record first. For an id only `accepted` it
  reports `busy` if it sees a running turn, an open request, or another prompt possibly
  issued and unended. The id stays `accepted`, and the sidecar keeps the prompt and writes
  it when it can (section 12.5).
- **A stop and a close are acted on when they are read**, whatever is under way; after a
  close nothing more is written to the harness (section 12.1).
- A turn's end names the turn, how it ended (finished, interrupted, or unknown after a
  sidecar restart), and the action that
  started it; a turn the harness began by itself names none.
- A notice is dropped unless it came on the connection bound to that agent and generation,
  that generation is the present one, and its close has yet to be accounted for
  ([permissions.md](permissions.md) section 7.1).
- Evidence is matched to a receipt by the action id it names, or by being the only action
  issued for that exact target ([inputs.md](inputs.md) section 1.4). A turn's end that says
  "interrupted" and names no action does not say which stop caused it.
- For a post to settle a delivery as `not_answered`, the sidecar must be able to state that
  it saw that turn's posts completely ([chat.md](chat.md) section 3.2).

What N2 and N3 must show for each real harness, since the rules have a branch for each
answer: whether a prompt is echoed with its action id; whether a prompt is deduplicated by
id; whether a restarted sidecar can learn how a request or a turn ended; whether a post can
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
- The sidecar's queue holds only what the daemon asked of its agent (section 12.1): at most
  one prompt, since messages wait in the main database ([chat.md](chat.md) section 3.2).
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
| The user, page | Issued at sign-in | The user | Cookie |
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

Decided now **[one-way]**: a receipt is read only when its `owner` is the side its input
names; an order row only from the channel's ordering machine; project data only from the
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
    readable or not.
  - **At a crash** the tree is gone. Only a marker ties a process then, and one whose
    marker cannot be read is not signalled.
  "Unverifiable" is what could not be checked again before a signal, and is not signalled.
- **A second marker where the harness gives one** (the user's decision 96): a variable of
  the harness's own that names the session (Codex: `CODEX_THREAD_ID`). A process counts
  as the agent's when it carries workriver's marker for this start or that variable
  equal to `agent.session` with no readable marker of ours for another start. An extra clue only, with its limits in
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
  minute, [sidecar.md](sidecar.md) section 5.5) or `waiting_quota`; **nor when a close is accepted for it, or its team is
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
user's decision 89). The agent leaves `waiting_quota` by itself when its harness says the
account may be used again: it is `idle` again and waiting messages are delivered by the
ordinary rule. The message whose turn hit the limit is not sent again
([sidecar.md](sidecar.md) section 8.2).

## 7. Recovery (direction, N2)

1. First the harness's own resume: a new generation that resumes `agent.session`.
2. If that fails, a new session whose first prompt is the mechanism guide and the output of
   `workriver brief`.

Before the new generation starts, what the dead one left running is ended: by its
marker, by the second marker where the harness gives one, and by the sessions of its
recorded command processes (the user's decisions 94, 96, 97). When it is up, the agent
is told by one system message in its place that it was restarted and that what it had
left running was ended where workriver could find it (decisions 90, 94). [sidecar.md](sidecar.md) section 9 has both.

- A manager and a teamlead are recovered by workriver. A worker is not: its teamlead sees it
  `stopped` and decides whether to resume it or replace it. For a different blind reviewer, the teamlead
  drops the task and makes a new blind review (§11).
- **Closed is not recovered.** An accepted close is a fence for that agent
  ([inputs.md](inputs.md) section 2.4): recovery leaves it alone. A close asked while the agent is starting is accepted and waits as a row (the user's decision 86): the sidecar finds it first in what is owed and closes at once; a start is not called back. **A manager or teamlead the user closed stays closed until the user starts it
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
  service sends each manager one message under X8 to note what is unfinished as `todo`.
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
- **A `result` is not quiet**: an approval may come after it, the harness may start a turn
  by itself, an empty result may come while input closes. The sidecar keeps reading, keeps
  several requests pending at once, and counts turns itself.
- **A stop is judged by the turn's end**, not by the interrupt's acknowledgement.
- **The classifier**: a single refusal is a notice with no request to answer; from the third
  in a row it is a request. Shown as measured; the samples were few and used a rule the
  probe controlled.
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
- Codex: `codex app-server --listen stdio://`. The full option mapping for its three request
  kinds is a contract test of N2.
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

## 12. `agents`: requests, the sidecar's queue, notices and restarts — FIXED NOW

N1's `agents` module is built to these rules, and N2 puts the sidecar under them. They add
to sections 2 to 7 and change none of the fixed parts: the tokens, the action record and its
three states, the tuple (agent, generation, turn). This section moves into "now" the part of
section 2's protocol that N1's interface needs (12.8); the rest of it stays N2's.

### 12.1 Who orders what: the sidecar's queue; in the daemon one dispatch, one queue, one consumer

The user's decision 83: «我的理解是这个队列是sidecar用的 sidecar读取然后安排agent 所以读取到关闭
能瞬间关闭»; «准确说是个订阅模型？sidecar订阅主进程 ，然后自己内部queue？». The queue of an
agent is its sidecar's. The sidecar subscribes to what the daemon has recorded as asked of
its agent, and orders and carries it out itself. The daemon records requests and applies
what the sidecar reports. **Nothing in the daemon is decided at one moment and carried out
at a later one**: no step of the daemon spans two units of work with a wait between them.

1. **A request is a row, and the daemon never calls a sidecar and waits for it.** What is
   asked of an agent is written in one unit, by the command or the reaction that asks, and
   that unit checks everything the daemon checks about it (the exact target, the
   generation, the fence, the team, what a reaction's row in
   [permissions.md](permissions.md) section 7.3 requires), once. Nothing in the daemon checks
   it again or decides later whether it is carried out: that is the sidecar's (item 3).

   | Asked of an agent | Its row, written in the asking unit | Owed while |
   |---|---|---|
   | A prompt | chat's delivery receipt, `accepted` (X8) | The receipt is in progress |
   | A stop of a turn | The `order_receipt`, `accepted` (X5, T15) | The receipt is in progress |
   | An answer to a request | The `approval_receipt`, `accepted` (X5) | The receipt is in progress |
   | A close | The fence in the agent's row, and the `order_receipt` of whoever asked (12.6) | The fence is the present generation's and `close_outcome` is empty |
   | A launch | The agent's row `starting` for a generation: the claim (12.4) | The row is `starting`. This one is the daemon's own to carry out (item 5) |

   The machine's daemon carries out a user-ordered sweep on the named processes (12.2).
2. **The sidecar's connection is its subscription.** After `hello` binds a connection
   (12.3, S1) the daemon sends `owed`: every request owed for that agent and generation,
   read from the rows then. After that it sends `ask`, one request, when a request's row is
   committed. Both are read from the rows by the dispatch (item 4), which sends them to
   that agent's sidecar alone; neither carries anything that is not in a row. Sending does not
   wait: the daemon writes to the connection and goes on, and a connection that cannot take
   the write is dropped (it is then a lost connection, 12.2). A request published twice has
   one effect, by its action id. A publication that was lost is made good by the next
   `owed`. The dispatch can send a fresh `owed` at any time and sends one when the daemon ends
   a request as `input_lost`, even on a connection that stayed up. Each `owed` replaces the
   whole set: the sidecar drops any unwritten request it holds that is absent. Whenever a
   close is owed the dispatch publishes it first. The sidecar acts on a close in `owed` before
   any other request in that set.
3. **The sidecar holds the one queue of its agent, and it alone orders and carries out.**
   - It consults its action record first, for every request (section 2). A repeated request
     whose confirmation this sidecar is still waiting for gets no new write or outcome.
   - **A prompt** is written when no turn runs, no request is open and no other prompt is
     possibly issued and unended. Otherwise the sidecar reports `busy`, keeps the prompt,
     and writes it when that holds (12.5). Chat allows one delivery in progress per agent,
     so it keeps at most one.
   - **A stop and a close wait behind nothing.** They take effect when they are read, also
     in the middle of a turn and while a prompt is being written. A stop interrupts the turn
     it names if that turn runs, and is `already_ended` otherwise. A close ends the turn,
     the harness and the group (section 5).
   - **After it has read a close of its generation the sidecar writes nothing more to the
     harness.** An unwritten request it holds or reads later gets "not written (closed)".
     For an already written request it reports the recorded outcome or, when confirmation
     can no longer come, settles it by 12.3 and 12.5 before reporting `closed`. A sidecar
     that reads a close before it started its harness starts none.
   - An answer is written if its request is open, and is "not written" if the request has
     ended.
   - **Every request gets exactly one outcome, as a notice** (12.3): done, with what the
     harness confirmed; not written, with why; or in doubt (possibly issued, and not issued
     again under [inputs.md](inputs.md) section 1.3). `busy` is not an outcome. A close's
     outcome is the `closed` notice, after the other unfinished requests' outcomes.

   So "a close accepted" and "a prompt written" are ordered in one place, by the one
   process that writes to the harness: a prompt the sidecar reads before the close may be
   written, and the close then ends its turn; nothing is written after the close is read.
   The same holds for a team's stop: X2 writes the fence of each of its agents, and each
   close reaches its sidecar.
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
   - "Rows changed" comes from the store's change notice after any commit touching a table read by
     an `agents` reaction in [code.md](code.md) section 2, including waiting messages,
     chat order rows and changes from applied packets. The watch may include more tables.
     The event names no agent. At most one waits. Taking it clears its mark before the pass reads, so a
     commit during the pass can queue the next one. A pass that changes nothing commits
     nothing. If its first read fails, it queues one "rows changed" after a pause under
     the same mark.
   - **The queue is bounded per connection**: a connection has at most a fixed number of
     notices in the queue (N2 sets it), and its reader waits beyond that. A sidecar that
     reports faster than the consumer handles slows its own connection; no other agent's
     notice waits behind more than that number of its. The daemon's own events are few by
     construction: one "rows changed", one deadline per agent, one exit per child.

   **The pass.** On "rows changed", and once at the daemon's start, the consumer reads this
   machine's agents whose close is not accounted for and every agent of this machine with
   a receipt in progress, even after its close was accounted for. For each, **in that agent's own
   unit** ([code.md](code.md) section 2, rule 7), it does whatever `agents` owes: the spawn
   of a claim (item 5); the dispatch (below); the close owed with no sidecar, the recovery
   and the other rows of `agents` in code.md section 2's table. For X8 the consumer
   walks waiting inputs in `ord`, one accepting unit each. In one pass it examines at
   most one page of waiting inputs ([chat.md](chat.md) section 4, `waiting`'s `limit`).
   If more remain, it gives the queue a turn before continuing the walk in order.
   Inputs passed over as ineligible remain waiting for a change that makes them eligible.
   This bounds the number examined, not the cost of finding one: with late message
   bodies, draining 1,000 took about 17.4 million SQLite VM steps ([perf.md](perf.md)
   section 6). Notices and closes for every agent wait behind that pass.

   **The way out has no queue in the daemon.** What is asked is rows (item 1). The
   dispatch is the consumer's own step and holds no state: for one agent it reads, in a
   unit, what is owed of the present generation, and after the unit returns writes it to
   **that agent's bound connection and to no other**. It runs when S1 binds a connection
   (`owed`) and in the pass for each bound agent (`ask` for each owed request not yet
   published on this binding; a fresh `owed` when one it published is owed no more without
   an outcome). **Nothing is sent to every sidecar for each to discard**: a blind worker's
   sidecar, and later a sandbox agent's, must not receive another agent's content, so what
   an agent's sidecar receives is selected from the rows by the agent, in the daemon.

   **The dispatch keeps no list of which agent a request goes to** (the user asked, and
   agreed with this answer). Two things answer "where does it go":
   - *Which agent a request is for* is on the request's own row: a message's recipient, an
     order's agent, the agent's row for a close or a claim. The dispatch reads "what is
     owed to agent X" from rows.
   - *Which connection agent X's sidecar is on* is a map in the consumer's memory. Only the
     consumer writes it, when it handles a `hello` or a connection's end, both events of
     the one queue. It holds no worker and causes no action by itself. If it is wrong or
     empty (a dead connection, a restart) a send fails and nothing else happens: the
     sidecar's next `hello` binds again and all that is owed is sent again from the rows.
     Two connections for one agent at once: the later `hello` takes the binding, the
     earlier connection is ended and nothing more is sent on it. Tokens are per
     generation, so a connection of another generation never binds.

   The sketch draws the dispatch as its own box, and it is its own function; it is not a
   second task. A separate part fed by the same change notices would be as correct (it
   reads rows and sending twice is harmless), but it would need the bindings, which are
   the consumer's, under a lock, and its sends would no longer be ordered with the
   outcomes the consumer applies. As the consumer's step, the order is:
   - On a binding, `owed` is the first thing written; no `ask` goes before it.
   - **A close goes first whenever both are owed**: each publication is one read of the
     rows, and a close found by that read is written before anything else of it. A prompt
     published by an earlier read is the sidecar's to preempt (item 3).
   - **A request is not published after its outcome was applied**: the consumer applied
     the outcome, so the row is owed no more at its next read. A receipt ended by another
     unit between the read and the write (an input that is gone) can be published once
     more; the fresh `owed` its commit brings withdraws it, and its effect is still one,
     by the action id.
   - A request is published after the events that were in the queue before its "rows
     changed". Item 22 of [perf.md](perf.md) measures commit to publication for a close while
     notices arrive. Should it matter, the dispatch can move out of the consumer, sharing
     the bindings; nothing stored changes.

   **What orders events across agents is the queue**: the order in which their sources
   put them in. A connection's notices keep their order; two connections' notices have no
   order but the queue's, and no rule reads one. The one order across agents that the
   rules do state, acceptance in `ord` ([chat.md](chat.md) section 3), follows: only the
   consumer runs the pass, so two walks never overlap, each acceptance reads in its own
   unit whether its input is still to be accepted, and the acceptances commit in the one
   walk's order. No second walk holds an older list.

   **The consumer's memory** is its own and no record (12.7): per agent, the bound
   connection and the action ids published on it; the child it holds for the row's
   generation or a spawn under way; a child's exit not yet settled (item 5); a marker
   sweep under way for a close (generation and action id); its deadline; and the generations
   it found `starting` when it began (it observes those before any spawn, 12.2). A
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
     connection's end, on its child's exit, at its deadline and when a close owed is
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
   handled. **A consumer that panics** is 12.7's row: the same path as a daemon restart.

   An agent's row has two kinds of columns:

   | Columns | Written by | How |
   |---|---|---|
   | **What is asked.** The claim: `generation`, `state = starting`, the manager's `launch_try`, and what claiming resets (12.4). The fence: `closed_by`, `closed_generation`, `closed_try`, `close_outcome` emptied | The command or reaction that asks (X1, X10, X12, T6a, T14, T17; a close of 12.6). The consumer also claims when it observes a `starting` generation dead with no close owed (12.2), and sets the fence on S7 if no close was accepted | One unit, under 12.4's conditions read in that unit |
   | **What is so.** Every other value of `state`; `state_since`, `turn`, `session`, `runs_model`, `runs_version`, `start_error`, `quota_until`, `close_outcome` set, and the tokens' end at a close | The consumer alone | One unit per notice or observation, by 12.3 and 12.2 |

   **No command and no reaction writes what is so**, and none reads it to carry something
   out later. A reaction that goes over many agents (X2, X8, X14) writes each agent's
   request in that agent's own unit; publication follows from the commit. `work`, `inputs`
   and chat ask for something about an agent by writing their own row (a receipt) or, for a
   claim and a fence, through `agents`' function in their unit; they never write what is
   so. There is no speculative mark: a row becomes `working` only when its sidecar says so.
   `Needs:` the row a unit read cannot change before that unit commits. Under SQLite writes
   are serial. A database that several daemons write gives it by reading the row for update,
   or by a serializable unit that is run again ([code.md](code.md) section 4.5).
5. **The spawn is the daemon's own, since there is no sidecar yet.** The claim is the row
   `starting`. The consumer, in its pass, in one unit: the row is `starting` for that
   generation, no fence is on it, its team (if any) is not `stopped`, and the consumer
   has spawned none for that generation in its life (item 4). It issues the generation's tokens,
   then starts the sidecar child and keeps its handle. One consumer reads its own memory, so a generation is
   spawned once whatever the order of events. The first `hello` binds and gets `owed`; the row
   stays `starting`, including when fenced. Before the harness starts, `hello` reports
   `starting` and omits the session, model and version. Only after reading `owed` does the
   sidecar start its harness. A close in it (including X2's fence for a stopped team)
   goes first: it starts no harness and S7 accounts for the close. Otherwise X11 completes
   on the first report that the harness is up, with its session, model and version. A
   `spawn` error, `state stopped` or the present child's exit before that report fails the
   launch with `start_error` (X11); an owed close is still accounted for under 12.2.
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
there is nothing to bound in a row of reactions; each sidecar works its own queue. In the
daemon an agent's event waits only behind the short handlings before it in the one queue
(item 4). What N2 still bounds: the connection's write buffer, a connection's share of the
queue, and how long a silent connection counts as bound.

**Nothing is in doubt in the daemon.** A request with no outcome is owed, and what is owed
is published again at the next `hello`; the sidecar answers from its action record. The
daemon keeps no deadline for a request and asks nothing again by a timer. With no sidecar
connected the request waits as its row, the page shows "in progress", and a close is then
not immediate: 12.2 decides what is known.

**What a second backend must give** is item 4's `Needs:`, and chat's for `accept`
([chat.md](chat.md) section 4). **Several daemons later** (one shared database, one daemon
per machine): a sidecar connects to its machine's daemon alone, so each daemon has its own
queue and its one consumer, for the agents whose row names its machine; the dispatch and
the spawn of item 5 are that consumer's. There is one consumer per daemon, never one for
the database. Any daemon may write a request's row; what must then be true is that the daemon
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
| A row `starting` with no child of this daemon for that generation: after a restart (X25, X11) | Its `hello` binds and gets `owed`. If its harness is already up, it reports that after `owed` for X11 | A new generation is claimed only with no close owed (12.4) | Stays `starting`; observed again at the agent's deadline |
| A delivery, an approval answer or a stop that is owed (X6, X7) | Published with `owed`; the sidecar's outcome settles it by the "alive" branch of [inputs.md](inputs.md) section 1.4, under 12.5 for a prompt | Its "gone" branch, from the agent's file | The receipt stays in progress |
| A close that is owed | Published; the sidecar closes at once | Starts the sweep of the generation's marker under the close's action id (below) | Stays owed; its receipt, if it has one, stays in progress |
| Recovery (X10), `agent resume` (T17), a start again (X1, X12) | — | They act on a row `stopped`, or on a close accounted for; only `dead`, or the close's own outcome, writes those | Nothing: a `lost` agent is not recovered, resumed or started again |

When the consumer starts that sweep it keeps "sweep under way" for the generation and
action id. Passes leave the close owed and start no second sweep. The consumer goes on
with the queue. On `Swept` it reads the agent's row again in the writing unit. Only if
that generation still owes that close does it write `closed` with the reported outcome.
After a restart an owed close starts its sweep again under the same action id. The
machine's action record keeps this one effect.

For the callers in this table, `not known` leaves the generation, tokens and receipts as
they are. Only when the sidecar is certainly gone may the observation signal its
rechecked harness ([sidecar.md](sidecar.md) section 6.5). A new page machine settling
the previous manager's delivery follows [inputs.md](inputs.md) section 4.10. N2 must say how the user can reach
`dead` when a hung sidecar holds its lock, including a live child that never sends its
first `hello`. In N1 a silent child leaves the row `starting`. **A user's or teamlead's
close of a row `starting` is accepted and waits as a row** (the user's decision 86, which
replaces decision 80: there is no refusal `agent_starting`, and the page does not disable
Close). It is the fence; at the sidecar's `hello` it is first in `owed`, and the sidecar
closes at once and writes no prompt; nothing calls a start back. Silence alone neither
fails the launch nor permits a second claim. N2 lets this launch end so the row cannot
stay `starting` forever: the launch deadline, at which the consumer ends the child it
holds, and the user's sweep where it holds none ([sidecar.md](sidecar.md) sections 2.6
and 2.7). A close that waits on a sidecar that never connects is settled when that
deadline fails the launch: the generation is then known dead and the close follows the
"dead" column above.

`alive` is not asked: it is the binding the consumer holds. `dead` and `not known` are
what the consumer observes on its machine while it handles one event: the observation and
the write that follows it are one handling, and a `hello` cannot come between them, since
the same consumer applies it. With `not known` it observes again at a deadline it keeps
for that agent (N2 sets it).

The three states of an action are in that agent's file (section 3). A connected sidecar
answers from them when the request is published again. The daemon reads the file itself
only for a generation known dead; while it is not known dead nothing is read from the file,
since a sidecar that is still there may yet write. A readable file can yield the record or
show that this id was never received. An unreadable file or missing directory decides
nothing about the action. Its receipt stays in progress. The user's sweep names its list of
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
notice from it. On reconnect `hello` and `owed` recover the outstanding requests and the
sidecar reports their outcomes again. Then, per kind:

| # | Notice | May change | Must match, besides 7.1 | Never |
|---|---|---|---|---|
| S1 | `hello` | The binding. `session`, `runs_model`, `runs_version`, each only when it states one. X19 reconciles the reported `pending` set. A row `starting` stays so and gets `owed`, close first. Every running row (`idle`, `working`, `blocked`, `waiting_quota`, `lost`) takes the reported state and turn as S2 allows; from N2, a `hello` that says the quota is used up, for a `quota` notice already applied, leaves or makes the row `waiting_quota` and posts nothing ([sidecar.md](sidecar.md) section 8.2) | The protocol's version | Moves a row `stopped`: a generation known dead is left only by a new one. Such a `hello` is refused and logged |
| S2 | First `state` reporting the harness up after `owed`, with session, model and version | X11 settles the launch and records what the harness reports | Still `starting` in that generation, no close owed | Completes a fenced launch |
| S2 | `state` `idle` / `working` / `blocked`, with its turn | `state`, `state_since`, `turn` | The row is `idle`, `working`, `blocked`, `waiting_quota` or `lost`. The notice's turn is not below the row's. With the row's own turn: `working` or `blocked` only while the row does not say that turn has ended (it is not `idle`) | Completes a launch (a row `starting` is X11's alone); revives a row `stopped` |
| S2 | `state` `stopped`: the harness died and the sidecar knows | `state` to `stopped` | The row is `idle`, `working`, `blocked`, `waiting_quota` or `lost`, with no close accepted for the generation. With one accepted, the close follows 12.2's sweep and records its outcome on `Swept`. A row `starting`: X11 fails the launch | |
| S2 | `quota` | `state` to `waiting_quota`, `quota_until`; the `machine_harness` quota columns; one message (X9), when the row enters `waiting_quota` | The row is `idle`, `working` or `blocked`. On a row already `waiting_quota`: `quota_until` and the harness columns are taken from the later notice and nothing is posted | |
| S2, S8 | `compacted`, `notice`, `head` | Nothing of `agent` | | |
| S3, S4 | `pending` | Nothing of `agent`: `approval`, by X19 ([inputs.md](inputs.md) section 2.3) | | |
| S5 | `busy` | Nothing | | Ends or retries a delivery: the sidecar keeps it |
| S5 | `outcome` of an action (for a prompt its echo) | The receipt of that action (X7), by [inputs.md](inputs.md) section 1.4: done; not written; in doubt. The row: `turn` and `working`, only when a prompt's outcome names a turn above the row's | The receipt names this agent and generation | Moves a row whose turn is already that one or later |
| S6 | `turn_ended` | `turn`, upward only. `state` to `idle`, only when that turn is not below the row's and the row is `working` or `blocked` | For a receipt (X7, X8): the action it names, with the agent and generation | Changes the row for a turn below the row's. Its evidence is still passed on, and settles only what names it |
| S7 | `closed` | `state` to `closed`, `close_outcome`, the tokens' end. With no close accepted for that generation also `closed_by` (`workriver`), `closed_generation`, `closed_try` | Recorded once per generation: it is skipped only when `closed_generation` is this generation and `close_outcome` is set | Is taken as recorded because an earlier generation's outcome is in the row |

- When its harness dies, the sidecar reports an outcome for every unfinished request before
  `state stopped`. Held prompts and answers are not written (harness gone); a prompt
  possibly issued without confirmation is in doubt (`agent_gone`), an answer to a vanished
  request follows inputs 1.4, and a stop follows the evidence for its turn. With a close
  owed it reports the close outcome. It releases its lock and exits; N2 sets the bound.
- On S5 a stop not written because the sidecar read a close is `confirmed`, `already_ended`.
  A `done` interrupt is reported from the record; its receipt waits for the turn's end
  under inputs 1.4 and no second interrupt is written.
- After reporting a turn's end the sidecar reports later activity under a higher turn,
  including an approval arriving after Claude's result. N2 specifies this for real
  harnesses and allows `turn_ended.how` to be unknown after a sidecar restart. N1 uses the
  stand-in. Under S1 a `handed` delivery whose turn end was missed over a daemon restart
  stays `handed`. Whether N1 should infer `ended` from `hello` is open.
  In N2, a turn's end missed while disconnected is replayed by `events {after}`
  to settle a delivery already handed to the harness.
- N2 must confirm S7's treatment of a close by hand when no close was accepted.
- A turn only goes up within a generation; a new generation starts at 0.
- The rows above make a repeated or late notice harmless across turns and generations. A
  repeat **within** one turn (`blocked` after the request was settled, `quota` after the
  agent went on) is told only by its position in the sidecar's event log. N2 adds that
  position to every notice and to this table as one more thing to match
  (section 2, "To settle in N2"); it replaces no row here.

### 12.4 One generation at a time, and the fence

- **A new generation is claimed only when the present one is known dead with no close of it
  owed, or closed with its close accounted for.** Known dead: the row is `stopped`, or it
  is `starting` and liveness answers `dead` for its spawn. Accounted for: `closed_generation` is the present
  generation and `close_outcome` is set. Every claim checks it in the claiming unit: X1,
  X10, X12, T17, and a launch that replaces a spawn known dead. This is section 3's "a new
  generation starts only after the old one is known dead", said for each claimer.
- So **nothing is ever owed for a generation the row has left**. A close that is owed and a
  spawn that is owed are always the present generation's, and are found in the row: "a
  close accepted for this generation with no outcome", "`starting` with no spawn made".
  `agents` finds both; no other table holds them.
- **Claiming** sets `turn` to 0, empties `runs_model`, `runs_version` and `start_error`
  (they are what that generation's harness said), ends the earlier generation's tokens, and
  keeps `session`, which the launch resumes. The record of the last close stays in the row
  until the next close replaces it; it is that generation's and says nothing of the new one.
- **"Closed by", and "may be started again", go by the fence, not by `state`.** Wherever a
  rule asks who closed an agent (W13, X1, X10, X12), the answer is the close accepted for
  its present generation, from the unit that accepted it, whatever `state` says meanwhile:
  a row still running, or `stopped`, with a close accepted is closed by that closer.
  `agents` gives `work` three facts of a teamlead: its state; whether a close is accepted
  for its present generation, by whom and at which try; whether that close is accounted for.
- **While a close is owed, or the row is `lost`, nothing starts that agent and no start
  request is used up.** X1 leaves `team.tried` where it is and runs again when the close is
  accounted for or the agent is known dead; the page shows the close "in progress", or the
  agent `lost`. (A request that may not start the team at all is taken up at once:
  [README.md](README.md) section 5.2.)
- **The user's close takes the fence over.** When a close by workriver or by an agent is
  accepted for a generation and not yet accounted for, and the user's close of that
  generation is accepted, `closed_by` becomes `human` and `closed_try` the counter as it
  stands then. The close is carried out once. A close by workriver or an agent on a fence
  that is the user's changes nothing.
- **What follows from a fence is read from the row.** X24 looks at "a manager's row closed
  by the user whose `closed_try` is above `project.manager_closed_try`", not at what the
  accepting call returned.
- A close's receipt is confirmed from the row's outcome for that generation, whichever
  action carried the close out.
- **A process of a generation the row has left** cannot come from these rules; a crash can
  still leave one. It is a leftover of section 5: its token is ended, its `hello` is
  refused, the marker scan lists it, and the user ends it. No reaction signals it.

### 12.5 When a prompt may be issued

The daemon checks once, when it accepts; the sidecar decides when it writes
([chat.md](chat.md) section 3.2).

1. **In the accepting unit, from the daemon's rows**: the agent is `idle` as its sidecar
   last said, of its present generation, with no close accepted, its team (if it has one)
   not `stopped`; and chat's own checks (no other delivery in progress for it, the scope).
   That is all the daemon checks. It has no later step that writes the prompt, so nothing
   is checked "again before writing".
2. **At the sidecar**: the sidecar consults the action record first. A `done` id gets its
   recorded outcome. A `possibly_issued` id follows the rule below before any check for
   `busy`. For an id only `accepted`: a running turn, any open request or another prompt
   possibly issued and unended means `busy`; nothing is written or marked, and the sidecar
   keeps the prompt and writes it when none of the three holds. After a close was read it is
   "not written".

- After `busy` the receipt stays `accepted` and the page shows "in progress". No other
  delivery to that agent passes it. The daemon does not retry: the prompt is in the
  sidecar's queue. A fresh `owed` may include it again.
- "Only `accepted` and the same generation alive → written now" in
  [inputs.md](inputs.md) section 1.4 is the sidecar's rule above.
- **A delivery accepted before a close was accepted** is written only if the sidecar reads
  it before the close and the agent is free; the close then ends that turn. Read after the
  close, or still held when the close is read, it is not written and ends `not_issued`. A
  delivery is never accepted after the fence: the accepting unit reads it.
- `possibly_issued`: the request is published again and **the sidecar** applies
  [inputs.md](inputs.md) section 1.3. While confirmation of its own write can still come,
  the same sidecar waits for it, also across a reconnect or daemon restart. Only for a mark
  from before its own start, or when confirmation can no longer come, does it use the
  recovery rule: with a live harness it writes again only if the harness deduplicates by
  that id, else reports in doubt (`no_echo`). When a close ends the harness, or the harness
  dies, an unconfirmed possibly issued prompt ends `agent_gone`. The daemon does not know which harness deduplicates. A harness that
  deduplicates does so for as long as the generation lives: a repeat after the turn it
  started has ended starts no second turn.
- The sidecar writes a new prompt only when it sees no running turn. The harness can start
  one between that check and the write. N2 must say what the sidecar reports if Codex joins
  that turn, so the delivery can settle.

### 12.6 What an operation leaves, and what its command answers

No operation on an agent is a call to the runtime. Each is a row (12.1 item 1), **and its
command answers at once from that row**: it never waits for a sidecar, for a turn's end, or
for anything asked earlier of that agent.

| Operation | The row, written in the command's or reaction's own unit | The command answers | Then |
|---|---|---|---|
| A teamlead's `agent stop` (T15) | An `order_receipt` with `origin = local`, `accepted`, the target as named (agent, generation, turn); its `order_id` is made there and is the action id. A generation the row has left, one known dead, or one whose close is accounted for: `confirmed`, `already_ended`, in the same unit, and nothing is owed | The order's id and the receipt as written | Published. Whether that turn runs is the sidecar's to say: `stopped` on a turn's end that names the order, else `already_ended` |
| A teamlead's `agent close` (T16) | The same receipt for the close, **and the fence**, in one unit. Accepted for a row `starting` too, where it waits for the sidecar's `hello` or the launch's failure (decision 86). Refused in that unit for a generation the row has left | The order's id and the receipt as written | Published; a connected sidecar closes at once. The `closed` notice records the outcome and confirms every receipt of that close |
| workriver's own close (X2, X3, X12) | The fence, with `closed_by` `workriver`. No receipt: nobody asked. The outcome is `agent.close_outcome` | — | The same |
| The user's stop or close | Its `agent_order` in P ([inputs.md](inputs.md) section 2.4): the page answers from it. On the agent's machine X5 accepts it in one unit: the `order_receipt`, and the fence for a close | The page shows "not delivered" until the receipt is there, then "in progress" | The same |
| The user's sweep | Its `agent_order` and `order_receipt`. It names processes, not an agent, and is the machine's daemon's own | As above | 12.2 |

If a stop is read after a close, S5 gives `already_ended`. For T15 arriving after the
fence but before S7, the timing of that result is open: at acceptance on the fence or
when the sidecar accounts for the stop. Both give the same final receipt.

T15 and T16 are step 1 of `inputs`' handler entered with a local origin
([inputs.md](inputs.md) section 1.3). What the page shows meanwhile is one of the five
states and nothing new: "in progress" from the acceptance until the outcome, also for as
long as no sidecar is connected; then "took effect", "did not take effect" or "cannot be
confirmed" by [inputs.md](inputs.md) section 1.4.

### 12.7 A restart, on either side

The daemon's memory (the queue, and the consumer's: which connection is bound, what was
already published on it, the children it holds) is no record. The sidecar's queue is rebuilt from its action record and
from `owed`.

| What stops, and when | What is left | How it goes on |
|---|---|---|
| The daemon, before a request's unit commits | Nothing | The command was not answered; nothing was asked |
| The daemon, after a request's unit, before it is published | The request's row (12.1 item 1) | The sidecar connects again; `owed` carries it |
| The daemon, after publishing | The row; the sidecar's action record | `owed` carries it again; the sidecar answers from its record: one effect |
| The daemon, with notices in its queue, or sent while it was down | The sidecar's event log | `hello` carries the state, the turn and the pending set; each owed request's outcome comes again with `owed`; a turn's end missed is replayed (`events {after}`, N2, with the position the daemon keeps of what it applied). A notice applied twice changes nothing (12.3) |
| The daemon, between the tokens' unit and the child's start, or before it records the first harness-up report | The row `starting` | No child of this daemon: 12.2's row for a launch |
| The daemon, the sidecars living on | Rows `idle`, `working`, `blocked`, `waiting_quota` | The consumer observes each at start; a sidecar's `hello` says what is so. A row with no connection yet is `lost`, never `idle` or `working` by guess |
| The sidecar, the harness with it | The connection ends | The consumer observes: `dead` → `stopped`, and owed requests settle from a readable record by the "gone" branch of [inputs.md](inputs.md) section 1.4, read from the agent's file; `not known` → `lost`, requests stay in progress |
| The harness, while its sidecar lives | The action records, the connection and the lock | The sidecar reports all outstanding outcomes, then `state stopped` (12.3), releases its lock and exits |
| The sidecar alone (N2 says whether it can come back to a living harness) | Its action record and event log | Its `hello` binds anew; `owed`; ids `possibly_issued` follow 12.5 |
| The sidecar, between reading a close and reporting `closed` | The fence; the instance lock free | On `dead` the consumer starts the marker sweep. Its `Swept` event accounts for the close by 12.2 |
| The consumer, by a panic while it handles an event | The rows; the sidecars and their connections; the children this daemon spawned | **A daemon restart without the process ending.** The panic is caught at the loop. The queue and the consumer's memory are dropped whole, the runtime hangs up all sidecar connections (including unbound ones), and a new consumer begins as at the daemon's start: it reads the rows, takes every `starting` generation as one to observe before any spawn, and each sidecar's `hello` binds anew and gets `owed`. The events that were in the queue are in the sidecars' logs. The runtime still reaps the children whose handles the consumer dropped. The new consumer learns of death by observing. `Needs:` the store lock remains usable and the runtime's shared state whole after the panic. Otherwise the daemon ends. A panic that comes again is a fault to show: the consumer begins again after a growing pause (N2 sets it) |
| The connection only | Both sides live | A later `hello` takes the binding (12.3); `owed` |

### 12.8 The runtime as `agents` sees it, and N1's stand-in

The interface is "publish requests, receive notices". No method waits for a sidecar and
none returns what a sidecar did. The consumer calls `publish` and `spawn` only after the unit
has returned successfully, outside its closure, which the store may run again. Every method
returns without waiting for another process (12.1 item 4). Its shape (names **[two-way]**):

```rust
pub trait Runtime: Send + Sync {
    /// Starts the sidecar of a claimed launch. Returns when the child is started or could
    /// not be; what the sidecar does comes as events.
    fn spawn(&self, launch: &Launch) -> Result<Child, Fail>;
    /// Writes to a bound connection and returns. `false`: that connection is gone.
    fn publish(&self, to: &Connection, what: Publish) -> bool;
    fn hang_up(&self, connection: &Connection);
    /// Includes connections that have yet to bind.
    fn hang_up_all(&self);
    /// What this machine shows of a generation with no connection: `Dead` or `NotKnown`
    /// (12.2). May signal the recorded harness after its sidecar is gone (sidecar.md 6.5).
    fn observe(&self, agent: &AgentId, generation: u32) -> Observed;
    /// The action record of a generation known dead, read from its file (12.2).
    fn recorded(&self, agent: &AgentId, generation: u32, action: &ActionId) -> RecordRead;
    /// Starts a sweep on this machine. Its outcome comes back as Swept.
    fn sweep(&self, action: &ActionId, target: &SweepTarget);
}

pub enum RecordRead { Found(Recorded), AbsentInReadableFile, Unreadable }
pub struct Hello {
    agent: AgentId, generation: u32, protocol: Version, harness: Harness,
    session: Option<Session>, state: State, turn: u32, pending: Vec<Pending>, head: Head,
    version: Option<Version>, runs_model: Option<Model>,
}
pub enum Notice {
    State { state: State, turn: u32, session: Option<Session>, runs_model: Option<Model>,
            version: Option<Version>, reason: Option<String> },
    PendingAdded(Pending), PendingSettled(Settlement),
    TurnEnded { turn: u32, how: TurnEnd, by_action: Option<ActionId> },
    Busy { action: ActionId }, Outcome { action: ActionId, how: Outcome },
    Head(Head), Notice(Message), Quota { until: Option<Time> }, Compacted, Closed(CloseOutcome),
}

pub enum Publish { Owed(Vec<Request>), Ask(Request) }
pub struct Request { action: ActionId, generation: u32, what: Asked }
pub enum Asked { Prompt { text: String }, Stop { turn: u32 }, Answer { request: RequestId, answer: Answer }, Close }

/// What goes into the daemon's one queue (12.1 item 4). The entry, or the stand-in, calls
/// `agents::tell(Event)`; `Changed`, `ChildExited`, `Deadline` and `Swept` are the daemon's
/// own. `Changed` names no agent: the consumer's pass reads the rows.
pub enum Event {
    Connected { connection: Connection, agent: AgentId, generation: u32, hello: Hello },
    Notice { connection: Connection, notice: Notice },
    Disconnected { connection: Connection },
    ChildExited { agent: AgentId, child: ChildId, generation: u32, error: Option<String> },
    Changed,
    Deadline { agent: AgentId },
    Swept(Swept),
}

pub enum SweepTarget { Processes(Vec<Process>), Marker { agent: AgentId, generation: u32 } }
/// For a close, the completion names the agent and generation whose marker was swept.
/// A user-ordered sweep has no agent and settles the order by its action id.
pub struct Swept {
    close: Option<(AgentId, u32)>, action: ActionId, outcome: Vec<(Process, ProcessOutcome)>,
}
```

`Notice` is section 2's list, with `busy {action}` and `outcome {action, how}`: `how` is
done (for a prompt the turn it started; for an answer that the harness took it; for a stop
that the interrupt was issued or that the turn had `already_ended`), not written (closed,
the harness is gone, or the request ended), or in doubt (including whether the harness is
gone, so X7 can distinguish `agent_gone` from `no_echo`). **Fixed now**: these messages and what they mean.
**N2's**: the frames and the protocol's version; the event position on each notice and
`events {after}`; `read` and `request`, which are reads for the page that answer the
reader and write no row; the bounds named in 12.1; what each real harness can say.

**N1's stand-in plays the sidecar**, behind this trait, compiled for tests only. It has the
queue of 12.1 item 3 with its preempting stop and close, the action record with its three
states, a harness that can be busy, start a turn by itself and open a request, and a count
of every write. It can drop its connection with an outcome undelivered after the effect;
notice loss always comes with connection loss. It can die before the mark, after the mark,
after the write or after the outcome; reconnect while its own confirmation is pending;
lose its harness while it lives; remain silent before `hello` (12.2); or exit before
reporting the harness up. Nothing is in it that N2's sidecar will not have to do.

**The tests drive both sides one step at a time.** Handling one event is a plain function
of the consumer, and the daemon's loop is a thread that takes from the queue and calls it;
the stand-in hands over one published request, and gives back one notice, when the test
says. **The test is the queue**: it holds what each source has pending (each connection's
frames in their order, the one `Changed` after a commit, a deadline, a child's exit),
chooses which goes in next, and has the consumer handle it. So it reaches every order the
real queue can produce, deterministically, and there is no second variant of the test that
drives tasks: there are none. It can interleave: a command's or reaction's unit; one event
handled; one request read by the stand-in; one write to its harness; a daemon restart or a
consumer's panic (the queue and the consumer dropped, a new consumer begun, the stand-ins
say `hello`); a stand-in's death. The invariants test checks after every step:

- nothing is written to a harness after its sidecar read a close of that generation, and no
  prompt while a turn runs or a request is open (on the stand-in's own log);
- every request has at most one effect, and exactly one outcome once both sides are quiet;
- the agent's row is what applying that sidecar's notices in their order by 12.3 gives, and
  is never `idle` or `working` except by a notice;
- a turn never goes down within a generation; at most one generation lives (12.4);
- a generation is spawned at most once, whatever the order of the first events for its
  agent; an agent made after the daemon's start is spawned by the next pass, named by
  nobody;
- a request is published to its own agent's connection and to no other;
- with both sides quiet nothing is owed, or its sidecar is not connected and the receipt
  shows "in progress";
- a store fault for one agent leaves the others handled ([code.md](code.md) section 2,
  rule 7);
- among eligible inputs in each pass, acceptance commits follow `ord` across agents,
  regardless of the order in which sidecars write;
- no claim is made and no pending start is consumed while a close is owed or the row is `lost`;
- across restarts a user's close of a manager holds until a newer `project.start_try`.
  That newer try is kept while the close is owed and starts the manager once the close is
  accounted for, if the project is open and the page is serving. A failed launch stays
  stopped with its reason until a try above its `launch_try` is requested.

The shell around the consumer holds no per-agent state. Directed tests run its real
thread and queue. Two first events for one agent sent at once give one spawn. Store
watch notices coalesce while a change is queued, and a commit during the pass gives a
second pass. Fill one connection's share and check that another can still enqueue. Let
a timer fire and check that its deadline reaches the consumer. Inject a panic in a unit
and, separately, in `publish`: each time the loop begins again and the store still writes.

Directed tests cover each row of 12.7. A close in the first `owed` starts no harness. On
reconnect, a prompt and a close both owed produce no prompt write. With no close, `hello`
leaves the row `starting`; `spawn` failing, or the child exiting or reporting `stopped`
before the harness is up, leaves the launch failed. A fault applying an outcome drops the
binding; after reconnect the receipt settles with one write in all. A reconnect before
confirmation leaves it in progress. A fresh `owed` withdraws a held prompt whose input
was lost. Exercise `recorded` with the same missing action id in a readable file and an
unreadable directory: only the first establishes that the action was never received.
