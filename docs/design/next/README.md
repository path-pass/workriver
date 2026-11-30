# next: the design of the new model, revision 3

Status: a design for confirmation. No implementation. Revision 3 takes in the user's
decisions 25 to 41, round 2's review (24 findings and a SQLite probe), and the scope the user
set: **what segment N1 needs is fixed now; the later segments are direction only.** Round 3
reviews the fixed part and blocks only on one-way doors.

Precedence where inputs disagree: the user's decisions > measurements > review > revision 2.

| File | Holds | Status |
|---|---|---|
| This file | Overview, glossary, what is fixed, architecture, state machines, permissions, flows, segments and N1's acceptance, objections, open questions | Fixed, except sections 8 and 9.2 |
| [data.md](data.md) | Ownership and streams, the writer of every record, ids, transactions, packets, tables | **Fixed** |
| [inputs.md](inputs.md) | The four kinds of input, progress and result, order, void, the case table | **Fixed** |
| [chat.md](chat.md) | Channels and threads, recipients, delivery, the interface, who reads and posts | **Fixed** (its section 9: direction) |
| [runtime.md](runtime.md) | The agent runtime | Direction (N2, N3); tokens, models and commands **fixed** |
| [sync.md](sync.md) | Sync between machines, handover, emergency activation, upgrade | Direction (N5, N6) |
| [perf.md](perf.md) | The large data set, the tiers, how it is measured | Numbers fixed; measuring is direction (N4, N5) |
| [code.md](code.md) | A request's path, reactions, the division of the code | Fixed for N1's parts |
| [changes.md](changes.md) | What revision 3 did with decisions 25–41 and round 2's 24 findings | |

## 1. In one page

- **Project → intent.** No workspace, no unit, no Herdr, no terminal.
- **One manager per project**, always there on the page machine, for project-level things.
  **One team per intent**, whole on one machine at one site, organized by its teamlead.
  Workers come only from the teamlead's command.
- **The user makes projects and intents and nothing else directly.** The user steers through
  channels, gates and approvals, and may stop any turn and close any agent. The user writes
  on the page machine only.
- **Conversation is channels**: one per project, one per intent, a thread per task. An @
  says who is prompted; it never interrupts a running turn.
- **The product does not enforce workflow.** How many reviews, who reviews, whether a person
  confirms a merge: recorded and shown. What it enforces is mechanism: a delivery has a
  note; a line's close and a team's finish have a handoff.
- **Every machine has one database with everything in it.** Every row has one writer: the
  role "page machine" (the project stream) or one machine (its machine stream).
- **One way to sync**: the SQLite session extension's changesets, on one connection the page
  machine opens, either as increments or as the whole content of a stream. Any conflict
  stops; nothing is overwritten.
- **An input is one row and its receipt another.** Progress and result are two columns.
  What cannot be confirmed is reconciled by the system; one case is left to the user.
- **workriver starts and holds every agent**: a Rust sidecar per agent, on the local `claude`
  or `codex`. One kind of token, one entry.
- **One page machine at a time.** A handover makes the old one stop first. An emergency
  activation voids the old one's unsynced tail.
- **Code travels by git only.** A project worked on from several machines has a remote they
  all reach.
- **The switch to the new system is complete and direct.** Nothing reads the old data.

## 2. Glossary

One term per concept, used in every file.

| Term | Means | Table |
|---|---|---|
| machine | A computer running workriver | `machine` |
| page machine | The machine that serves the page now. In sync it is the hub; the owner value of its role is `hub` | `hub` |
| project stream (P) | The rows the page machine's role writes, and their packets | `packet` |
| machine stream (M) | The rows one machine writes, and their packets | `packet` |
| packet | One transaction's changeset in a stream | `packet` |
| whole content | Everything an owner currently owns, as one changeset at a watermark | — |
| project | A repository and its goal | `project` |
| site | A project's checkout on a machine: machine and directory | `site` |
| manager | A project's agent, facing the user | `agent` |
| intent | One piece of work done on its own | `intent` (the project's half), `team` (the execution half) |
| team | All agents carrying out one intent, at one site | `team` |
| teamlead | The team's leading agent | `agent` |
| worker | An agent a teamlead started with `workriver agent start` | `agent` |
| line | A branch within an intent and the tasks around it. Not a concept the user handles | `line` |
| task | One thing for one agent (implement, review, research), or a gate | `task` |
| gate | A task only the user can do | `task` |
| finding | A problem a review found; the teamlead accepts, rejects or defers it | `finding` |
| merge request | A teamlead's request to merge one pushed commit of a line | `merge_request`, `merge` |
| delivery note | The sentence a task is delivered with; a message in its thread | `message` |
| handoff | What a line's close and a team's finish must write; a message | `message` |
| channel | The project channel; an intent channel | `message`, `chat_order` |
| thread | A task's thread, the only kind | the same |
| recipient | Who a message is to be handed to | `chat_recipient` |
| input | What the user does on the page that takes effect on another machine's row: a channel message, a gate answer, an approval answer, an operation on an agent | each its table |
| receipt | The target machine's one row about an input: its progress and its result | each its table |
| approval | A harness's request that the user allow an operation | `approval` |
| delegate / supersede / split | Give an intent to a site / a new intent replaces an abandoned one / a new intent takes part of another | columns of `intent` |
| to-do | A manager's note of something unfinished in a project | `todo` |
| sidecar | The small process that holds one agent's process | — |
| daemon | The one process per machine that holds the main database | — |
| reaction | Code that reads the present state after a change and brings things in line | — |

## 3. What is fixed now and what is direction

### 3.1 Fixed now

Everything N1 builds, and every one-way door whichever segment builds on it:

- [data.md](data.md) whole; [inputs.md](inputs.md) whole; [chat.md](chat.md) sections 1–8.
- This file's sections 5 (state machines, `team finish`, `intent done`), 6 (permissions),
  9.1 (N1's acceptance).
- [runtime.md](runtime.md) sections 4.1, 9, 11, and the brief's contents in section 7. [code.md](code.md) sections 1, 2, 4.1 and
  N1's rows of 4.2 and 4.3. [perf.md](perf.md) section 3.

### 3.2 Direction

N2: the sidecar's details, recovery, close. N3: Claude. N4: the page. N5 and N6: the sync
exchange, handover, emergency activation, upgrade. Each is detailed and reviewed before it
starts. What these files say about them is revision 2 where it still holds, corrected by the
decisions, and not expanded.

### 3.3 The one-way doors

A one-way door is a decision later segments build on and could not undo without changing
tables or meanings. All are decided now.

| # | The decision | Where |
|---|---|---|
| 1 | Every synced row has an `owner`, `hub` or a machine id, that never changes; two kinds of stream | [data.md](data.md) §1 |
| 2 | Which stream each kind of record belongs to: by record, not by process | [data.md](data.md) §2 |
| 3 | No row is deleted through a stream; no foreign key across streams; a missing referred row is "not here yet" | [data.md](data.md) §1 |
| 4 | UUIDv7 text keys; full ids only at the command line and the API | [data.md](data.md) §3 |
| 5 | An agent's id is stable; `(agent, generation, turn)` and `(agent, generation, request)` name targets | [data.md](data.md) §3 |
| 6 | Order across machines is a stored integer from one machine (`ord`, `pos`), never ids or clocks | [data.md](data.md) §3 |
| 7 | One write connection; a session per transaction; one transaction, one stream, one packet | [data.md](data.md) §4 |
| 8 | Chat joins the caller's transaction | [data.md](data.md) §4, [chat.md](chat.md) §4 |
| 9 | The packet and progress tables; consecutive `seq` and the `prev` chain; packets kept only to be sent, no replay from 1, no history | [data.md](data.md) §5.1 |
| 10 | The check before a write and before an apply, the table's shape included; any conflict aborts | [data.md](data.md) §5.2, §5.3 |
| 11 | The whole content of a stream: same format and apply, replaces everything of that owner at a watermark | [data.md](data.md) §5.4 |
| 12 | Schema changes are free because versions must be equal to sync and every machine runs the same migration | [data.md](data.md) §5.5 |
| 13 | An input is a row in P with `ord` and its target machine; its receipt is one row in that machine's stream keyed by the input's id | [inputs.md](inputs.md) §1.1 |
| 14 | Progress and result are two columns, with these values | [inputs.md](inputs.md) §1.2 |
| 15 | Accept, act, confirm, record; every action carries its id; nothing is redone before reconciling | [inputs.md](inputs.md) §1.3, §1.4 |
| 16 | Inputs are taken up when project state is current and settled, in `ord` order; history triggers nothing | [inputs.md](inputs.md) §1.6 |
| 17 | The shape of chat: three places, no replies; recipients fixed when written, `owner` resolved at hand-over; delivery bound to a generation and turn; an ordering machine per channel | [chat.md](chat.md) §1–3 |
| 18 | Chat's interface and that only it reaches its tables | [chat.md](chat.md) §4 |
| 19 | The permission model: token → principal → `authorize(principal, action, object)`; no inheritance; reactions have their own principal; a blind worker's scope is one thread, for every way of reading | this file §6; [runtime.md](runtime.md) §4.1 |
| 20 | An intent is two rows: the project's half and the team's half | [data.md](data.md) §6 |
| 21 | Handoffs and delivery notes are messages written by their own command; rows hold only the id | [chat.md](chat.md) §7 |
| 22 | A receipt is honoured only from the machine its input names; an order row only from the ordering machine | [runtime.md](runtime.md) §4.2 |
| 23 | The sidecar never touches the main database; an agent's output is a file of its own, not synced | [runtime.md](runtime.md) §1, §3 |
| 24 | Every sidecar command with an effect carries an action id and can be asked about | [runtime.md](runtime.md) §2 |
| 25 | A reaction reads present state and is safe to repeat | [code.md](code.md) §2 |
| 26 | One owner per state; the store owns the mechanism, the domains own the tables; reads go through the owner | [code.md](code.md) §4.1 |
| 27 | Code travels by git only; workriver carries none | [sync.md](sync.md) §7 |
| 28 | Nothing for the old system's data | [data.md](data.md) §6.4 |

**Two-way doors** (changeable later without re-tabling): column and command names; display
numbers; thresholds (reminders, retention, the log's warning size); whether `worker_models`
is JSON or rows; the time columns a table carries; the split into modules; the page's
layout; the library that windows lists; how performance is scripted.

## 4. Architecture

```mermaid
flowchart TB
  human((User)) --> page[Browser page]

  subgraph hubm[Page machine H]
    direction TB
    page -- "HTTP + change stream" --> entryH
    subgraph nodeH[Daemon]
      direction TB
      entryH[Entry: token → principal → permission] --> modsH[projects / work / merges / inputs / chat / agents]
      modsH --> storeH[(Store: one write connection,<br/>a session per transaction;<br/>tables + packets of P and M_H)]
      storeH -. "change notices → reactions" .-> modsH
      syncH[sync: pull, push, forward]
      storeH -.-> syncH
    end
    modsH -- "starts" --> scM[Sidecar] -- "pipe" --> mgr[Manager, one per project]
    scM == "WebSocket" ==> entryH
    mgr -. "workriver commands" .-> entryH
  end

  subgraph bm[Machine B]
    direction TB
    subgraph nodeB[Daemon]
      direction TB
      entryB[Entry] --> modsB[work / inputs / chat / agents]
      modsB --> storeB[(Store: tables + packets of M_B)]
      storeB -. "change notices" .-> modsB
      syncB[sync: answers]
    end
    modsB -- "starts" --> scB1[Sidecar] -- "pipe" --> tlB[Teamlead]
    modsB -- "starts" --> scB2[Sidecar] -- "pipe" --> wB[Worker]
    scB1 == "WebSocket" ==> entryB
    scB2 == "WebSocket" ==> entryB
    tlB -. "workriver commands" .-> entryB
    wB -. "workriver commands" .-> entryB
    outB[(Output file per agent)]
    scB1 --> outB
  end

  subgraph cm[Machine C]
    nodeC[Daemon, sidecars, agents: as B]
  end

  syncH <== "one open connection (an ssh child):<br/>B says changed; H pulls M_B, pushes P and the others' streams" ==> syncB
  syncH <== "the same" ==> nodeC
  nodeH -- "other channels, on demand: attachments, output, diffs" --> nodeB
  tlB -- "git push" --> remote[(git remote)]
  mgr -- "git fetch, merge, push" --> remote
```

| Line | Means |
|---|---|
| Thin, solid | A request, a command, a start; sidecar to agent is the child's pipe |
| Thick | A connection that stays open |
| Dotted | An agent's `workriver` command, to its own machine only; the store's change notices |
| Between B and C | Nothing. Their data goes through the page machine |

## 5. State machines

### 5.1 Intent (project stream)

```mermaid
stateDiagram-v2
  [*] --> draft: the user or the manager makes it
  draft --> delegated: delegated to a site
  draft --> abandoned
  delegated --> done: intent done
  delegated --> abandoned: abandoned, or superseded
  done --> [*]
  abandoned --> [*]
```

- Superseding is one transaction on the page machine: the old intent `abandoned`, the new
  one made with `supersedes`.
- **`intent done`** — the manager or the user, on the page machine. Refused unless the
  intent's `team` row, as synced here, is `finished` and has its handoff. A draft cannot be
  done, only abandoned. Abandoning needs nothing.
- An intent's end state wins on the page whatever its team's row says.

### 5.2 Team (machine stream)

```mermaid
stateDiagram-v2
  [*] --> starting: the delegation arrives
  starting --> working: the teamlead is ready
  starting --> failed: it could not start; the reason is kept
  failed --> starting: start again
  working --> finished: team finish
  starting --> stopped: the intent is abandoned
  working --> stopped: the intent is abandoned
  failed --> stopped: the intent is abandoned
  finished --> [*]
  stopped --> [*]
```

**`workriver team finish --handoff-file F`** — the teamlead only, one transaction in its
machine's stream. Refused unless all hold:

1. Every task of the intent is `delivered`, `dropped` or `answered`. A gate `waiting` or
   `todo` refuses it.
2. Every line is `closed` or `dropped`.
3. No approval of the team's agents is `pending`.
4. Every worker of the intent is `closed`.
5. The handoff text is not empty.

Then it writes the handoff as a message into the project channel to the manager, stores its
id in `team.handoff_message_id`, and sets `finished`. Afterwards the teamlead is closed when
its turn ends, and nothing starts this team again.

`stopped` needs no condition and no handoff. Inputs that clean up (close, sweep) are still
taken for a stopped or finished team.

What the page shows for an intent is the first of these that holds:

| Shown | When |
|---|---|
| Abandoned / Done | `intent.abandoned` / `intent.done` |
| Draft | `intent.draft` |
| Version differs / Sync stopped | The connection to the team's machine failed the version check / a stream stopped |
| Offline | The connection to the team's machine is down; with the time of the last sync |
| Start failed | `team.failed`, with the reason and "start again" |
| Waiting to start | Delegated; no `team` row yet, or `starting` |
| **Needs you** | A gate `waiting`, an approval `pending`, or an unread message that @s the user |
| Stuck | The teamlead is `stopped`, `lost` or `closed` while the team is `working` |
| Waiting for quota | The teamlead is `waiting_quota` |
| Finished, with the manager | `team.finished`, the intent still `delegated` |
| Under way | `team.working` |

"Offline" comes before "needs you": while offline an answer cannot arrive.

### 5.3 Line

`open` → `closed` or `dropped`; `closed` → `open` by `line reopen` (a returned merge).
**`line close --handoff-file F`** writes the handoff into the intent channel to the manager
and stores its id. A merge is not a state of the line.

### 5.4 Task

```mermaid
stateDiagram-v2
  [*] --> todo
  todo --> doing: start
  doing --> delivered: deliver --note
  todo --> dropped
  doing --> dropped
  delivered --> [*]
  dropped --> [*]
```

- **`task deliver --note`** writes the note as a message in the task's thread to the
  teamlead and stores its id. Refused without a note. A review's delivery carries its
  findings (possibly none) and the commit it reviewed.
- A gate: `todo` → `waiting` (every task it comes after is delivered) → `answered` (the
  user's answer); the teamlead may drop it at any time. When a task it waits on was dropped,
  the workflow marks the gate "its predecessor was dropped"; the teamlead deals with it.
- A blind review: until delivered, its agent reaches its own task and thread only.
- Review rounds are counted and shown. There is no limit.

### 5.5 Finding

`open` → `accepted` (it may lead to a fix task) / `rejected` / `deferred`. Only the teamlead
decides. When unsure it @s the user in the task's thread and decides from the answer; when
it must block, it makes a gate.

### 5.6 Merge

```mermaid
stateDiagram-v2
  [*] --> requested: the teamlead, for one pushed commit of a closed line
  requested --> withdrawn: the teamlead
  requested --> queued: the manager
  queued --> merged: the manager merged that commit
  queued --> returned: the manager, with the reason
  merged --> [*]
  returned --> [*]
  withdrawn --> [*]
```

- **`merge request`** is refused unless the line is `closed` (so it has a handoff). Nothing
  else is required.
- The requesting side's state is in `merge_request` (the team's machine); the handling
  side's in `merge` (P). Neither copies the other.
- **A merge request is bound to a commit.** `merge.request_sha` is the commit the manager
  saw; `merged_sha` and `how` (fast-forward, merge commit, other) are what resulted. A branch
  that moved is a new request.
- Before merging the manager reads the request as synced; a withdrawal already here stops
  it. A withdrawal that arrives after `merged` is shown "withdrawn too late".
- `merge done` is keyed by the request: run again after a crash, it records once. The
  manager verifies the result in git; what it cannot verify it does not record, and the
  request stays `queued`.
- **The product refuses no merge request for lack of review.** The request shows, as they
  are: the review tasks **of this line** whose `reviewed_sha` is this commit; findings of
  this line by state (`open`, and `accepted` whose fix task is not delivered, count as
  unhandled); the model the implementation and each review ran on.

## 6. Permissions

The entry turns a token into a principal ([runtime.md](runtime.md) section 4.1). Then one
function decides: `authorize(principal, action, object)`, from one table in code (`access`).
Every route, every command and every reaction goes through it. **Containing gives no
right**: containment only says whether an object is in a principal's range; what may be done
to each kind of object is written out.

| Principal | Range |
|---|---|
| The user | Everything. Writes on the page machine only |
| Manager | Its project |
| Teamlead | Its intent |
| Worker | In its intent, what the table says. "Its task" is one whose `agent_id` it is |
| Blind worker | A worker holding an undelivered blind review: that task and its thread, nothing else |
| Sidecar | `/api/sidecar` for its agent and generation |
| Peer | `/api/peer`: sync and fetch, as [sync.md](sync.md) section 1 allows each side |
| workriver itself | The reactions' principal: only what its column says |

"—" is refused.

| Object · action | User | Manager | Teamlead | Worker | Blind worker | workriver itself |
|---|---|---|---|---|---|---|
| Project · make, edit, archive, start its manager again | ✓ | — | — | — | — | — |
| Machine · register, remove; set ssh routes | ✓ | — | — | — | — | — |
| Site · register, remove | ✓ | ✓ | — | — | — | — |
| Site · change the approval mode | ✓ | — | — | — | — | — |
| Page machine · hand over, activate in an emergency | ✓ | — | — | — | — | — |
| Projects, machines, sites, harnesses and quota · read | ✓ | ✓ | ✓ | ✓ | — | — |
| Intent · make, edit, rank, set its models | ✓ | ✓ | — | — | — | — |
| Intent · delegate, start again, done | ✓ | ✓ | — | — | — | — |
| Intent · abandon, supersede, split | ✓ | ✓ | — | — | — | — |
| Intent · read | ✓ | Its project's | Its own; the one it supersedes or was split from | Its own | — | — |
| To-do · read, write | ✓ | ✓ | — | — | — | — |
| Team · make, change state | — | — | — | — | — | On a delegation, an abandonment, a start-again |
| Team · finish | — | — | ✓ | — | — | — |
| Line · make, edit, close, reopen, drop | — | — | ✓ | — | — | — |
| Line · read | ✓ | ✓ | ✓ | ✓ | — | — |
| Task · make, edit, assign, drop | — | — | ✓ | — | — | — |
| Task · start, deliver, add evidence, add a note | — | — | ✓ | Its tasks | Its blind task | — |
| Task · read (text, delivery, evidence, findings) | ✓ | ✓ | ✓ | ✓ | Its blind task only | — |
| Finding · decide | — | — | ✓ | — | — | — |
| Gate · answer; ask to void the answer | ✓ | — | — | — | — | — |
| Gate · write the receipt, complete the gate | — | — | — | — | — | Handling the answer |
| Merge request · make, withdraw | — | — | ✓ | — | — | — |
| Merge · queue, record, return | ✓ | ✓ | — | — | — | — |
| Channel and thread · read, post | [chat.md](chat.md) section 5 | | | | | Post system messages; write order rows and deliveries |
| Approval · answer; ask to void the answer | ✓ | — | — | — | — | — |
| Approval · write the request, the receipt, settle it | — | — | — | — | — | From the sidecar's events; handling the answer |
| Agent · start a worker (within the intent's models) | — | — | Its intent | — | — | — |
| Agent · start and recover a manager or a teamlead | — | — | — | — | — | With the page service; on a delegation; when the process died and it was not closed |
| Agent · stop a turn, close | ✓ any agent, as an input | — | Its intent's workers, locally | — | — | Carrying out the user's input; closing an abandoned or finished team's agents |
| Agent · resume a stopped worker | — | — | Its intent's workers | — | — | — |
| Agent · read state | ✓ | Its project | Its intent | Its intent | — | — |
| Agent · read output | ✓ | — | Its intent's workers | — | — | — |
| Leftover processes · list | ✓ | — | Its intent's | — | — | — |
| Leftover processes · end | ✓ as an input | — | — | — | — | Carrying out the user's input |
| Attachment · add | ✓ | ✓ | ✓ | ✓ | In its thread | — |
| Attachment, code diff · read | ✓ | Its project's | Its intent's | Its intent's | **Attachments of its thread only; no diff through workriver** | — |
| Brief · read | — | Its own | Its own | Its own | Its task's text and its thread only | — |
| Reminder · write | — | — | — | — | — | ✓ |
| Machine load · read | ✓ | ✓ | — | — | — | — |
| Harness · probe; run the behaviour test | ✓ | — | — | — | — | Probes at its start |

Notes:

- **One function computes what a blind worker reaches**, and every read path uses it: lists,
  direct reads, deliveries, attachments, diffs, the brief, and the references inside a card.
  An id it happens to know (a task's, an attachment's hash) gives it nothing. What it reviews
  is named in its task's text by the teamlead; it reads the code with git in its own
  directory, which is not workriver's to permit.
- A principal's range is read from the database at each call, inside the writing
  transaction for a write. The check "may it" and the check "is the object still in that
  state" cannot be separated by another write.
- Agents hold no subscriptions; only the user's page does.
- The user does not make or edit tasks, lines or findings; the user tells the teamlead.
- Not guarded: someone of the same account editing the database file, or reading another's
  environment or token.

## 7. Flows

### 7.1 A request, to a merge

```mermaid
sequenceDiagram
  actor U as User
  participant M as Manager (page machine H)
  participant H as H's database
  participant B as B's database
  participant T as Teamlead (machine B)
  participant W as Worker (machine B)
  U->>H: says what is wanted, in the project channel
  H->>M: handed to the manager
  M->>H: makes the intent, delegates it to a site on B (the note carries the project's rules)
  H-->>B: P is pushed
  B->>T: reaction: the team row, the teamlead starts, first prompt = guide + brief
  T->>B: lines, tasks, agent start, @worker in the task's thread
  W->>B: @teamlead with a question, task deliver --note
  T->>B: a review task, findings, decisions, a fix
  T->>B: a gate
  B-->>H: M(B) is pulled, the intent shows "needs you"
  U->>H: answers the gate (an input)
  H-->>B: pushed
  B->>T: accepted and applied in one transaction, the receipt, @teamlead in the thread
  T->>T: git push
  T->>B: line close --handoff-file, merge request (branch, commit)
  B-->>H: pulled
  M->>M: git fetch, merges that commit, pushes
  M->>H: merge done
  H-->>B: pushed, @teamlead in the intent channel
  T->>B: team finish --handoff-file (into the project channel, to the manager)
  B-->>H: pulled
  M->>H: intent done, tells the user in the project channel
```

A push that is held back (the site asks, or a hook of the project) is an ordinary approval.

### 7.2 Other flows

- **Offline and back**: [inputs.md](inputs.md) sections 4.3 and 4.4.
- **Supersede**: one transaction abandons X and makes Y; Y's brief has what had synced of X;
  when X's machine returns, project-level state is settled first, so X's team stops before
  any of its waiting inputs is looked at, and those are then "not accepted: the intent is
  abandoned".
- **Split**: the product records `split_from` and nothing more. That the old team should let
  go of the part before the new team starts is how the mechanism is used, written in the
  manager's guide as a consequence of the commands, not checked.
- **Stuck**: a worker stopped or idle → the idle reminders and the teamlead; a teamlead
  stopped → recovered by workriver unless closed; quota → shown, nothing done; a machine
  offline → shown, the user decides to wait or supersede.
- **Handover, emergency activation, upgrade**: [sync.md](sync.md) sections 5 and 6.

## 8. The page (direction, N4)

- **Sidebar**: project → intent. Intents under way only; ended ones behind "ended". An
  intent's row: display number, title, its machine, its state (5.2). "Needs you" stands out,
  sorts first, carries the unread count.
- **Middle**: a project shows its channel and its intents in rank order. An intent shows the
  workflow (a lane per line, tasks as nodes, gates and merge requests on the lane) over its
  channel.
- **In a channel**: messages; cards for delivery, handoff, gate, approval, merge; the marks
  of [chat.md](chat.md) section 3.2; long messages as summaries.
- **A task**: its detail and its thread; code diff and attachments load when opened.
- **An agent**: its live output, its state, what it really runs, "stop turn" (no question
  asked) and "close" (asked once).
- **Machine page**: machines and their versions (one that differs from the page machine's is
  marked and not synced); connection and sync state; sites and approval modes; per harness
  the executable, its version, the last version that passed the behaviour test, "not tested"
  or the failure; quota as last seen; load; leftover processes in three kinds; output files'
  sizes with a warning above about 10 GB; inputs lost in an emergency activation that had
  taken effect; handover.
- Every object's id can be copied.

## 9. Segments

Each has its own branch and its own review, and runs on its own at its end. Reviews use
[code.md](code.md) section 5. Performance items are placed by [perf.md](perf.md) section 6.

### 9.1 N1 — the store, the domains, chat, inputs, permissions, the command line. FIXED

One machine. No agent runtime, no sync, no page. What stands in for them:

- **Agents are scripts.** The test harness gets real tokens for them through the real entry;
  the production binary has no notion of a test credential.
- **The runtime is a stand-in** behind the `agents` module's own functions: it "starts" an
  agent by writing its row, "hands over" a message by recording the action id, and can be
  told to confirm, to stay silent, or to die. It keeps action ids as a sidecar would.
- **Merges are recorded only**: `merge done` takes a commit id the script made up.
- **Two streams on one machine**: P and M(this machine). A second machine's stream is
  produced by a second data directory and carried over by a test helper that calls the
  store's build and apply functions directly; the connection is N5's.

Acceptance, all through the real binary and command line:

**Store**

1. The review's SQLite probe as Rust tests: same schema; a table missing or with fewer
   columns is **refused by the shape check** (the extension alone would report success); a
   stale old value conflicts and aborts; two transactions in a row give two packets with one
   transaction's changes each; after a rollback the next packet is clean; the first local
   write after an apply holds only its own changes.
2. A read connection cannot write. A transaction that touches two streams rolls back. A
   changeset with a `DELETE`, a changed `owner` or a changed key is refused. A transaction
   that changes no synced row makes no packet.
3. An increment: a repeat is skipped; a gap is refused; the same `seq` with another `id`
   stops; `packet.schema` unequal to the local version is refused.
4. A whole content: built at a watermark while writes go on, it agrees with its watermark;
   applied to a copy with stale and extra rows of that owner, the copy equals the source;
   increments continue from the watermark; a machine refuses the whole content of its own
   stream.
5. A migration: two copies migrated apart are equal row for row; after it the packets are
   gone and the progress stands.

**Writer matrix** ([data.md](data.md) section 2)

6. One case per row of the matrix, each asserting the packet's stream. Among them: the
   manager posting in the channel of an intent that runs on the page machine (P), and its
   order row (M of that machine, a second transaction); a teamlead's handoff into the
   project channel (M) and its order row (P).

**Domains**

7. The whole path: a project, a site, an intent, a delegation, the team, lines, tasks, a
   question and its answer in a thread, a delivery, a review, the three decisions of a
   finding, a fix, a gate, a line's close, a merge request, a merge, the team's finish, the
   intent done.
8. Mechanism refusals: a delivery without a note; a line's close and a team's finish without
   a handoff; a merge request on an open line; `team finish` with a waiting gate, with an
   open task, with a pending approval, with a live worker; `intent done` before the team is
   finished; no command accepts an existing message's id as a handoff.
9. Recorded, not refused: a merge request with no review is accepted and shows "no review of
   this commit"; a review on the implementer's model is accepted and shown; a review of
   another line with the same commit is not counted.
10. Models: `agent start` outside the intent's range is refused at the command; inside, it
    starts; the agent's row shows what was named and what it reports it runs.
11. Superseding is one packet. After `team finish` nothing starts that team again.

**Chat**

12. Recipients: the user with and without @; an agent with and without @; `owner` resolved
    at hand-over; a named agent never replaced; duplicates removed.
13. Delivery and turns: idle → handed at once; busy → held, "not delivered: busy", handed
    when idle, never interrupting; a turn's end settles only the delivery it names; two
    turns of one generation in a row; a post from the command line inside the turn makes it
    `answered`; a turn the harness started settles nothing; the end and the hand-over
    arriving in the other order.
14. The interface: a message, its recipients and the pointer in the caller's row commit or
    roll back together (a kill before commit leaves none of them); `next_for` returns one;
    a long message comes as a summary and `full` returns it whole.
15. Counts come from the indexes of [perf.md](perf.md) section 3 (the query plans are
    asserted).

**Inputs**

16. **Every cell of the case table** ([inputs.md](inputs.md) section 4), with the stand-in
    runtime and the second data directory. For each: the two columns' values, and what the
    read call for the page returns.
17. Order: inputs of the four kinds written interleaved are accepted in `ord` order; with
    the project stream not current, none is taken up; an abandonment written before them is
    settled first; a held message does not block a stop, a close or an approval answer.
18. A kill at each boundary of 1.3 (before the accept commits, after it, after the action
    was handed on, before the record): after restart there is one receipt, the right one, and
    the stand-in saw each action id once.

**Permissions**

19. For every row of section 6, hand-written allowed and refused cases through the real
    entry.
20. Counter-cases: another intent of the same project; another's task in the same intent;
    a teamlead reading or posting in the project channel; a worker starting an agent.
21. The blind worker: through a list, a direct read by a known id, a delivery of an @
    elsewhere, an attachment by its hash, a diff, the brief, a card's reference — nothing
    but its task and thread. A worker given a blind task after ordinary ones loses the rest
    at once; after delivering it has them back.
22. Tokens: an ended generation's token is refused with the reason; with `WORKRIVER_TOKEN`
    set and refused, the command line does not fall back to the user's.

**Brief and performance**

23. `workriver brief` for the three roles holds what [runtime.md](runtime.md) section 7
    lists; a blind worker's holds only its task and thread.
24. [perf.md](perf.md): the generator; the write half of item 20; section 3's indexes and
    curves.

### 9.2 The later segments (direction)

Each gets its own detailed design and review before it starts.

| Segment | Builds | Its acceptance will at least cover |
|---|---|---|
| N2 | The sidecar and its protocol, the Codex adapter, close and sweep, recovery, the idle reminders, quota | The protocol's language-neutral tests; the case table's sidecar cells for real; connection lost against process dead; a daemon restart that stops no agent and applies no event twice; close wins over recovery; a kill at each boundary; leftovers in three kinds, checked again before a signal; a project made while the page runs gets its manager |
| N3 | The Claude adapter, the behaviour test, PATH | What N0 did not test (the approval card's full options, structured answers, two approvals at once, a late answer with input open, stop on 2.1.330, the `WNOWAIT` close); the classifier's two forms; no MCP configuration in the arguments; the message echo that confirms a hand-over |
| N4 | The page | Every user action; the cards and marks; first, the 10,000-message channel with `react-virtuoso`; its performance items |
| N5 | The connection, the exchange, fetching, registering machines | A new machine by whole content; three machines; version mismatch stops sync only; a failed check, a conflict, a gap, a lost packet each show what they are; the abnormal disconnects; one connection for notices and data under load; pairing against a wrong target; its performance items |
| N6 | Offline, supersede, split, handover, emergency activation, upgrade | The case table's offline, handover and emergency cells for real; a handover killed at each step; an emergency activation and the old machine's return; an upgrade with one machine offline across it; everything measured once more |

**The end**: N6 passes — from a request to a delegation, the work, a gate and a merge on two
machines, with a machine going offline and returning.

## 10. Consequences that remain

These follow from the decisions and cannot be designed away.

1. The user's answer takes effect only when it has synced to the team's machine.
2. A team cut off stops at its first approval or gate until it is connected again.
3. An intent's channel is ordered by the team's machine: while that machine is offline what
   the user says there waits at the end; before delegation the channel cannot be used.
4. Long-term rules live in the page machine's memriver and do not move with the page.
5. A project without a common git remote works on one machine only.
6. An emergency activation loses the old page machine's unsynced tail without a trace of
   its content; only receipts of what had already taken effect remain. If the old machine
   was in fact in use, two machines wrote and merged.
7. Every machine holds everything. Packets are trimmed, rows are not.
8. Commands and commit trailers use UUIDs.
9. A machine on another version does not sync; when the page machine is upgraded first,
   every team is "not delivered" until its machine is upgraded too.
10. After a remote machine reboots its team is gone until its daemon is started.
11. A Claude handshake that passes does not show that approvals, stop or resume work; only
    the behaviour test does, and the user runs it.
12. There is no history of a row: packets are deleted once everyone has them.

## 11. Objections

What I find wrong, contradictory, impossible or unverified in the inputs, and what this
revision does about it. Nothing is changed silently.

1. **The task says "decisions 25–42"; it lists 25 to 41.** I worked from the 17 listed. If a
   decision 42 exists, it is not in this revision.
2. **Decision 38 says "cannot be confirmed" disappears by itself. For an approval answer
   whose agent died, it can only disappear into "not accepted: the target is gone"**, after
   the receipt had said `accepted`. So progress may go `accepted` → `unconfirmed` →
   `not_accepted`. The alternative, a result such as "ended with the agent", would put a
   non-result into the result column. I chose the first.
3. **"A message was handed to the agent" needs a confirmation from the harness** (decision
   38: "was the message echoed"). For Claude this design relies on
   `--replay-user-messages`; for Codex on the answer to `turn/start`. Neither was measured by
   N0. If a harness gives none, the fallback is "the turn that prompt started was seen to
   begin". N2 and N3 must verify it; it is an assumption today.
4. **Decision 40's whole content needs a deletion**, against "rows are never deleted": the
   receiver removes its copy of that owner's rows before applying. It is local, not
   captured, in one transaction with the apply, and written as the one exception
   ([data.md](data.md) section 5.4).
5. **Decision 39 makes every cell an acceptance case; in N1 the cells with a sidecar, a
   second machine, a handover or an emergency cannot be real.** N1 runs them with a stand-in
   runtime and a second data directory; N2, N5 and N6 run them again for real (section 9).
6. **Decision 25 lets the user close any agent; revision 2 recovered managers and teamleads
   by themselves.** Close must win, or a closed agent would come back. So a closed manager or
   teamlead stays closed until the user starts it again; I added that action
   (`start-again`), and dropped revision 2's user-side "resume". (Open question 2.)
7. **Decision 26 says the range is set "when the intent is made or delegated".** I also let
   the manager or the user change `worker_models` later: with a quota exhausted the range is
   the only lever left, since nothing switches by itself (decision 28). (Open question 1.)
8. **Decision 29 asks me to judge the "merge" reminder.** It is workflow, and dropped: it
   nudges the manager to record a merge that git could not show. Nothing of a resource
   depends on it.
9. **Decision 36 says "no mark as to-do"; the `todo` table stays.** They are different
   things: `todo` is the manager's own list of unfinished project matters, which the
   handover relies on. The user has no "mark as to-do".
10. **Decision 34 gives `react-virtuoso` 4.18.24 as checked.** I did not check the version
    or the licence myself.
11. **Round 2's P2-8 and decision 20**: whether a directory is *this project's* checkout
    cannot be judged without an identity for a repository, and comparing remote URLs refuses
    the same repository under another URL. This revision checks only "exists and is a git
    checkout"; the user's registration is the link.
12. **Round 2's P3-2**: the manager's reply before a stop or a handover has no protocol now;
    it is prompted once and the stop goes on. A to-do the manager did not write is lost with
    its session's memory. That is the cost of not building a confirmation protocol.
13. **Decision 30 with decision 40**: upgrading the page machine first cuts every team off
    from the user until its machine is upgraded. It is consistent, and worth knowing before
    an upgrade (section 10, item 9).
14. **One connection for notices and data** is still unmeasured (the probe had two). It is
    direction, to be verified in N5; if it fails, a second connection changes no table.

## 12. Open questions for the user

| # | Question | Recommendation |
|---|---|---|
| 1 | May an intent's worker model range be changed after the intent is delegated? | Yes, by the manager or the user. `agent start` checks the range as it stands then. Without it a team whose only allowed model is out of quota can do nothing but wait |
| 2 | A manager or teamlead the user closed stays closed until the user starts it again. Is that right, rather than recovering by itself? | Yes. Otherwise "close" does not close |
| 3 | An approval answer whose agent died before confirming is shown as "not accepted: the agent is gone", though it had been accepted. Acceptable wording? | Yes. The agent asks again after recovery if it still needs it |
| 4 | Is there a decision 42? | If so, send it; it is not in this revision |

## 13. Changes in revision 3

[changes.md](changes.md): each of decisions 25–41 and each of round 2's 24 findings, what
was done and where.

## 14. What was checked for this revision

- Read in full: round 2's review with its probe; the task's decisions; the present
  `server/delivery/reminders.rs` and the merge reminder in `server/app/progress.rs`
  (thresholds today: 10 minutes for a stalled task, 30 for an idle worker, 24 hours for a
  ready unit).
- Taken from the review's probe, not re-run: one session per transaction; a table the
  extension cannot match is skipped silently.
- **Not verified**: that `--replay-user-messages` gives the echo this design uses; the
  `rusqlite` feature set's build needs (as the task stated them); any line of a Rust sidecar;
  reading a process's environment on Linux; one connection for notices and data;
  `react-virtuoso`'s version and licence.
- No model was run. The running service was not touched. The Mermaid blocks were parsed with
  the mermaid already in the repository.
