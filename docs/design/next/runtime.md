# next, revision 3.4: the agent runtime

The main document is [README.md](README.md). Each section says its status.

- **FIXED NOW** (N1 needs it): section 4.1 (tokens and principals), the brief's contents in
  section 7, section 9 (models and capability), section 11 (commands), section 12 (what
  `agents` holds under overlap, late notices and restarts), and the decisions marked
  **[one-way]** anywhere.
- **DIRECTION** (N2 for the sidecar and recovery, N3 for Claude): everything else. It is
  detailed and reviewed on its own before that segment starts. It says what revision 2 said
  where that is still right, and is not expanded here.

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
| Sidecar → daemon, at each connect | `hello {agent, generation, protocol, session?, state, turn, pending, head, harness, version, runs_model}` |
| Daemon → sidecar | `prompt {action, text}` · `stop {action, turn}` · `answer {action, request, option \| answer}` · `close {action, generation}` · `asked {action}` · `read {…}` · `request {request}` · `events {after}` |
| Sidecar → daemon | `state` · `pending {added, settled}` · `turn_ended {turn, how, by_action?}` · `echo {action}` · `head` · `notice` · `quota {until?}` · `compacted` · `closed {outcome}` |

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
- `asked {action}` answers which of the three states an id is in, with its outcome. It is
  asked of one agent's sidecar: whoever asks names the agent and the generation, and with no
  sidecar connected the daemon reads that agent's file (section 12.2).
- For a prompt the sidecar checks its action record first. For an id only `accepted` it
  answers `busy` if it sees a running turn, an open request, or another prompt possibly
  issued and unended. The id stays `accepted` (section 12.5).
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
(`(agent, generation, event seq)`); the transitions for "harness died, sidecar alive",
"sidecar died, harness left", "connection only", "closed by hand", "project archived".

## 3. What a sidecar owns

An instance directory `<data>/agents/<id>/`: a lock, the output file, the bodies of large
approval requests. A sidecar holds the lock for as long as it runs, and one that cannot
take it starts no harness and exits: at most one sidecar and one harness of an agent on a
machine (section 12.1).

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
- One prompt in flight, no queue: messages wait in the main database
  ([chat.md](chat.md) section 3.2).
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
  before a spawn; issuing again for the same generation, which happens only for a spawn
  known not to have been written, ends the previous pair in the same unit. The check and
  reissue rely on one daemon acting for that machine (section 12.1).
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
- **An environment that cannot be read is "unverifiable", never "no marker".** macOS does
  not show the environment of its own binaries (`/bin/sleep`, `/bin/sh`). A close's outcome
  lists three kinds: ended, alive, unverifiable. Unverifiable processes are not signalled.
- A process that cleared its environment is not found. That is the stated limit.
- Ending leftover processes is the user's alone.

To settle in N2/N3 (round 2's P2-7): only a process that an independent observation ties to
this launch, with an unreadable marker, is listed as that agent's "unverifiable"; for the
rest the page reports what the scan cannot see. The platform calls really used
(`KERN_PROCARGS2`, `/proc/<pid>/environ`) are verified one by one.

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
  is pending) or `waiting_quota`; **nor when a close is accepted for it, or its team is
  `stopped`**.
- One row in `reminder` per reminder sent (`subject_id`, `kind`, `stage`, `idle_since`), so
  none is sent twice for one idle period. The subject is the task for the first row of the
  table and the agent for the other two.
- All of it is checked again in the unit that writes the reminder and its message
  (section 12.1 item 2): an agent that went to work, was closed or got a task meanwhile is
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
no automatic new worker, no "wake at reset".

## 7. Recovery (direction, N2)

1. First the harness's own resume: a new generation that resumes `agent.session`.
2. If that fails, a new session whose first prompt is the mechanism guide and the output of
   `workriver brief`.

- A manager and a teamlead are recovered by workriver. A worker is not: its teamlead sees it
  `stopped` and decides whether to resume it or replace it. For a different blind reviewer, the teamlead
  drops the task and makes a new blind review (§11).
- **Closed is not recovered.** An accepted close is a fence for that agent
  ([inputs.md](inputs.md) section 2.4): recovery leaves it alone. A close request before the start settles is refused. **A manager or teamlead the user closed stays closed until the user starts it
  again**; the manager may not restart a teamlead the user closed. One that died by itself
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
  not `closed` without waiting for project state. The daemon reconciles `accepted` and
  `unconfirmed` receipts, and asks liveness for every agent recorded as running: one known
  dead is marked `stopped`, one not known `lost`, and one alive is left to its sidecar's
  `hello` (section 12.2). Nothing is recovered from `lost`.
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

## 12. `agents` under overlap, late notices and restarts — FIXED NOW

N1's `agents` module is built to these rules, and N2 puts the sidecar under them. They add
to sections 2 to 7 and change none of the fixed parts: the tokens, the action record and its
three states, the tuple (agent, generation, turn).

### 12.1 What serializes work on one agent

These rules allow several threads. Items 3 and 4 rely on one daemon acting for each machine.

1. **A change of the row is decided in the unit that writes it.** Every write to an `agent`
   row reads the row in its unit and goes through only if the generation, the state, and the
   turn where 12.3 names it, are what that step needs. Nothing is decided from a row read
   before the unit: the list a pass read, and what a runtime call returned, only say where
   to look ([code.md](code.md) section 2, rule 1). A step that finds the row other than it
   needs writes nothing **and concludes nothing from that alone**: it goes by what the row
   says now. (A launch that came up and finds its row already up for its generation was
   completed by another run. It is ended only when the row says the claim is gone: a close
   accepted for that generation, or a later generation.)
   `Needs:` the row a unit read cannot change before that unit commits. Under SQLite writes
   are serial. A database that several daemons write gives it by reading the row for update,
   or by a serializable unit that is run again ([code.md](code.md) section 4.5).
2. **A condition is checked in the last unit before the effect.** What a reaction's row in
   [permissions.md](permissions.md) section 7.3 requires (the team not `stopped`, no close
   accepted, the generation, the state) is checked in the unit that comes immediately before
   the runtime is called, not in the pass that found the work: for a spawn the unit that
   issues the generation's tokens; for a stop or a close the unit that accepts it.
   A prompt is checked at acceptance and again by the step that writes it: that step reads
   the close fence and team state anew, including after `busy` or a restart (12.5).
   A team stop or accepted close prevents a prompt still unwritten. For a spawn already
   issued or a prompt already written, X2 closes the agent or the close stops the turn.
3. **Effects on one agent are issued one at a time, by its machine's daemon.** An agent's
   row names its machine, and only that machine's daemon calls the runtime for it: its
   sidecar connects to that daemon alone (section 1). Inside the daemon `agents` lets one
   step at a time work on an agent (a lock per agent, or one queue per agent: the code's
   choice under [code.md](code.md) checklist row 5). A step that calls the runtime for an
   agent (a launch, a close, a hand-over and its reconciling, a stop, a liveness check)
   takes that agent's turn, reads the row anew, acts, records, and lets go. Recording a
   notice does not wait for it, since a step may be waiting for that very notice; a notice
   goes by 12.3. No step holds two agents, so a sidecar that does not answer holds up its
   own agent only. What is held is no fact: a daemon that dies in a step loses nothing,
   because what was under way is in the rows and in the sidecar's action record, and is
   asked for (12.2) before anything is done again.
4. **Under the daemon, the sidecar.** A sidecar holds its instance directory's lock
   (section 3) for as long as it runs; one that cannot take it starts no harness and exits.
   So a machine has at most one sidecar and one harness of an agent, whatever asked for
   them, and a repeated command has one effect by its action id (section 2).

**What a second backend must give** is item 1's `Needs:`, and chat's for `accept`
([chat.md](chat.md) section 4). Each daemon acts only on agents whose row names its
machine. N1 covers overlapping runs in one daemon and a restart after it dies. In N2 the
daemon takes its data directory's file lock at start and holds it while it runs.
For a later deployment with a shared database, a lease there could give containers the
same single-daemon guarantee.

**What stays in doubt is asked again.** A runtime call returns within a bound (N2 sets the
numbers) and ends one of three ways: with its outcome; "not reached" (nothing was done); "no
answer" or "no confirmation" (something may have been done). After the last two no row has
changed, so no change notice comes. `agents` asks again at the daemon's start, when that
agent's sidecar connects, and at a deadline it keeps for each agent in doubt, as X14 keeps
the deadline of its next reminder. No reaction is left waiting for a notice that cannot
come.

### 12.2 Liveness has three answers

The runtime answers, for an agent and a generation:

| Answer | Means |
|---|---|
| `alive` | A sidecar of that generation is connected (bound by its `hello`) |
| `dead` | **Known**: the sidecar said so (`state` `stopped`, `closed`), or an observation of the machine shows it (the instance lock is free and the sidecar and harness are gone). Detached tool children can survive them and are handled by the marker sweep. N2 says which observations count; a missing connection is never one |
| `not known` | Everything else: no connection yet after the daemon's restart, a lock held with no connection, a runtime that cannot answer |

| Who asks | `alive` | `dead` | `not known` |
|---|---|---|---|
| The check at the daemon's start and when a connection is lost, for a row `idle`, `working`, `blocked`, `waiting_quota` or `lost` | Nothing. Whether it is idle or working is the sidecar's to say (`hello`, 12.3): **the check never writes `idle` or `working`** | `stopped` | `lost`; a row already `lost` stays |
| A launch whose spawn is `possibly_issued` (X25, X11) | Completed with what `hello` carries: the session, the model and version it runs | A new generation is claimed (12.4) | Stays `starting`; asked again |
| Reconciling a delivery, an approval answer or a stop (X7) | The "alive" branch of [inputs.md](inputs.md) section 1.4, under 12.5 for a prompt | Its "gone" branch | The receipt stays in progress |
| A close that is owed | Sent | `closed`, with what the sweep of its marker finds | Stays owed; its receipt, if it has one, stays in progress |
| Recovery (X10), `agent resume` (T17), a start again (X1, X12) | — | They act on a row `stopped`, or on a close accounted for; only `dead`, or the close's own outcome, writes those | Nothing: a `lost` agent is not recovered, resumed or started again |

For the callers in this table, `not known` leaves the generation, tokens and receipts as
they are and signals no process. A new page machine settling the previous manager's
delivery follows [inputs.md](inputs.md) section 4.10. N2 must say how the user can reach
`dead` when a hung sidecar holds its lock and the row stays `lost`.

`asked` is asked of one agent: whoever asks names the agent and the generation with the
action id. The three states are in that agent's file (section 3). They are read through its
sidecar, or by the daemon from the file when no sidecar is connected; read that way while
the generation is not known dead, only `done` is final, since a sidecar that is still there
may yet write. A missing instance directory means "not known" in N2; it gives no evidence
that an action was never written. A sweep names no agent: the machine's daemon keeps its
record in the same three states, in a file beside the agents' directories (N2 names it).

### 12.3 What a notice may change, and what it must match

Every notice first passes [permissions.md](permissions.md) section 7.1: the connection that
sent `hello` for that agent and generation, the generation the present one, its close not
yet accounted for. A row set `closed` at acceptance can still bind its sidecar by `hello`
and take S7 to account for the close. **The connection must be the one bound now**: a
later `hello` for the same agent and generation takes the binding, and a notice that came
on the connection before it is dropped.
Then, per kind:

| # | Notice | May change | Must match, besides 7.1 | Never |
|---|---|---|---|---|
| S1 | `hello` | The binding. `session`, `runs_model`, `runs_version`, each only when it states one. X19 reconciles the reported `pending` set. A row `starting`: X11 completes the launch. Every running row (`idle`, `working`, `blocked`, `waiting_quota`, `lost`) takes the reported state and turn as S2 allows | The protocol's version | Moves a row `stopped`: a generation known dead is left only by a new one. Such a `hello` is refused and logged |
| S2 | `state` `idle` / `working` / `blocked`, with its turn | `state`, `state_since`, `turn` | The row is `idle`, `working`, `blocked`, `waiting_quota` or `lost`. The notice's turn is not below the row's. With the row's own turn: `working` or `blocked` only while the row does not say that turn has ended (it is not `idle`) | Completes a launch (a row `starting` is X11's alone); revives a row `stopped` |
| S2 | `state` `stopped`: the harness died and the sidecar knows | `state` to `stopped` | The row is `idle`, `working`, `blocked`, `waiting_quota` or `lost`, with no close accepted for the generation. With one accepted, the close finds it dead and records `closed`. A row `starting`: X11 fails the launch | |
| S2 | `quota` | `state` to `waiting_quota`, `quota_until`; the `machine_harness` quota columns; one message (X9), when the row enters `waiting_quota` | The row is `idle`, `working` or `blocked`. On a row already `waiting_quota`: `quota_until` and the harness columns are taken from the later notice and nothing is posted | |
| S2, S8 | `compacted`, `notice`, `head` | Nothing of `agent` | | |
| S3, S4 | `pending` | Nothing of `agent`: `approval`, by X19 ([inputs.md](inputs.md) section 2.3) | | |
| S5 | `echo`, an action's outcome | The receipt of that action (X7). The row: `turn` and `working`, only when the echo's turn is above the row's | The receipt names this agent and generation | Moves a row whose turn is already that one or later |
| S6 | `turn_ended` | `turn`, upward only. `state` to `idle`, only when that turn is not below the row's and the row is `working` or `blocked` | For a receipt (X7, X8): the action it names, with the agent and generation | Changes the row for a turn below the row's. Its evidence is still passed on, and settles only what names it |
| S7 | `closed` | `state` to `closed`, `close_outcome`, the tokens' end. With no close accepted for that generation also `closed_by` (`workriver`), `closed_generation`, `closed_try` | Recorded once per generation: it is skipped only when `closed_generation` is this generation and `close_outcome` is set | Is taken as recorded because an earlier generation's outcome is in the row |

- After reporting a turn's end the sidecar reports later activity under a higher turn,
  including an approval arriving after Claude's result. N2 specifies this for real
  harnesses and allows `turn_ended.how` to be unknown after a sidecar restart. N1 uses the
  stand-in. In N2, a turn's end missed while disconnected is replayed by `events {after}`
  to settle a delivery already handed to the harness.
- N2 must confirm S7's treatment of a close by hand when no close was accepted.
- A turn only goes up within a generation; a new generation starts at 0. The daemon's own
  record of a prompt's return follows the row of S5.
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

The daemon and the sidecar each check whether a prompt may be written
([chat.md](chat.md) section 3.2).

1. **In the accepting unit, from the daemon's row**: the agent is `idle`, of its present
   generation, with no close accepted, its team (if it has one) not `stopped`; and chat's
   own checks (no other delivery in progress for it, the scope). Before writing a prompt
   known to be unwritten, the step checks the generation, idle state, fence and team
   again, including on every retry. The recipient's scope is not asked again: it cannot
   have changed since the acceptance ([chat.md](chat.md) section 5).
2. **At the sidecar, at the write**: the sidecar consults the action record first. A
   `done` id gets its recorded outcome. A `possibly_issued` id follows the rule below
   before any check for `busy`. For an id only `accepted`, a running turn, any open request
   or another prompt possibly issued and unended means `busy`. Nothing is written or marked.

- After `busy` the receipt stays `accepted` and the page shows "in progress". No other
  delivery to that agent passes it. As with an action in doubt, the daemon retries at its
  start, when that agent's sidecar connects and at the deadline of 12.1. A turn's end or
  an `idle` notice for that agent also triggers a retry.
- "Only `accepted` and the same generation alive → written now" in
  [inputs.md](inputs.md) section 1.4 requires both checks above.
- A delivery accepted before a close was accepted, and not yet written, is not written. When
  the close is accounted for it ends `not_issued`.
- `possibly_issued`: the daemon sends the same command again and **the sidecar** applies
  [inputs.md](inputs.md) section 1.3. It writes again only if its harness deduplicates by
  that id; otherwise it answers `possibly_issued` and the daemon ends the receipt
  `no_echo`. The daemon does not know which harness deduplicates. A harness that
  deduplicates does so for as long as the generation lives: a repeat after the turn it
  started has ended starts no second turn.
- The sidecar writes a new prompt only when it sees no running turn. The harness can start
  one between that check and the write. N2 must say what the sidecar reports if Codex joins
  that turn, so the delivery can settle.

### 12.6 What a local operation leaves

No operation on an agent is a direct call to the runtime. Each leaves a row first, and is
found again from it.

| Operation | The row, written before anything is sent | Found again as |
|---|---|---|
| A teamlead's `agent stop` (T15) | An `order_receipt` with `origin = local`, `accepted`, the target as named (agent, generation, turn); its `order_id` is made there and is the action id. A target that is not the running turn: `confirmed`, `already_ended`, in the same unit, and nothing is sent | A receipt `accepted` (X6, X7) |
| A teamlead's `agent close` (T16) | The same receipt for the close, **and the fence**, in one unit | A receipt `accepted`; a close owed in the row |
| workriver's own close (X2, X3, X12) | The fence, with `closed_by` `workriver`. No receipt: nobody asked. The outcome is `agent.close_outcome` | A close owed in the row |
| The user's stop, close or sweep | Its `agent_order` in P and its `order_receipt` ([inputs.md](inputs.md) section 2.4) | A receipt `accepted` |

T15 and T16 are step 1 of `inputs`' handler entered with a local origin, the same four
steps as the user's ([inputs.md](inputs.md) section 1.3). The command returns the order's
id and what the receipt says then; it does not wait for the turn's end.
