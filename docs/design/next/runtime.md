# next, revision 3: the agent runtime

The main document is [README.md](README.md). Each section says its status.

- **FIXED NOW** (N1 needs it): section 4.1 (tokens and principals), the brief's contents in
  section 7, section 9 (models and capability), section 11 (commands), and the decisions marked **[one-way]** anywhere.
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
| Daemon → sidecar | `prompt {action, text}` · `stop {action, turn}` · `answer {action, request, option \| answer}` · `close {action}` · `asked {action}` · `read {…}` · `request {request}` · `events {after}` |
| Sidecar → daemon | `state` · `pending {added, settled}` · `turn_ended {turn, how, by_action?}` · `echo {action}` · `head` · `notice` · `quota {until?}` · `compacted` · `closed {outcome}` |

Decided now, because the inputs' meaning rests on it **[one-way]**:

- Every command that has an effect carries an **action id**. The sidecar records the id
  durably before acting and answers a repeat with its first outcome.
- `asked {action}` answers what the sidecar knows of an id: unknown, accepted, written,
  echoed or taken, done with its outcome. Reconciliation uses it
  ([inputs.md](inputs.md) section 1.4).
- A turn's end names the turn and the action that started it; a turn the harness began by
  itself names none.

To settle in N2 (round 2's P2-6): the protocol's version in `hello`; where the daemon keeps
the event position it has applied, so a repeated event after a restart is not applied twice
(`(agent, generation, event seq)`); the transitions for "harness died, sidecar alive",
"sidecar died, harness left", "connection only", "closed by hand", "project archived".

## 3. What a sidecar owns

An instance directory `<data>/agents/<id>/`: a lock, the output file, the bodies of large
approval requests.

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
known dead, and its tokens end only then.

## 4. Identity

### 4.1 Tokens and principals — FIXED NOW **[one-way]**

The daemon's entry does three things, in this one place:
**token → principal → `authorize(principal, action, object)`**. No code after it asks who
the caller is. The permission table is in [README.md](README.md) section 6.

| Principal | Token from | Bound to | Carried |
|---|---|---|---|
| The user, page | Issued at sign-in | The user | Cookie |
| The user, command line | Made at the daemon's first start, kept in the data directory | The user | Read by the command line only when `WORKRIVER_USER=1` is in its environment |
| Agent | Issued when workriver starts it | Agent id, role, project, intent, generation | In its environment (`WORKRIVER_TOKEN`) |
| Sidecar | Issued when it is started | Agent id, generation; `/api/sidecar` only | In its environment |
| Peer (`workriver link`, `workriver fetch`) | Made at the daemon's first start | "Another machine, come in over ssh"; `/api/peer` only | Read from the data directory by those commands |
| workriver itself | No token; never through the entry | The reactions' principal | — |

- A token is 32 random bytes in the local `token` table. Not synced, never printed or logged.
- A new generation or a close ends an agent's token and its sidecar's. An ended token is
  refused with the reason and never taken for anyone else.
- The command line authenticates with the credential it was plainly given and stops if that
  is refused. With `WORKRIVER_TOKEN` set it never reads the user's token. A sidecar removes
  `WORKRIVER_USER` from what it gives the harness.
- This guards against mistakes. It does not guard against a process of the same account
  reading another's environment or token.
- **The user writes on the page machine only.** On another machine the user's command line
  reads, with two exceptions that are the user's own acts on that machine: setting ssh
  routes, and the emergency activation ([sync.md](sync.md) section 5).

### 4.2 Between machines (direction, N5)

No secret is exchanged between machines. Trust comes from being able to ssh into the machine
and from the record of who the page machine is.

To settle in N5 (round 2's P2-2): at first pairing the page machine checks the id the remote
reports against the one the user confirms, so a wrong ssh target cannot receive the project
stream; a session is bound to the expected peer, its role and the streams it may send;
changing or removing a machine closes its open sessions; `workriver fetch` is the same
principal with the object's own permission.

Decided now: a receipt is honoured only from the machine the input names (`machine_id`); an
order row only from the channel's ordering machine. **[one-way]**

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
| A task is `doing` and its agent has been idle without delivering | A system message in the task's thread to that agent | The same thread, to the teamlead |
| A teamlead is idle and its intent is `working` | A system message in the intent channel to it | The project channel, to the manager |
| A worker is idle with no task | A system message in the intent channel to the teamlead: close it, idle agents hold memory | — |

- Not sent when the agent is waiting on the user (a gate of its task is waiting, an approval
  is pending) or `waiting_quota`.
- One row in `reminder` per reminder sent (`subject_id`, `kind`, `stage`, `idle_since`), so
  none is sent twice for one idle period.
- The timer is a deadline set when the agent becomes idle, not a poll.
- **The present "merge" reminder is dropped.** It tells the manager that a unit has been
  ready to merge for 24 hours with no merge seen, or looks squash-merged, and asks it to
  record that. That is the merge workflow and its bookkeeping, not a resource. In the new
  model the manager records a merge as part of merging, and a request left `queued` is
  plain on the page.

**Quota exhausted**: the product records and shows, nothing else. The agent's state becomes
`waiting_quota` with `quota_until`; the machine's `machine_harness` row gets the quota state;
a system message goes into the task's thread to the teamlead. No automatic switch of model,
no automatic new worker, no "wake at reset".

## 7. Recovery (direction, N2)

1. First the harness's own resume: a new generation that resumes `agent.session`.
2. If that fails, a new session whose first prompt is the mechanism guide and the output of
   `workriver brief`.

- A manager and a teamlead are recovered by workriver. A worker is not: its teamlead sees it
  `stopped` and decides (`agent resume`, or a new worker and `task assign`).
- **Closed is not recovered.** An agent the user or a teamlead closed stays closed; a
  finished or stopped team's agents are not started again. Close wins over recovery.
- A manager's directory: the project's site on the page machine if there is one; else
  `<data>/projects/<project id>/`, where it cannot merge.
- At its start the daemon compares the records with the processes: a `starting` team without
  a live teamlead is started; an abandoned intent's live agents are closed; `accepted` and
  `unconfirmed` receipts are reconciled; an agent recorded as running with no process is
  `stopped`.
- `workriver brief` reads the database only and prints, for the caller's role, all a new
  session needs (FIXED NOW: N1 builds it):

  | Role | Holds |
  |---|---|
  | Teamlead | The intent's goal, delegation note and model settings; the handoff of the intent it supersedes or was split from; each line's state and handoff; each task's state, agent and delivery note; undecided findings; waiting gates and pending approvals; each of its agents' state; messages that @ it and it has not answered, and the latest of its channel; its latest notes |
  | Manager | Each intent's state, site and whether its machine is online; merge requests and their handling; open to-dos; what needs the user; each machine's harnesses and quota; the project channel's latest messages and unanswered @s |
  | Worker | Its task's text; the delivery notes of the tasks it comes after; its thread |
  | Blind worker | Its task's text and its thread, and **nothing else**: not the delivery notes of the tasks its task comes after |
- Before the page service stops or is handed over, each manager is prompted once to record
  what is unfinished as `todo`. There is no reply protocol: the stop goes on after the
  manager's turn ends or the user says not to wait.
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
  version, the last version that passed, and "not tested" or the failure's summary.
- Not claimed: that hooks, skills and MCP behave as in a terminal under every configuration.
  N3 states what was verified.
- Codex: `codex app-server --listen stdio://`. The full option mapping for its three request
  kinds is a contract test of N2.
- Code that knows a harness lives only in the sidecar's `adapter/`.

## 9. Models and capability — FIXED NOW

| What | Where | Set by |
|---|---|---|
| The manager's harness and model | `project.manager_harness`, `manager_model` | The user |
| An intent's teamlead harness and model | `intent.lead_harness`, `lead_model` | Default from the project; the manager or the user, when the intent is made or delegated |
| The harnesses and models its workers may use | `intent.worker_models` | The same |
| Which of those a worker uses | `agent start --harness --model` | The teamlead alone |

- **`agent start` refuses a harness or model outside the intent's range, at the command.**
- The product starts what is named and shows what each agent really runs (`agent.runs_model`,
  `runs_version`). It does not judge the pairing of implementer and reviewer.
- A task records its agent's harness and model at delivery, for display.
- A machine records the harnesses it has (path, version; probed by itself at the daemon's
  start and on `workriver harness probe`) and the last quota limit met.
- A site records only its approval mode.
- Before a delegation the page machine asks the site's machine whether the directory exists
  and is a git checkout. Missing, or not a checkout: the delegation is refused with the
  reason. The machine cannot be asked: the delegation goes ahead, and a failed start is
  recorded in `team.fail_reason`. Whether it is *this project's* checkout is not judged: the
  user's registration of the site is the link.
- Capability never blocks a delegation or a start. A failure is reported as it is.
- A quota time that has passed, or was never given, is shown as "last seen", not as a
  present state.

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
workriver chat post (--project ID | --intent ID | --task ID) --text …
workriver chat read (--project ID | --intent ID | --task ID) [--before POS] [--limit N]
workriver project add | edit | start-again                                   # the user
workriver machine add | route | remove        workriver site add | remove    # the user; site add: the manager too
workriver intent add | edit | rank | delegate | start-again | abandon | supersede | split | done   # the manager, the user
workriver team finish --handoff-file F                                       # the teamlead
workriver line add | edit | close --handoff-file F | reopen | drop           # the teamlead
workriver task add | edit | assign | start | deliver --note … | drop | show | list
workriver finding decide ID accept|reject|defer --note …                     # the teamlead
workriver merge request LINE --branch B --sha S | withdraw ID                # the teamlead
workriver merge queue ID | done ID --sha S --how H | return ID --note …      # the manager
workriver agent start NAME --harness H [--model M] [--dir D] [--task ID]     # the teamlead
workriver agent status | read | stop --turn N | close | resume | list
workriver note …     workriver todo …     workriver attachment add | get
workriver harness probe | check          workriver hub handover | activate --emergency   # the user
```

- **A worker has one origin**: a teamlead's `workriver agent start`. A harness's own
  sub-agents and processes an agent starts are not workers: no task can be given to them and
  they have no token.
- There is no command to prompt an agent: @ it in a thread or a channel.
- A teamlead is started by the daemon when the delegation arrives. A manager is started by
  the page machine's daemon with the page service and stopped with it: one per open project,
  always there; a project made while the page runs gets its manager then, an archived
  project's manager is closed.
- workriver's built-in guides teach the mechanism only: these commands and what follows
  from them. How the work is run comes from the project's own rules, which the manager
  writes into the delegation note.
