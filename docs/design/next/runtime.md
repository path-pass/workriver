# next, revision 3.4: the agent runtime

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
| Daemon → sidecar | `prompt {action, text}` · `stop {action, turn}` · `answer {action, request, option \| answer}` · `close {action, generation}` · `asked {action}` · `read {…}` · `request {request}` · `events {after}` |
| Sidecar → daemon | `state` · `pending {added, settled}` · `turn_ended {turn, how, by_action?}` · `echo {action}` · `head` · `notice` · `quota {until?}` · `compacted` · `closed {outcome}` |

Decided now, because the inputs' meaning rests on it **[one-way]**:

- Every command that has an effect carries an **action id** and its **exact target**: a
  prompt its agent and generation; a stop its turn; an answer its request; a close its
  generation.
- **The sidecar keeps three durable states per action id**: `accepted` when the command
  arrives; `possibly_issued` **before** it writes to the harness; `done` with the outcome
  when the harness's own confirmation is in. An action id alone does not prove an effect.
- A repeat of a `done` id gets that outcome. An id only `accepted` is written now. An id
  `possibly_issued` is issued again only under the three conditions of
  [inputs.md](inputs.md) section 1.3; otherwise never.
- `asked {action}` answers which of the three states an id is in, with its outcome.
- A turn's end names the turn, how it ended (finished, interrupted), and the action that
  started it; a turn the harness began by itself names none.
- A notice is dropped unless it came on the connection bound to that agent and generation,
  that generation is the present one, and the agent is not closed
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
- A new generation or a close ends an agent's token and its sidecar's. An ended token is
  refused with the reason and never taken for anyone else.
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
| A task is `doing` and its agent has been idle without delivering | A message in the task's thread to that agent | The same thread, to the teamlead (the task is the teamlead's own: the intent channel, to the manager) |
| A teamlead is idle and its team is `working` | A message in the intent channel to it | The same channel, to the manager |
| A worker is idle with no task | A message in the intent channel to the teamlead: close it, idle agents hold memory | — |

- Every reminder is an ordinary message with its one recipient; there is no other route.
- Not sent when the agent is waiting on the user (a gate of its task is waiting, an approval
  is pending) or `waiting_quota`.
- One row in `reminder` per reminder sent (`subject_id`, `kind`, `stage`, `idle_since`), so
  none is sent twice for one idle period.
- The timer is a deadline set when the agent becomes idle, not a poll.
- **The present "merge" reminder is dropped.** It tells the manager that a unit has been
  ready to merge for 24 hours with no merge seen, or looks squash-merged, and asks it to
  record that. That is the merge workflow and its bookkeeping, not a resource. In the new
  model the team records a merge when it has merged, and a request left `queued` is
  plain on the page.

**Quota exhausted**: the product records and shows, nothing else. The agent's state becomes
`waiting_quota` with `quota_until`; the machine's `machine_harness` row gets the quota state;
a message goes into the task's thread to the teamlead (an agent with no task: the intent
channel; a manager: the project channel, to the user). No automatic switch of model,
no automatic new worker, no "wake at reset".

## 7. Recovery (direction, N2)

1. First the harness's own resume: a new generation that resumes `agent.session`.
2. If that fails, a new session whose first prompt is the mechanism guide and the output of
   `workriver brief`.

- A manager and a teamlead are recovered by workriver. A worker is not: its teamlead sees it
  `stopped` and decides (`agent resume`, or a new worker and `task assign`).
- **Closed is not recovered.** An accepted close is a fence for that agent
  ([inputs.md](inputs.md) section 2.4): recovery leaves it alone, and a launch under way
  loses. **A manager or teamlead the user closed stays closed until the user starts it
  again**; the manager may not restart a teamlead the user closed. One that died by itself
  is recovered as before. While a teamlead is closed its intent shows it, and its workers
  may finish and deliver what they hold. A finished or stopped team's agents are not
  started again.
- Where an agent works ([data.md](data.md) section 6.1 has the layout): each repository of
  a project with a remote URL has its base clone at the fixed place
  `<data>/repos/<project id>/<repository name>/` on every machine, used only to fetch and
  never worked in; the teamlead makes its worktrees in
  `<data>/repos/<project id>/<repository name>.worktrees/`, works in them, and merges its
  line into that repository's trunk there when it has the turn. For a repository with a
  local path the base is that path itself, on that machine only, and the worktrees go in the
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
  `unconfirmed` receipts and marks an agent recorded as running with no process `stopped`.
- `workriver brief` reads the database only and prints, for the caller's role, all a new
  session needs (FIXED NOW: N1 builds it):

  | Role | Holds |
  |---|---|
  | Teamlead | **The project's repositories: each one's name, its base on this machine (the fixed clone, or the local path), the place for its worktrees (`<repository name>.worktrees/`), the project's `.local/`, and which repositories cannot be used here (a local path on another machine)**; the intent's goal, delegation note and model settings; the handoff of the intent it supersedes or was split from; each line's state and handoff; each task's state, agent and delivery note; undecided findings; waiting gates and pending approvals; **its merge requests: which are queued, which has the turn (then it merges: fetch the trunk, merge the candidate commit, push, record the result), which were sent back and why**; each of its agents' state; messages that @ it and it has not answered, and the latest of its channel; its latest notes |
  | Manager | Each intent's state, its machine and whether that is online; **the project's merge queue across its repositories: every request, its repository, its candidate commit, which has the turn, each result** (it coordinates the order and never merges); each repository's source and machine; open to-dos; what needs the user; each machine's harnesses and quota; the project channel's latest messages and unanswered @s |
  | Worker | Its task's text; the delivery notes of the tasks it comes after; its thread |
  | Blind worker | Its task's text and its thread, and **nothing else**: not the delivery notes of the tasks its task comes after |
- The managers stop with the page service and start with it. Before it stops, each manager
  is prompted once to note what is unfinished as `todo`; the stop goes on when that turn
  ends or the user says not to wait. There is no reply protocol.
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
| A worker's harness and model | `agent start --harness --model` | **The teamlead's free choice among the harnesses installed on its machine** |

- **There is no per-intent range of worker models and no refusal by range.**
- **`agent start` refuses only a harness that machine does not have**, and lists what it
  has. The model is passed to the harness; the harness's own error is returned as it is.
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
workriver task add | edit | assign | start | deliver --note … | drop | show | list
workriver finding decide ID accept|reject|defer --note …                     # the teamlead
workriver merge request LINE --branch B --sha S | withdraw ID                # the teamlead
workriver merge done ID --sha S --how H | failed ID --note …                 # the teamlead, after merging
workriver merge queue ID | turn ID | return ID --note …                      # the manager: the order, never the merge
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
- **A worker has one origin**: a teamlead's `workriver agent start`. A harness's own
  sub-agents and processes an agent starts are not workers: no task can be given to them and
  they have no token.
- There is no command to prompt an agent: @ it in a thread or a channel.
- A teamlead is started by the daemon when the delegation arrives. A manager is started by
  the page machine's daemon with the page service and stopped with it: one per open project,
  always there; a project made while the page runs gets its manager then, an archived
  project's manager is closed.
- **Whose word an agent follows is said in the guides, not classified by the product**: the
  user's by everyone; a manager's by a teamlead in what is the manager's to coordinate; a
  teamlead's by its workers. A message reaches an agent with a head that names its sender
  and the sender's role from workriver's records, then its text as it is
  ([chat.md](chat.md) section 3.2).
- workriver's built-in guides teach the mechanism only: these commands and what follows
  from them. How the work is run comes from the project's own rules, which the manager
  writes into the delegation note.
