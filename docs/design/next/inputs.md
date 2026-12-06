# next, revision 3.5: the user's inputs

**Status: FIXED NOW.** The main document is [README.md](README.md).

An **input** is something the user does on the page that must take effect on a row another
side owns. There are four kinds: a channel message, a gate answer, an approval answer, an
operation on an agent. Each has its own table and target. They share the shape of
section 1.

**Three of the four are sent to an agent** (a message, an approval answer, a stop or a
close). How such a thing goes from written to dealt with is defined once, in
[delivery.md](delivery.md), for the user's and for everybody else's; this file does not
repeat it. What is this file's own: the input rows, the gate answer, the sweep, the
request an answer answers, what a close's arrival does, and the case table.

## 1. The shared shape

This file says where a row is stored as the SQLite backend stores it: "the project stream",
"a machine stream", `owner`, "packet". In the terms of the storage ports
([code.md](code.md) section 4.5) a transaction is a unit of work; "in the project stream"
is a unit opened for the page machine's side, "in a machine stream" one opened for that
machine. `inputs`' logic uses those terms and names no stream.

### 1.1 One row for the input, one row for what became of it **[one-way]**

1. The page machine writes the input as one row in the project stream, in a transaction of
   its own (one input, one packet).
2. It reaches the side it names, by sync or at once.
3. That side writes one row whose key is the input's id and `owner`:

| The input | Is it sent to an agent | The other row |
|---|---|---|
| A message | Yes | A **delivery** ([delivery.md](delivery.md)) |
| An approval answer | Yes | A delivery, kind `answer` |
| A stop, a close | Yes | A delivery, kind `stop` or `close` |
| A gate answer | No: it completes a task | A **receipt**, `gate_receipt` (2.2) |
| A sweep | No: the machine's daemon ends processes | A receipt, `order_receipt` (2.4) |

4. That row syncs back.

Every input carries: **[one-way]**

| Column | |
|---|---|
| `ord` INTEGER | The order the user wrote inputs in. Taken from the `counter` row of P in the input's own transaction (`inputs`' own table and port method, `next_ord`); one counter for the four kinds; it goes with the role. Ids and clocks are not used |
| The side it names | For a gate answer, an approval answer, an operation: `machine_id`, the owner of the target row as the page machine sees it. For a message: `recipient_side`, `hub` when the recipient is the manager, else the team's machine ([chat.md](chat.md) section 2) |
| `order_no` INTEGER | On what is sent to an agent: the order number, computed once in the writing transaction ([delivery.md](delivery.md) section 6). A close 100, a stop 200, an answer 300, the user's message 1000. A gate answer and a sweep have none |
| `void_at?` | The user's request to take it back (1.5) |

- **Only a row whose `owner` is the side the input names is read.**
- Every such row carries the input's id and the exact target it acted on.

### 1.2 What the page shows: five words **[one-way]**

| The page | A delivery ([delivery.md](delivery.md) section 1) | A receipt (a gate answer, a sweep) |
|---|---|---|
| **not delivered** (with why, when known: the machine is offline; its place in the line and how long it has waited; the reason of a `moot`) | no row; `unclaimed`; `waiting`; `moot` | no receipt |
| **in progress** | `handed`; `taken` | `accepted` (a sweep only) |
| **took effect** (an approval's answer reads "answered: <option>": the answer's exchange with the harness is complete (for a reply: its write is done), or the harness said the request is over; nothing of what came of it, sidecar.md 5.5) | `effect` | `confirmed`, with the result |
| **did not take effect**, with the reason | `no_effect` | `not_accepted` |
| **cannot be confirmed** (rare) | `unknown` | — |

`taken_back` is shown as "taken back". No state has a Resend
([delivery.md](delivery.md) section 11).

**A receipt has two columns**, and only a gate answer and a sweep have a receipt:

| `progress` | `reason` | Means |
|---|---|---|
| (no receipt) | | The side has not taken it up |
| `not_accepted` | a code | The side looked and will not act. `result` is empty |
| `accepted` | | A sweep only: the daemon is carrying it out |
| `confirmed` | | The action happened; `result` says how |

| Kind | Result |
|---|---|
| Gate answer | `pass` / `fail` |
| Sweep | per process: `ended` / `alive` / `unverifiable` |

After `accepted` a receipt never becomes `not_accepted`.

**A receipt's reason codes.** A delivery's reasons are in
[delivery.md](delivery.md) section 4.1.

| Code | When | The page says | The user |
|---|---|---|---|
| `no_target` | No such gate on this side | "it is not there" | Nothing |
| `intent_abandoned` | The intent is abandoned, or gone from P; the team is stopped | "the intent is abandoned" | Nothing |
| `voided` | `void_at` is set | "taken back" | Nothing |
| `already_answered` | The gate has its answer | "answered by another answer" | Nothing |
| `not_waiting` | The gate is dropped or not waiting yet | "the gate is not waiting" | Nothing |

### 1.3 What is done, and by whom **[one-way]**

- **A gate answer** has no effect outside the database: the side checks the gate and
  completes it in one transaction, with the receipt (2.2).
- **A sweep** is carried out by the machine's daemon: the receipt `accepted`, the signals,
  then `confirmed` with each process's outcome.
- **What is sent to an agent** follows [delivery.md](delivery.md), whole: the side gives it
  a row when it arrives; the agent's sidecar takes; the side commits `handed` and gives it;
  the sidecar acts and reports; the side writes the state. **No handler here hands
  anything, waits for an agent, or looks at an agent's state.**

**An action id does not prove an effect.** The action id is the delivery's `thing_id` (for
a message with the recipient's code, [sidecar.md](sidecar.md) section 3.4). Per action id
the sidecar keeps, durably, **how far its own act went**. That is evidence, not the
delivery's state:

| The sidecar's record | Written |
|---|---|
| `accepted` | When the request is read |
| `possibly_issued` | **Before** it writes to the harness (the mark) |
| `done` + outcome | When the harness's own confirmation is in, or when the sidecar knows nothing will be written |

- **A sidecar acts once per action id.** A request it is given again (`owed` after a
  reconnect) is answered from the record: the recorded outcome, or nothing while its own
  write still awaits confirmation.
- A sidecar is one process for one generation ([sidecar.md](sidecar.md) section 1). When
  it is gone its generation is dead, and what was handed to it is settled from its file
  ([delivery.md](delivery.md) section 5.2). Nothing that may have been written is given
  to a later generation; a message that provably was not written waits again (row 14a,
  the user's decision 119).
- What the daemon itself carries out is one attempt as well: one worker ever passes an
  action's `possibly_issued` ([sidecar.md](sidecar.md) 6.0, B4). A sweep cut short sends
  nothing more under its id; it is done with the outcome written beside its mark
  ("interrupted"), and who still wants the effect asks under a new id, which reads the
  machine afresh. The close of a generation known dead is asked again under its action id
  and answered from that record ([delivery.md](delivery.md) section 9).
- Three things are kept apart everywhere: an attempt to write; an effect observed outside;
  not knowing.

### 1.4 After a failure

- **A delivery**: [delivery.md](delivery.md), rows 10, 12, 17, 19 and section 5.2. In
  short: what waits, waits; what was handed is repeated to the same sidecar and answered
  from its file; what was handed to a dead generation is settled from its file before the
  agent starts again.
- **A sweep**: a recorded outcome is kept. One that was cut short sends nothing more: it
  is done with the outcome written beside its mark, each entry it was about to signal
  `unverifiable`, "interrupted: it may have been signalled" (the user reads the list
  again). One never begun runs on the list it was first asked with: each named process is checked
  again (pid, start time, boot, marker, account) at the signal, by how it was found and
  what the machine shows then ([sidecar.md](sidecar.md) 6.4), and only one that still matches is
  signalled; per process `ended` / `alive` / `unverifiable`, the last with its reason
  (`superseded`: the agent was started again since the entry was listed, for an entry
  whose right depends on that: one found by the second marker, or a harness its sidecar
  left. One found by the exact marker of a generation that is not the present one is
  ended whenever it still shows that marker).
- **A gate answer**: one transaction, whole or not at all.

**What the user sent and did not get through** (an end `no_effect`, `unknown` or `moot`)
shows its state, and the user is told by one system message that @s the user (the user's
decision 125; [delivery.md](delivery.md) section 10).

**A thing that is gone.** When P was replaced and a delivery's thing is no longer there:
a waiting delivery is `moot`, `input_lost`; one in progress ends by its evidence as any
other. An effect that already happened stands (4.11).

**Resending is not done** ([delivery.md](delivery.md) section 11; the user's decision
113).

### 1.5 Taking back

- The user may ask to take an input back. The page machine sets `void_at` on its own row.
  This is a request. A message has one recipient, so it is all or nothing.
- **The side that keeps it decides**, in its own database. A delivery: `taken_back` when it
  is unclaimed, waiting or not arrived; unchanged when it was handed
  ([delivery.md](delivery.md) section 4.2). A gate answer or a sweep: `not_accepted`,
  `voided`, when `void_at` is seen before it is taken up; else it runs to its end.
- The page shows "take-back requested" until the row says which it was, and "came too
  late: it was already handed" when it was.
- **The page has the button for a waiting message only** (the user's decision 111). For
  the other inputs the rule stands and nothing offers it now.

### 1.6 The gate that releases effects, and the order **[one-way]**

One predicate, **project state is current**, on every machine. `sync` answers it and
`node` hands it to `inputs` and `work` as a yes or no; the conditions below are the SQLite
backend's and none of them is in a port:

- On a machine that is not the page machine: the present session with the page machine is
  authenticated as the machine that holds the highest page machine number this machine
  remembers; the project stream here was written under that same number and machine; its
  apply is not stopped; this copy is based on the present schema; and its progress equals
  the head that session reported **last**. A session error or a change of the peer's
  identity clears it.
- On the page machine: its page service is running, and the newest `hub` row it has applied
  is the highest number it remembers and names itself ([sync.md](sync.md) section 5).

**It holds back everything new that comes from the project stream**: the arrival of an
input (a message written in P included), and starting a team from a delegation, also at
the daemon's start.

**It does not hold back**: a team's own messages and work, and the arrival of a message
written in a machine stream; handing what has already arrived; recovering the teamlead of
a working team; settling what is in progress; cleaning up.

When it holds, in this order:

1. **Project-level state is settled first**, in a transaction of its own: an abandoned
   intent's team, and the team of an intent that is no longer in P, is stopped. **Settled
   means the team's row is `stopped`: that commit is the cut-off** between "arrived
   before" and "moot after".
2. **Inputs arrive in `ord` order**, one at a time, whichever kind. The rule for picking
   is "this input names my side and has no row of mine". A gate answer and a sweep are
   taken up there and then. Everything else gets its delivery row and its arrival number
   ([delivery.md](delivery.md) section 4.1), and that is all arrival does.

**Arrival waits for no agent.** It asks nothing about whether an agent is free, running or
connected. Which delivery an agent gets next is decided when its sidecar takes, by the two
numbers. So nothing can block this queue, and a stop, a close and an answer never stand
behind a message.

Rows that arrive as history trigger nothing by arriving ([code.md](code.md) section 2).

### 1.7 When the target is on the page machine

The same path without sync. A gate receipt or a sweep's receipt for something that runs on
the page machine is in M(page machine). A delivery to a manager is in P; one to a teamlead
or a worker on the page machine is in M(page machine). In every case the row is a second
transaction after the input's.

## 2. The four kinds

### 2.1 Channel message

[chat.md](chat.md). The input is the `message` row; what became of it is its delivery. A
message whose recipient is the user has no delivery.

### 2.2 Gate answer

**`gate_answer`** (P): `task_id`, `machine_id`, `ord`, `result`: `pass` / `fail`, `text?`
(required for `fail`), `void_at?`.

**`gate_receipt`** (M) — key: `answer_id`, `owner`. `task_id`, `progress`, `reason?`,
`result?`.

Accepted when: the gate is `waiting`, the team is `working`, `void_at` is empty. Then in the
same transaction: `task.state = answered`, `task.result`, `task.answer_id`; a message in the
task's thread to the teamlead (a system message: order number 1000); the receipt
`confirmed`. All or nothing.

Not accepted: `already_answered`, `not_waiting`, `intent_abandoned`, `voided`, `no_target`.

### 2.3 Approval answer

**`approval`** (M, the request) — key: `id`; `agent_id`, `generation`, `request` name it and
are unique with `owner`. `turn?`, `source?`, `kind`, `summary`, `why?`, `why_kind?`,
`shape`: `options` / `form`, `state`: `pending` / `settled`,
`settled_how?`: `answered` / `withdrawn` / `gone`.

**`approval_answer`** (P): `approval_id`, `machine_id`, `ord`, `order_no` (300), `option?`
or `answer?`, `void_at?`.

An answer is a delivery of kind `answer` ([delivery.md](delivery.md)); there is no
`approval_receipt`. Its object is the request: `(agent, generation, request)`.

- **Refused when it is written**, on the page machine: an option that is not offered, or an
  answer that does not fit the form. A request's shape never changes, so this needs no
  other machine, and no delivery exists.
- **At arrival**: the request is `pending` and the agent is still that generation, or the
  delivery is `moot` (`request_ended`, `agent_restarted`, `no_target`; `already_answered`
  when the request was answered).
- **One answer in progress per request.** A second answer waits. It is `moot`,
  `already_answered`, when the request ends with the first written to it, and is handed
  in its turn when the first ended otherwise and the request is still open.
- It fits whenever its request is open, whatever else the agent does: also in the middle
  of a turn, and when the harness is blocked on it.
- **The request stays `pending` until the sidecar reports it settled**: `answered`
  (its answer's exchange with the harness is complete: for a reply, the write is done),
  `withdrawn` or `gone`. The card closes by that report, never by the answer's
  delivery alone.
- **So a request is over when it is answered, not when the harness has finished with
  the answer**, and everything that reads "a pending request" stops reading it then:
  the agent is no longer `blocked` and may get its idle reminder
  ([runtime.md](runtime.md) section 6), `team finish` and `intent done` are no longer
  refused for it, a finished team's teamlead may be closed, and the card folds, all
  while what was approved may still run. This is earlier than a design that waited
  for a later frame of the harness, and it is meant (decision 169: what follows an
  answer is the agent's output). Two cases hold it across the layers (sidecar.md
  14.1.3, "the last request, across the layers"): the last pending request of an
  intent releases these at its answer's `outcome`; with another request still
  pending, each of them is still held back until that one is settled.
- **A request opened by a turn that was already running when its team finished is still a
  request**: it is opened, shown and answered as any other, and blocks `intent done` until
  it settles. A notice of a new request for a generation that is closed is dropped.
- No timeout, with the one exception below (a `denied` request). workriver never answers
  for the user. An agent never answers for another.
- **Two kinds that are not an approval of an operation use this same request and answer** ([sidecar.md](sidecar.md) section 5.5; the user's decisions 91, 92 and 100).
  A **`question`**: the model asks the user; `shape` is `form` and the answer is
  `answer`; it has no rule of its own. A **`denied`**: an automatic review denied an
  action and the user may approve one retry; `shape` is `options` with the one option
  `approve_retry`. It goes the same path as every approval and has one rule of its own,
  a time limit:
  - A `denied` request waits for nobody: its agent is not `blocked` by it and goes on.
  - **It is `pending` for at most its time limit** (1 minute in the first version; the
    sidecar's constant and the sidecar's timer, counted from the request's own time).
    Unanswered at the limit, the sidecar settles it and reports it as it reports a
    request the harness withdrew: `settled`, `withdrawn`. Nothing is written to the
    harness, no answer row is written for the user, and no code is added. That row, a
    `denied` request settled `withdrawn` with no answer, is the record "declined"; the
    page says "not approved in time: recorded as declined". This side has no clock on
    it: while the sidecar cannot be heard, the request stays `pending` here as any
    request of a `lost` agent does.
  - **While it is `pending` it is a pending approval in every rule that reads one, with
    no exception by kind**: it is under "needs you" and posted to the user; its agent
    gets no idle reminder ([runtime.md](runtime.md) section 6); `team finish` is refused;
    a finished team's teamlead is not closed ([permissions.md](permissions.md) X3);
    `intent done` is refused ([README.md](README.md) 9.1 items 9 and 11). Each lasts at
    most the limit and ends without anybody's click.
  - An answer after the limit is like any answer to a request that ended: `moot`,
    `request_ended`, at arrival or while it waits; one handed and read by the sidecar
    after the limit is reported "not written" and is `moot` the same way. An answer the
    sidecar wrote before the limit is not cut off by it.
  - Its `effect` means what every answer's does: the approval was written as a call,
    and Codex's reply to that call ended the request. **The card
    does not show what came of the retry** (a stated limit of decision 92, whose words
    were that it would): no field ties a later command to the click, so the retry, if
    the agent makes one, is a new command in its output and nothing on the card.
  - **The page's sentences for a `denied` card are the general ones of an answer**, but
    one, chosen by the request's `kind` (the i18n dictionaries only): ended at its limit
    with no answer it reads "not approved in time: recorded as declined". sidecar.md 5.5.
  - **For every answer to an approval or a question** `effect` means that the answer's
    exchange with the harness is complete (for a reply: its write is done), or that the
    harness said the request is over, and the page says
    "answered: <option>". **workriver does not verify what the harness did with an
    answer** (the user's decision 169): that is seen in the agent's output and in what
    it delivers. Which state an answer ends in,
    by its write mark and the harness's word, at the time or from the file after a crash, is
    sidecar.md 5.5's table of the answer; **the request's state is read apart, from its own
    settlement** (the second table there). The rows of section 4 below are those two tables.

  Every cell of section 4 holds for both kinds as written; the limit is one more way a
  request ends `withdrawn`.

### 2.4 Operation on an agent

The user may stop any agent's current turn and close any agent. Closing leftover processes
is the user's alone. A teamlead does the first two to its own workers with a local command.

**A stop and a close are deliveries** ([delivery.md](delivery.md)): order numbers 200 and
100, so they are handed before any message that waits. A stop fits while the turn it names
runs; a close always fits. **With no sidecar connected a stop waits, and a close waits
unless the generation is known dead: then the daemon carries it out.** A teamlead's
command writes its delivery row itself (`origin` `local`) in the command's own unit, and
answers from it at once. **That row is what says a close of that generation arrived**:
while a close of (agent, generation) is `waiting`, `handed` or `effect` on the keeper's side,
the other deliveries of the agent have no object ([delivery.md](delivery.md) B1). There is no
fence beside it (the manager's decision from the base rules, 2026-12-03; [README](README.md)
3.4): a close that waits can be taken back (`taken_back`), and with the last such close the
agent is no longer closed.

**A sweep is not a delivery.** It names processes, not an agent's sidecar; the machine's
daemon carries it out and writes `order_receipt`.

**`agent_order`** (P)

| Column | |
|---|---|
| `kind` | `stop` / `close` / `sweep` |
| `machine_id`, `ord`, `void_at?` | |
| `order_no?` | 200 for a stop, 100 for a close; none for a sweep |
| `agent_id?`, `generation?` | **Required for `stop` and `close`**: the generation the user saw |
| `turn?` | **Required for `stop`** |
| `processes?` | **Required for `sweep`, not empty**: the list the page showed, each entry whole as the machine gave it ([sidecar.md](sidecar.md) 6.3): pid, start time, boot, how it was found (one field with two forms: the marker read, as `name=value`, or the record its maker wrote, `harness.json`; the second has no marker and needs none), as what it was listed, its agent, whether the list marked it as the sidecar, and the fence (the number the machine's `launch.json` gave when it was listed; attribution and fence are read as one fact). There is no "all". The entry is what gives the right to end the process, so the order carries it unchanged into the receipt and the machine's action record; one without these is `unverifiable` |

**`order_receipt`** (M) — **a sweep's only.** Key: `order_id`, `owner`. The list as named,
`progress`, `reason?`, `result?`, `detail?`.

What arrival does with each ([delivery.md](delivery.md) section 4.1):

| Kind | At arrival | Otherwise |
|---|---|---|
| `stop` | The agent is that generation and the row records no end of that turn: `waiting` (also while the row is `lost`, `starting` or `waiting_quota`: those say nothing of the turn, and the stop is handed when a binding takes it) | `moot`: `no_target` (no such agent here, or a turn above the row's), `agent_restarted`, `agent_closed` (a close arrived for it, or it is closed), `turn_ended` **only from an end the row records**: a later turn, that turn's end (`agent.ended_turn`, which a lost connection does not erase), or the generation known dead. The first that applies, in the order of [delivery.md](delivery.md) section 4.1 |
| `close` | The agent exists on this machine and **is that generation** (**including while it is `starting`**): `waiting`; its row records its intent's `start_try` (`closed_try`). Already closed: `effect`, from the recorded outcome | `moot`: `no_target`; `agent_restarted` when it has moved to a newer generation: the user never saw that one, and a stale close never changes it |
| `sweep` | Taken up always; it acts only on the processes it names | Each is checked again at the signal |

**A close of an agent that is starting waits as a row** (the user's
decision 86, replacing decision 80: the code `agent_starting` is gone and the page does
not disable Close), for the user's close (W29) and a teamlead's close of a worker (T16)
alike. Its row says it arrived. It is handed when its generation binds, first in what
is owed, and the sidecar closes at once, writing no prompt; for one that never connects
the launch deadline fails the launch and the daemon carries the close out
([delivery.md](delivery.md) section 9). A close names an existing generation. A launch already
under way runs to its outcome. A start request saved before the user's close does not
count, by the rule below.

**A close counts from the moment it arrives, and its delivery row is all that says so.** In
the unit that gives it its row:

- the row records `closed_try`: the start counter of its intent, or of its project for a
  manager, as it stands then; who closed is the row's sender;
- a manager's close row is in P (the project side keeps a manager's deliveries), so it moves
  with the role; nothing else is written of it.

From then on (the agent row's `closed_generation` and `close_outcome` are written only when
the close is accounted for):

- Recovery leaves that agent alone.
- The same tuple (agent, generation) is carried by the close as handed and checked again
  when its outcome is recorded.
- Every other waiting delivery of that agent ends in the same unit, and a role's message
  goes back to its role ([delivery.md](delivery.md), row 9).
- **What the user closed, only the user starts again**, and only by a start request of the
  user newer than the close: `intent.human_try` above `closed_try` (for a manager,
  `project.start_try` above the `closed_try` of the user's close row that stands, read from
  the rows each time: a close taken back leaves nothing behind). A start request saved before the close
  does not count. The manager's `intent start-again` is refused for a teamlead the user
  closed.
- **The user's close counts over one that is not the user's.** When workriver's or an
  agent's close of that generation waits or was handed and is not yet accounted for, the
  user's close gets its row too, with the counter as it stands then; who closed is read as
  the user's (the user's close row first, one read over all of them), its `closed_try` that
  row's. The close is carried
  out once, and every close of that generation takes effect from its one outcome.
- **Nothing starts the agent while its close is not accounted for**: a new generation is claimed only
  after the close is accounted for, and a start request that arrives meanwhile is kept, not
  used up ([runtime.md](runtime.md) section 12.4).
- An agent that died by itself is recovered as before. A manager stopped because the page
  service stopped was closed by workriver, not by the user: it starts with the service.
- While a teamlead is closed its intent shows it; the workers may finish and deliver what
  they hold.

**After a team is `finished` or `stopped`** nothing spawns or resumes for it
([README.md](README.md) section 5.2 lists what still goes through).

A close that took effect, and a stop that took effect, leave a message in the agent's place
([chat.md](chat.md) section 7); the close's message says what is left when something is.
A stop that is `moot` and a sweep leave none. The page asks once before a close and not
before a stop.

## 3. What is not an input

- Abandoning, superseding, splitting, delegating an intent, starting again: these change the
  `intent` or `project` row itself.
- A merge: the manager writes the order and the turn (`merge`); the team writes the result
  (`merge_result`).
- The user's view of a finding, a request to the teamlead: said in a channel.
- "Detect again" and the behaviour test on the machine page: a call to that machine
  ([permissions.md](permissions.md) section 7).

## 4. The case table

Four kinds × thirteen situations: 52 cells. Each cell is an acceptance case: a fixture with
the precondition named, and assertions on the delivery's state and reason (for a gate
answer and a sweep: the receipt's two columns), what the page's read call returns, the
effects counted on the stand-in, and what the user can do. N1 runs it with a stand-in
runtime and a second data directory; the segment named in [README.md](README.md) section 9
runs it again for real.

"H" is the page machine, "B" the team's machine. "Operation" covers stop, close and sweep,
each stated. States are those of [delivery.md](delivery.md) section 3; "row n" is a row of
its section 4. The page's column uses the five words of 1.2.

### 4.1 Online, the agent between turns

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `waiting` → `handed` → `effect`, at the harness's echo or at the model's first output after it, whichever comes first. At that turn's end `reply`: `answered`, `not_answered` (only with a complete window) or `ended` | "not delivered", "in progress", "took effect"; at the turn's end nothing, or "read, not answered" | Gives the row at arrival and says `more`. The sidecar takes with `free`; the side commits `handed` and gives it; the sidecar writes one prompt under the action id and reports. The user's message with no @ goes to the channel's owner | Nothing |
| Gate answer | Receipt `confirmed`, `pass` or `fail`, in one transaction | The gate card with the answer; this "needs you" clears | Completes the gate, posts to the teamlead, writes the receipt, all or nothing | Nothing |
| Approval answer | `waiting` → `handed` → `effect` | "not delivered", "in progress", then "answered: <option>" and the card closed. The card stays open until its request is settled | The request is in the sidecar's `open`, so the answer fits. The sidecar writes it once; when the harness says the request is over the answer is `effect` and the request settled `answered`, in one step | Nothing |
| Operation | **Stop**: no turn runs: `moot`, `turn_ended`, at arrival; no message. **Close**: `waiting` → `handed` → `effect`, with a message that says what is left when something is. **Sweep**: receipt `confirmed`, each process's outcome; no message | Stop: "not delivered: that turn has ended". Close: "in progress", then "took effect" and what is left | Stop: nothing is handed. Close: its row at arrival is what says it arrived; the sidecar closes that generation. Sweep: checks each named process at the signal | After a close that left processes: sweeps what is listed |

### 4.2 A turn is running

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `waiting`. Nothing was given to the sidecar | "not delivered", its place in the line and how long it has waited | The sidecar takes with `free: false`: no message fits. When the turn ends it takes again, and the waiting delivery with the smallest order number is handed | Takes it back; or "stop turn" |
| Gate answer | Receipt `confirmed`, `pass` or `fail` | The gate answered. Its notice to the teamlead: "not delivered", waiting | The gate does not wait for anyone; the notice is a message of level 1 and waits its turn | Nothing |
| Approval answer | `waiting` → `handed` → `effect` | "in progress", then closed | An answer fits whenever its request is open, also in the middle of a turn | Nothing |
| Operation | **Stop**: `waiting` → `handed` → `effect` when the turn's end names this stop or it was the only one issued for that turn; written, and the turn ended another way: `no_effect`, `ended_otherwise` (decision 120); not written because the turn had ended: `moot`, `turn_ended`. **Close**: `waiting` → `handed` → `effect`; handed before a stop that waits with it. **Sweep**: `confirmed`, per process, whatever the turn does | "in progress", then the outcome | Stop: `more`, `take`, `handed`, then the sidecar interrupts that exact turn. It is handed only once the harness has named that turn; given earlier (the message written and not yet answered) it stays `waiting` until then, and settles no message (decision 137, [delivery.md](delivery.md) section 7). The message in progress: output seen stays `effect`; `taken` with none: `no_effect`, `stopped`. Close: ends the turn, closes; what was in progress ends by [delivery.md](delivery.md) section 8 | After the stop the agent takes what waits; a message the user writes then is level 1 and comes next |

### 4.3 The agent's machine offline

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | No row: it has not arrived | At the end of the channel, "not delivered: B offline" | Keeps it in P; no effect anywhere | Nothing; or takes it back |
| Gate answer | No receipt; the gate stays `waiting` | The gate waiting, the answer "not delivered: B offline" | Keeps it in P | Nothing |
| Approval answer | No row; the request stays `pending` | The card open, the answer "not delivered: B offline" | Keeps it in P. The agent waits; no timeout | Nothing |
| Operation | No row, for stop, close and sweep | "not delivered: B offline" | Keeps it in P; nothing is signalled. A close is not carried out by any other machine | Nothing |

### 4.4 Catching up after a reconnect

Several inputs wait. B applies P to the head H reported last, settles project-level state,
then lets the inputs arrive by `ord`. Each gets its row and its arrival number then. What
is handed first is decided afterwards, by the order numbers.

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Each: `waiting`, then as 4.1 or 4.2; `moot`, `intent_abandoned`, when the intent was abandoned meanwhile | Each message's own state | Arrival in `ord`. For one agent: a close first, then a stop, then answers, then messages by level and arrival number | Nothing |
| Gate answer | `confirmed` with `pass`/`fail`; or `not_accepted` with its code, result empty | Each answer's own outcome | Checks the gate as it is now | Reads a refusal's reason |
| Approval answer | `waiting` → `effect`; `moot`, `already_answered`, when the request was answered meanwhile; `moot`, `request_ended`, when it was withdrawn or its agent restarted | The outcome; a card already closed stays closed | Checks the request as it is now, once, at arrival | Nothing; a new card appears if the harness asks again |
| Operation | **Stop**: the turn still runs → as 4.2; it is over → `moot`, `turn_ended`. **Close**: the agent is that generation → as 4.1, and every message that arrived before it for that agent and still waits is `moot`, `agent_closed`; already closed → `effect`; **moved on → `moot`, `agent_restarted`**. **Sweep**: `confirmed`, each named process's outcome | The outcome; for `agent_restarted`: "not delivered: the agent restarted since; look at it as it is now" | Compares the named turn and generation with the present ones; signals only named processes that still match | After `agent_restarted`: closes the present generation if still wanted |

### 4.5 The target is gone

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `moot` at arrival. To a named agent with a close arrived: `agent_closed`. To a named worker whose team is stopped: `intent_abandoned`. To an agent that never was on that side: `no_target`. To the owner of a stopped team: `intent_abandoned`. **To a role with no holder: `unclaimed`, not moot** | "not delivered" with the reason. The message stays in the channel | Does not pass it to anyone else. Its sender learns of it ([delivery.md](delivery.md) section 10) | @ someone else, or nothing |
| Gate answer | `not_accepted`: `already_answered`, `not_waiting`, `intent_abandoned`, `no_target`. Result empty | "did not take effect" with the reason | Nothing | Nothing |
| Approval answer | `moot`: the request was answered: `already_answered`. Withdrawn, or its agent restarted or closed: `request_ended`. No such request: `no_target` | "not delivered: …"; the card is already closed | Nothing | Nothing |
| Operation | **Stop**: `moot`: the agent closed → `agent_closed`; restarted → `agent_restarted`; the turn over → `turn_ended`; unknown → `no_target`. **Close**: already closed → `effect` at arrival (row 6c); newer generation → `moot`, `agent_restarted`; unknown → `moot`, `no_target`. **Sweep**: `confirmed`; a named process that is gone is `ended`, one that no longer matches is not signalled and is `unverifiable` | The outcome or the reason | Signals nothing that does not match exactly | Nothing; or acts on the present generation |

### 4.6 A take-back racing the hand

The page shows "take-back requested" until the row says which it was. The button exists
for a waiting message only (1.5); the other rows are the rule.

**The take-back is seen while it waits, or at arrival**

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `taken_back` (rows 4, 6b, 8) | "taken back", the message struck through | No prompt; nothing more. No notice to anybody | Nothing |
| Gate answer | `not_accepted`, `voided`; the gate still `waiting`, nothing of it changed | "taken back"; the gate still needs the user | No effect | Answers again when ready |
| Approval answer | `taken_back`; the request still `pending` | "taken back"; the card still open | Nothing written | Answers again |
| Operation | **Stop**: `taken_back`. **Close**: a close cannot be taken back; it is carried out. **Sweep**: `not_accepted`, `voided` | "taken back"; for a close "it cannot be taken back" | Nothing signalled for the stop and the sweep | Starts the agent again if the close was unwanted |

**It was already handed**

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Unchanged (row 20): `handed` or `taken`, then whatever its end is | "came too late: it was already handed", then that message's own state | Carries the delivery on by the ordinary rows | Writes a new message if the effect is unwanted; or stops the turn |
| Gate answer | `confirmed`, the result stands (the gate was completed in the same transaction) | "came too late: the gate was answered" | Nothing more | Tells the teamlead |
| Approval answer | Runs on: `effect`, or its other end | "came too late", then that outcome | Carries the answer on | Nothing |
| Operation | Stop: on to `effect` or `moot`. Sweep: on to its per-process outcome | "came too late", then the outcome | Carries the operation on | Nothing |

### 4.7 The agent's machine's daemon restarts

While it is down nothing is handed, a stop and a close included. The sidecar kept running
and kept noting. After the restart nothing new from P arrives until project state is
current again; what has arrived is handed as soon as the sidecar connects and takes.

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Not arrived: no row, then as 4.1. `waiting`: unchanged, with its numbers (row 10). `handed` or `taken`: unchanged (row 19); at the reconnect `owed` names it and the sidecar reports from its file: the echo or the first output → `effect`. One prompt in all. **Committed `handed` and never given** (the daemon died between the commit and the frame): `owed` gives it now, and the sidecar writes it, also when a turn runs by then (decision 116); on a harness whose adapter writes no prompt while one is outstanding it is "not written", `in_progress`, and waits again (delivery.md section 5) | "not delivered", or "in progress" then the outcome | Settles from the sidecar's reports, by position | Nothing |
| Gate answer | None, or `confirmed`; never in between | As before the restart | One transaction: whole or not at all; an untaken answer is taken up when project state is current | Nothing |
| Approval answer | `waiting`: unchanged. `handed`: `owed` names it; the sidecar answers from its record, by sidecar.md 5.5's table of the answer (an outcome it recorded → that outcome: answered → `effect`, refused → `no_effect`, in doubt → `unknown`; not written and the request ended → `moot`, `request_ended`; written, no outcome yet → stays `handed`). The request is read apart, from its own `settled` row | "in progress", then the outcome; **the card is open while its request has no `settled` row, and no longer**; how the request was settled (`answered`, `withdrawn`, `gone`) is its own row and is read from it, not from the answer's outcome (sidecar.md 5.5, the request's table) | Settles from the record and the open requests | Nothing; a new card appears if needed |
| Operation | **Stop**: `waiting` waits for the reconnect, then as 4.2; `handed`: the sidecar interrupted or not, and reports. **Close**: `waiting` or `handed`: handed again in `owed`, first; a recorded outcome is kept. **Sweep**: a recorded outcome is kept; one cut short is done with the outcome written beside its mark, "interrupted", nothing sent; one never begun runs on the list it was first asked with, and a process whose identity changed is not signalled and is `unverifiable` | "in progress", then the outcome | Nothing is carried out by the daemon for a living sidecar | Nothing |

### 4.8 The harness dies under its sidecar

The sidecar survives its harness long enough to report. It reports every delivery it holds
in progress before `state stopped`, then releases its lock and exits
([runtime.md](runtime.md) section 12.3). A sidecar that dies too is 4.9.

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `handed`, never written → back to `waiting` (row 14a). Written, neither echo nor output → `unknown`. The echo or the output was seen → `effect` already. `waiting`: unchanged; it is handed to the next generation | "not delivered" (it waits); or "cannot be confirmed" with the agent's present state and its output since | Hands nothing again that may have been written. Its sender learns of it ([delivery.md](delivery.md) section 10) | Looks at the output; writes again or not |
| Gate answer | Unchanged | No change | No sidecar is involved in a gate | Nothing |
| Approval answer | **What the sidecar recorded is applied first** (sidecar.md 5.5's table of the answer, read from the file): an outcome it recorded stands. With no recorded outcome: `handed`, not written → `moot`, `request_ended`; written → `unknown`; **the file unreadable or gone → `unknown`, never "not written"**. `waiting` → `moot`, `request_ended` (row 9). **The request, apart**: its own `settled` row as it says (`answered`, `withdrawn`, `gone`); with none, `settled`, `gone` | The recorded outcome's words (for `effect`: "answered: <option>"); "not delivered: the agent restarted and the request ended with it"; or "cannot be confirmed" | Never decides from "the request is not there" alone whether the answer was written | Nothing; a new card appears if needed |
| Operation | **Stop**: `waiting`, or `handed` and never written → `moot`, `turn_ended`; written, and the turn's end not known → `unknown` (decision 121). **Close**: `waiting` → the daemon's own hand, `handed` (row 18), then the sweep, then `effect` (row 18a); `handed` → the sidecar's own `closed`, or row 18a when it is gone. **Sweep**: unchanged | The outcome | The close's row stays, so recovery does not bring a closed agent back | Sweeps what is left |

### 4.9 The sidecar and the harness are both gone

The generation is known dead ([runtime.md](runtime.md) section 12.2). **Before the next
generation is claimed**, what was handed to the dead one is settled from its file
([delivery.md](delivery.md) section 5.2).

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `waiting`: unchanged, with its numbers; it is handed to the agent's next generation. A role's message stays with the holder that crashed. `unclaimed`: unchanged. **`handed` or `taken`: it never moves to another agent, and to another generation only when the file shows it was never written.** From the file: the reports not yet applied are applied first; then no mark → back to `waiting` (row 14a); the mark, and neither the echo nor the first output → `unknown`; either of them → `effect`. **A file that cannot be read, or is gone: `unknown`; the agent is started all the same** | "not delivered"; or "cannot be confirmed", with the agent's present state and its output since it recovered | Recovers a manager or teamlead that died by itself (a worker: its teamlead decides; one the user closed: nobody). Hands nothing again. Its sender learns of it ([delivery.md](delivery.md) section 10) | Looks at the output; writes again or not |
| Gate answer | Unchanged | No change | Nothing | Nothing |
| Approval answer | `waiting` → `moot`, `request_ended`. `handed`, by sidecar.md 5.5's table of the answer read from the file, **what is recorded first**: an outcome the sidecar recorded stands (answered → `effect`; refused → `no_effect`; in doubt → `unknown`); no outcome and the mark → `unknown`; neither, in a readable file → `moot`, `request_ended`; **the file unreadable or gone → `unknown`**. **The request is read apart, from its own `settled` row, whatever the answer's outcome**: `answered`, `withdrawn` or `gone` as recorded ; with no such row, `gone` | For `effect`: "answered: <option>"; "did not take effect: the harness refused it"; "not delivered: the agent restarted and the request ended with it"; or "cannot be confirmed" | Marks gone only a request that has no `settled` row; a recorded settlement stands (sidecar.md 5.5, the request's table) | Nothing; a new card appears if the recovered agent asks again |
| Operation | **Stop**: `waiting`, or the file shows it was never written → `moot`, `turn_ended`; written with the turn's end not in the file, or a file that cannot be read → `unknown` (decision 121). **Close**: `waiting` → `handed` by the daemon's own hand (row 18); `handed` → **the daemon carries it out**: ends what the generation left, then `effect` (row 18a), with any leftover processes in `agent.close_outcome`. A recorded outcome is kept. **Sweep**: the captured list only; `confirmed`, per process | The outcome; leftovers listed | Close: the close's row stays, so recovery does not bring that agent back | Sweeps what is left |

### 4.10 The page machine is switched (the previous service stopped)

The user stopped the page service on A and ran `workriver serve` on B. B took A's final
project stream and A's own stream before serving ([sync.md](sync.md) section 5.1). **Every
row that exists is kept as it is.** The deliveries to a manager are in P, which B now
writes: B is their keeper. A clean stop closed A's managers after their turns; a killed
service can leave deliveries `handed` or `taken`.

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | To a team: unchanged. To A's manager, already at an end in P: unchanged. **To `manager` (the role)**: `unclaimed`, or `waiting` for A's manager → back to `unclaimed` with its arrival number (row 9: the holder was replaced), then claimed for B's manager (row 3). **To A's manager by name: never B's manager**; `moot`, `agent_closed`. **Left `handed` or `taken` by a killed service: B ends it `unknown` (row 17a).** B cannot read A's file, so it claims neither "not written" nor "took effect" | On B, each message's own state | A's facts come from A's own stream; nothing is guessed. What B ended `unknown`: its sender learns of it ([delivery.md](delivery.md) section 10) | Writes again or not. To reach the manager by name: @ the new one |
| Gate answer | Unchanged: existing receipts stand; an outstanding answer is taken up by the team's machine whichever machine wrote P | On B, the same state as on A | Receipts flow to B | Nothing |
| Approval answer | For a team's agent: unchanged. For a request of A's manager: an end stands; a waiting one is `moot`, `request_ended`; one left `handed`: `unknown` | The outcome | A marks its closed managers' requests gone | Nothing |
| Operation | For a team's agent: unchanged. For A's manager: an end stands; a waiting stop is `moot`; a waiting close takes effect from A's recorded close. For a teamlead or worker on A: A keeps it and answers as any machine does | The outcome | A manager the user had closed stays closed on B (the user's close row is in P) | Nothing |

While no page service runs anywhere, no input can be written.

### 4.11 Emergency activation

A cannot be reached. The user confirmed on B. B continues P from its own watermark; **what A
wrote after it is void**. No compensation, no lookup, no list.

**The input was in the voided tail**

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | On B: no message, no row. On a team machine that had it: `waiting` → `moot`, `input_lost`; in progress → it ends by its evidence as any other; at an end → that row stays in its stream, with no message to belong to | Nothing: the message is not there | Hands nothing for it. The turn it may have started is not undone | Writes it again if still wanted |
| Gate answer | On B: none. On the team machine: not acted on → gone, the gate still `waiting`; acted on → the gate stays `answered`, its receipt stays, its answer is gone | The gate as it is: waiting, or answered with no answer to show | Nothing | Answers again if the gate still waits |
| Approval answer | On B: none. On the agent's machine: `waiting` → `moot`, `input_lost`; in progress → ends by its evidence; taken by the harness → stays. **The request is whatever the sidecar says it is**: nothing is assumed | The card open only if the request is still `pending` | Hands nothing for it | Answers again if the card is open |
| Operation | On B: none, and no new row appears. On the agent's machine: `waiting` stop → `moot`, `input_lost`; **a close keeps its row and is carried out** (it had arrived); done → the agent stays stopped or closed, the row stays in its stream | The agent as it is | No replay | Starts the agent again if that close is unwanted |

**The input had synced before the watermark**

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | To a team: as it was; one not arrived goes through the ordinary gate. **To `manager`, where A's delivery row was in the voided tail: it arrives on B as new and B's manager is handed it** (a second effect; nothing shows the first) | Its state on B | Gives it a row as a message that has none | Nothing; this is accepted |
| Gate answer | As it was; an outstanding one is taken up by the ordinary gate | Its state | Nothing special; nothing is retried for a vanished input | Nothing |
| Approval answer | As it was | Its state | Nothing special | Nothing |
| Operation | As it was | Its state | Nothing special | Nothing |

When A returns it sees the higher number, stops its page service, drops its tail and takes P
whole.

### 4.12 Arriving twice

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | One delivery row per message on the side it names; a second arrival finds it, whatever state it is in. Nothing that may have been written is handed again | Nothing new | A repeated packet is skipped by `seq` and `id`; one prompt effect in all | Nothing |
| Gate answer | The same answer twice: unchanged. Two different answers: the first by `ord` `confirmed`; the second `not_accepted`, `already_answered` | Both, each with its outcome | Nothing more | Nothing |
| Approval answer | The same answer twice: unchanged; **one answer effect** on the harness. Two different answers: the first by arrival is handed; the second waits, then `moot`, `already_answered`, when the request ends with the first written to it | Both, each with its outcome | One answer in progress per request | Nothing |
| Operation | One row. No new target is ever touched. Two closes of one generation: one is carried out and both take effect from its one outcome. A sweep asked again under its id sends nothing: it is answered from its record, or ended as interrupted (B4) | Nothing new | The row's key and the action id | Nothing |

### 4.13 Out of order

Under one page machine P is applied in order and the gate of 1.6 is closed until it is
complete, so a lower `ord` cannot arrive after a higher one. What does happen:

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | A delivery that arrives late with a smaller order number is handed before those that wait, and never before the one in progress. Equal order numbers go by arrival number. After an emergency the `ord` and project-channel `pos` numbers of the voided tail are used again; ids keep them apart | The channel in `pos` order; a waiting message's place in the line. A read or mark-read carrying another page machine (its number **and** its machine) is refused and the page reloads | Picks "names my side, no row of mine" in `ord` every time, and hands by the two numbers | Nothing |
| Gate answer | Checked against the gate as it is: `confirmed` with its result, or `not_accepted` with its code and no result | Its outcome | The same picking | Nothing |
| Approval answer | Each names its request. For a pending request: 4.1. For one answered: `moot`, `already_answered`; ended: `moot`, `request_ended`. Two for one request: 4.12 | Its outcome | The same picking | Nothing |
| Operation | A stop then a close of the same generation: both wait; the close is handed first (100 before 200); the stop is `moot`, `agent_closed`, in the close's arriving unit if it still waited, or `moot`, `turn_ended`, if it was handed. A close then a stop: the stop is `moot`, `agent_closed`, at arrival. A close of G after the agent reached G+1: `moot`, `agent_restarted` | Its outcome | The same picking | Nothing; or closes the present generation |
