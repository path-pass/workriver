# next: the user's inputs

**Status: FIXED NOW.** The main document is [README.md](README.md).

An **input** is something the user does on the page that acts on a task or an agent.
There are four kinds: a channel message, a gate answer, an approval answer, an
operation on an agent. Each has its own table and target. They share the shape of
section 1.

**Three of the four are sent to an agent** (a message, an approval answer, a stop or a
close). How such a thing goes from written to dealt with is defined once, in
[delivery.md](delivery.md), for the user's and for everybody else's; this file does not
repeat it. What is this file's own: the input rows, the gate answer, the sweep, the
request an answer answers, what a close does when it is written, and the case table.

## 1. The shared shape

**Every row here is written by the data service** ([services.md](services.md) S1), and an
input and what became of it are written in one unit: nothing arrives later.

### 1.1 One row for the input, one row for what became of it **[one-way]**

| The input | Is it sent to an agent | The other row |
|---|---|---|
| A message | Yes | A **delivery** ([delivery.md](delivery.md)) |
| An approval answer | Yes | A delivery, kind `answer` |
| A stop, a close | Yes | A delivery, kind `stop` or `close` |
| A gate answer | No: it completes a task | A **receipt**, `gate_receipt` (2.2) |
| A sweep | No: the machine's service ends processes | A receipt, `order_receipt` (2.4) |

Every input carries: **[one-way]**

| Column | |
|---|---|
| The machine it names | For a gate answer, an approval answer, an operation: `machine_id`, the machine of the target |
| `order_no` INTEGER | On what is sent to an agent: the order number, computed once in the writing transaction ([delivery.md](delivery.md) section 6). A close 100, a stop 200, an answer 300, the user's message 1000. A gate answer and a sweep have none |
| `void_at?` | A message only: the user's request to take it back (1.5) |

- Every such row carries the input's id and the exact target it acted on.

### 1.2 What the page shows: five words **[one-way]**

| The page | A delivery ([delivery.md](delivery.md) section 1) | A receipt (a gate answer, a sweep) |
|---|---|---|
| **not delivered** (with why, when known: the machine is cut off; its place in the line and how long it has waited; the reason of a `moot`) | `unclaimed`; `waiting`; `moot` | A sweep whose machine has not taken it up |
| **in progress** | `handed` | `accepted` (a sweep only) |
| **took effect** (an approval's answer reads "answered: <option>": the answer's exchange with the harness is complete (for a reply: its write is done), or the harness said the request is over; nothing of what came of it, sidecar.md 5.5) | `effect` | `confirmed`, with the result |
| **did not take effect**, with the reason | `no_effect` | `not_accepted` |
| **cannot be confirmed** (rare) | `unknown` | — |

`taken_back` is shown as "taken back". Nothing is sent again.

**A receipt has two columns**, and only a gate answer and a sweep have a receipt:

| `progress` | `reason` | Means |
|---|---|---|
| `not_accepted` | a code | It was checked and nothing is done. `result` is empty |
| `accepted` | | A sweep only: the machine's service is carrying it out, or is owed it |
| `confirmed` | | The action happened; `result` says how |

| Kind | Result |
|---|---|
| Gate answer | `pass` / `fail` |
| Sweep | per process: `ended` / `alive` / `unverifiable` |

After `accepted` a receipt never becomes `not_accepted`.

**A receipt's reason codes.** A delivery's reasons are in
[delivery.md](delivery.md) section 4.1 ("Why a delivery is `moot`").

| Code | When | The page says | The user |
|---|---|---|---|
| `no_target` | No such gate | "it is not there" | Nothing |
| `intent_abandoned` | The intent is abandoned; the team is stopped | "the intent is abandoned" | Nothing |
| `already_answered` | The gate has its answer | "answered by another answer" | Nothing |
| `not_waiting` | The gate is dropped or not waiting yet | "the gate is not waiting" | Nothing |

### 1.3 What is done, and by whom **[one-way]**

- **A gate answer** has no effect outside the database: it is checked and completes its
  gate in the unit that writes it, with the receipt (2.2), wherever the team's machine is.
- **A sweep** is an order to the machine's service ([services.md](services.md) 6.2): the
  receipt `accepted` in the writing unit, the signals there, then `confirmed` with each
  process's outcome.
- **What is sent to an agent** follows [delivery.md](delivery.md), whole. **No handler
  here hands anything, waits for an agent, or looks at an agent's state.**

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
- A sidecar is one process for one start of an agent ([sidecar.md](sidecar.md) section 1).
  When it is gone, what was handed to it is `unknown` and its sender is told, and a
  message that waits is handed to the agent's next start ([delivery.md](delivery.md)
  section 5.2). Nothing is judged from the rows a dead start wrote in the agent's file:
  not what became of a thing handed to it, not which processes it left. The file is the
  agent's: rows not yet sent are sent, and the next start goes on writing it.
  `harness.json` and `launch.json` are records of processes and are read as before.
- What the machine's service itself carries out is one attempt as well: one worker ever
  passes an action's `possibly_issued` ([sidecar.md](sidecar.md) 6.0, B4). A sweep cut
  short sends nothing more under its id; it is done with the outcome written beside its
  mark ("interrupted"), and who still wants the effect asks under a new id, which reads
  the machine afresh. The close of a start whose sidecar is dead is asked again under its
  action id and answered from that record ([delivery.md](delivery.md) section 9).
- Three things are kept apart everywhere: an attempt to write; an effect observed outside;
  not knowing.

### 1.4 After a failure

- **A delivery**: [delivery.md](delivery.md), rows 10, 12, 17, 19 and section 5.2. In
  short: what waits, waits; what was handed is repeated to the same sidecar and answered
  from its file; what was handed to a sidecar that is gone is `unknown`.
- **A sweep**: a recorded outcome is kept. One that was cut short sends nothing more: it
  is done with the outcome written beside its mark, each entry it was about to signal
  `unverifiable`, "interrupted: it may have been signalled" (the user reads the list
  again). One never begun runs on the list it was first asked with: each named process is checked
  again (pid, start time, boot, marker, account) at the signal, by how it was found and
  what the machine shows then ([sidecar.md](sidecar.md) 6.4), and only one that still matches is
  signalled; per process `ended` / `alive` / `unverifiable`, the last with its reason
  (`superseded`: the agent was started again since the entry was listed, for an entry
  whose right depends on that: a harness its sidecar
  left. One found by the exact marker of a start that is not the present one is
  ended whenever it still shows that marker).
- **A gate answer**: one transaction, whole or not at all.

**What the user sent and did not get through** (an end `no_effect`, `unknown` or `moot`)
shows its state, and the user is told by one system message that @s the user (the user's
decision 125; [delivery.md](delivery.md) section 10).

### 1.5 Taking back

- **Only a message can be taken back, and only while it waits** (the user's decisions
  111 and of 2026-12-06). A gate answer, an approval answer, a stop, a close and a
  sweep are carried out as written; none has a `void_at`.
- The user asks to take a message back: the request sets `void_at` on the message's row.
  A message has one recipient, so it is all or nothing.
- **The same unit decides**: `taken_back` when it
  is unclaimed or waiting; unchanged when it was handed
  ([delivery.md](delivery.md) section 4.2).
- The page shows "take-back requested" until the row says which it was, and "came too
  late: it was already handed" when it was.

### 1.6 The order **[one-way]**

A thing sent to an agent gets its delivery row, its order number and its written number
in the unit that writes it. **Writing waits for no agent and for no machine**: it asks
nothing about whether an agent is free, running or connected. Which delivery an agent
gets next is decided when its sidecar takes, by the two numbers. So a stop, a close and
an answer never stand behind a message.

**An abandoned intent's team is stopped in the unit that abandons it**: that commit is
the cut-off between "written before" and "moot after".

## 2. The four kinds

### 2.1 Channel message

[chat.md](chat.md). The input is the `message` row; what became of it is its delivery. A
message whose recipient is the user has no delivery.

### 2.2 Gate answer

**`gate_answer`**: `task_id`, `machine_id`, `result`: `pass` / `fail`, `text?`
(required for `fail`).

**`gate_receipt`** — key: `answer_id`. `task_id`, `progress`, `reason?`,
`result?`.

Accepted when: the gate is `waiting`, the team is `working`. Then in the
same transaction: `task.state = answered`, `task.result`, `task.answer_id`; a message in the
task's thread to the teamlead (a system message: order number 1000); the receipt
`confirmed`. All or nothing.

Not accepted: `already_answered`, `not_waiting`, `intent_abandoned`, `no_target`.

### 2.3 Approval answer

**`approval`** (the request) — key: `id`; `agent_id`, `generation` (the start's number), `request` name it and
are unique. `turn?`, `source?`, `kind`, `summary`, `why?`, `why_kind?`,
`shape`: `options` / `form`, `state`: `pending` / `settled`,
`settled_how?`: `answered` / `withdrawn` / `gone`.

**`approval_answer`**: `approval_id`, `machine_id`, `order_no` (300), `option?`
or `answer?`.

An answer is a delivery of kind `answer` ([delivery.md](delivery.md)); there is no
`approval_receipt`. Its object is the request: `(agent, start, request)`.

- **Refused when it is written**: an option that is not offered, or an
  answer that does not fit the form. No delivery exists.
- **When it is written**: the request is `pending` and the agent is still at that start, or the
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
  it settles. A notice of a new request for a start that is closed is dropped.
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
    `request_ended`, when written or while it waits; one handed and read by the sidecar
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
is the user's alone. A teamlead does the first two to its own workers with a command.

**A stop and a close are deliveries** ([delivery.md](delivery.md)): order numbers 200 and
100, so they are handed before any message that waits. A stop fits while the turn it names
runs; a close always fits. **With no sidecar connected a stop waits, and a close waits
unless its sidecar is known dead: then the machine's service carries it out.** A teamlead's
command writes its delivery row itself (`origin` `local`) in the command's own unit, and
answers from it there, without waiting for any delivery; while its machine is cut off the
command is kept like any other ([services.md](services.md) section 7). **That row is what says a close of that start was asked**:
while a close of (agent, start) is `waiting`, `handed` or `effect`,
the other deliveries of the agent have no object ([delivery.md](delivery.md) B1). There is no
fence beside it (the manager's decision from the base rules, 2026-12-03; [README](README.md)
3.4). A close is a fact written once: it is not taken back.

**A sweep is not a delivery.** It names processes, not an agent's sidecar; the machine's
service carries it out and its report is `order_receipt`.

**`agent_order`**

| Column | |
|---|---|
| `kind` | `stop` / `close` / `sweep` |
| `machine_id` | |
| `order_no?` | 200 for a stop, 100 for a close; none for a sweep |
| `agent_id?`, `generation?` | **Required for `stop` and `close`**: the start the user saw |
| `turn?` | **Required for `stop`** |
| `processes?` | **Required for `sweep`, not empty**: the list the page showed, each entry whole as the machine gave it ([sidecar.md](sidecar.md) 6.3): pid, start time, boot, how it was found (one field with two forms: the marker read, as `name=value`, or the `harness.json` record its maker wrote; the second has no marker and needs none), as what it was listed, its agent, whether the list marked it as the sidecar, and the fence (the number the machine's `launch.json` gave when it was listed; attribution and fence are read as one fact). There is no "all". The entry is what gives the right to end the process, so the order carries it unchanged into the receipt and the machine's action record; one without these is `unverifiable` |

**`order_receipt`** — **a sweep's only.** Key: `order_id`. The list as named,
`progress`, `reason?`, `result?`, `detail?`.

What the writing unit does with each ([delivery.md](delivery.md) rows 1, 6a, 6c):

| Kind | When written | Otherwise |
|---|---|---|
| `stop` | The agent is at that start and the row records no end of that turn: `waiting` (also while the row is `lost`, `starting` or `waiting_quota`: those say nothing of the turn, and the stop is handed when a binding takes it) | `moot`: `no_target` (no such agent, or a turn above the row's), `agent_restarted`, `agent_closed` (a close was written for it, or it is closed), `turn_ended` **only from an end the row records**: a later turn, that turn's end (`agent.ended_turn`, which a lost connection does not erase), or the start known dead. The first that applies, in the order of [delivery.md](delivery.md) section 4.1 |
| `close` | The agent **is at that start** (**including while it is `starting`**): `waiting`. Already closed: `effect`, from the recorded outcome | `moot`: `no_target`; `agent_restarted` when it has moved to a newer start: the user never saw that one, and a stale close never changes it |
| `sweep` | Taken up always; it acts only on the processes it names | Each is checked again at the signal |

**A close of an agent that is starting waits as a row** (the user's
decision 86, replacing decision 80: the code `agent_starting` is gone and the page does
not disable Close), for the user's close (W29) and a teamlead's close of a worker (T16)
alike. It is handed when its sidecar binds, first in what
is owed, and the sidecar closes at once, writing no prompt; for one that never connects
the launch deadline fails the launch and the machine's service carries the close out
([delivery.md](delivery.md) section 9). A close names an existing start. A launch already
under way runs to its outcome. A start request saved before the user's close does not
count, by the rule below.

**A close counts from the moment it is written, and its delivery row is all that says
so.** In that unit:

- who closed is the row's sender;
- **the user's close uses up the start requests made before it**: for a teamlead
  `team.tried` is taken up to `intent.start_try` as it stands then, for a manager its
  row's `launch_try` to `project.start_try`. A close that is not the user's uses up
  nothing: it does not say "stay closed".

From then on (the agent row's `closed_generation` and `close_outcome` are written only when
the close is accounted for):

- Recovery leaves that agent alone.
- The same tuple (agent, start) is carried by the close as handed and checked again
  when its outcome is recorded.
- Every other waiting delivery of that agent ends in the same unit, and a role's message
  goes back to its role ([delivery.md](delivery.md), row 9).
- **What the user closed, only the user starts again**, and only by a start request of the
  user newer than the close: `intent.start_try` above `team.tried` (for a manager, whom only the user starts,
  `project.start_try` above its `launch_try`); after that close only the user may raise it (W13). A start request saved before the close
  does not count: the close used it up. The manager's `intent start-again` is refused for a teamlead the user
  closed.
- **The user's close counts over one that is not the user's.** When workriver's or an
  agent's close of that start waits or was handed and is not yet accounted for, the
  user's close gets its row too; who closed is read as
  the user's (the user's close row first, one read over all of them). The close is carried
  out once, and every close of that start takes effect from its one outcome.
- **Nothing starts the agent while its close is not accounted for**: a new start is claimed only
  after the close is accounted for, and a start request made meanwhile is kept, not
  used up ([runtime.md](runtime.md) section 12.4).
- An agent is started again only by the rules that start agents
  ([permissions.md](permissions.md) X1, X10, X12): a manager or a teamlead whose process
  died. A worker ended by its machine service's restart gets its new start in the unit
  that records the deaths, for each such worker X10's conditions allow
  ([services.md](services.md) 5.3). A close of workriver's own never keeps an agent closed
  against a start that its rules call for.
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
- A merge request and its result: the teamlead writes them (`merge_request`,
  `merge_result`; [README.md](README.md) section 5.6).
- The user's view of a finding, a request to the teamlead: said in a channel.
- "Detect again" and the behaviour test on the machine page: an order to that machine
  ([permissions.md](permissions.md) W33, W34, O5).

## 4. The case table

Four kinds × eight situations: 32 cells. Each cell is an acceptance case: a fixture with
the precondition named, and assertions on the delivery's state and reason (for a gate
answer and a sweep: the receipt's two columns), what the page's read call returns, the
effects counted on the stand-in, and what the user can do.

"B" is the agent's machine. "Operation" covers stop, close and sweep, each stated. States
are those of [delivery.md](delivery.md) section 3; "row n" is a row of its section 4. The
page's column uses the five words of 1.2.

### 4.1 Online, the agent between turns

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `waiting` → `handed` → `effect`, at the first of the harness's echo, the model's first output after it, and the end of the call that wrote it. | "not delivered", "in progress", "took effect" | Writes the row and says `more`. The sidecar takes with `free`; the data service commits `handed` and gives it; the sidecar writes one prompt under the action id and reports. The user's message with no @ goes to the channel's owner | Nothing |
| Gate answer | Receipt `confirmed`, `pass` or `fail`, in one transaction | The gate card with the answer; this "needs you" clears | Completes the gate, posts to the teamlead, writes the receipt, all or nothing | Nothing |
| Approval answer | `waiting` → `handed` → `effect` | "not delivered", "in progress", then "answered: <option>" and the card closed. The card stays open until its request is settled | The request is in the sidecar's `open`, so the answer fits. The sidecar writes it once; when the harness says the request is over the answer is `effect` and the request settled `answered`, in one step | Nothing |
| Operation | **Stop**: no turn runs: `moot`, `turn_ended` when written; no message. **Close**: `waiting` → `handed` → `effect`, with a message that says what is left when something is. **Sweep**: receipt `confirmed`, each process's outcome; no message | Stop: "not delivered: that turn has ended". Close: "in progress", then "took effect" and what is left | Stop: nothing is handed. Close: its row is what says it was asked; the sidecar closes that start. Sweep: checks each named process at the signal | After a close that left processes: sweeps what is listed |

### 4.2 A turn is running

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `waiting`. Nothing was given to the sidecar | "not delivered", its place in the line and how long it has waited | The sidecar takes with `free: false`: no message fits. When the turn ends it takes again, and the waiting delivery with the smallest order number is handed | Takes it back; or "stop turn" |
| Gate answer | Receipt `confirmed`, `pass` or `fail` | The gate answered. Its notice to the teamlead: "not delivered", waiting | The gate does not wait for anyone; the notice is a message of level 1 and waits its turn | Nothing |
| Approval answer | `waiting` → `handed` → `effect` | "in progress", then closed | An answer fits whenever its request is open, also in the middle of a turn | Nothing |
| Operation | **Stop**: `waiting` → `handed` → `effect` when the interrupt's write is done or the turn has ended, whichever comes first; not written because the turn had ended: `moot`, `turn_ended`. **Close**: `waiting` → `handed` → `effect`; handed before a stop that waits with it. **Sweep**: `confirmed`, per process, whatever the turn does | "in progress", then the outcome | Stop: `more`, `take`, `handed`, then the sidecar interrupts that exact turn. It is handed only once the harness has named that turn; given earlier (the message written and not yet answered) it stays `waiting` until then, and settles no message (decision 137, [delivery.md](delivery.md) section 7). The message of that turn is `effect` already and stays so. Close: ends the turn, closes; what was in progress ends by [delivery.md](delivery.md) section 8 | After the stop the agent takes what waits; a message the user writes then is level 1 and comes next |

### 4.3 The agent's machine is cut off, and comes back

Every input is written at once, whatever the machine does ([services.md](services.md)
6.3). When B is back its sidecars connect and take, and what waits is handed by the two
numbers: a close first, then a stop, then answers, then messages by level.

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `waiting` while cut off; then as 4.1 or 4.2. `moot`, `intent_abandoned`, when the intent was abandoned meanwhile | "not delivered: B cut off since …", then its own state | Nothing is given while cut off; no effect anywhere | Nothing; or takes it back |
| Gate answer | `confirmed` or `not_accepted` at once: the gate is a record, not on B. Its notice to the teamlead waits as a message | The gate's outcome; the notice "not delivered: B cut off" | Completes the gate in the writing unit | Nothing |
| Approval answer | `waiting` while cut off; then `handed` → `effect`, or `moot` if the request ended meanwhile (`request_ended`, `already_answered`) | The card open, the answer "not delivered: B cut off"; then the outcome | The agent waits; no timeout. The request is checked as it is when the answer is handed | Nothing; a new card appears if the harness asks again |
| Operation | **Stop**, **close**: `waiting` while cut off, then as 4.1 or 4.2; a stop whose turn is over by then is `moot`, `turn_ended`. **Sweep**: `accepted`, owed to B, carried out when it is back | "not delivered: B cut off", then the outcome | Nothing is signalled while cut off. A close is not carried out by any other machine | Nothing |

### 4.4 The target is gone

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `moot` when written. To a named agent with a close written: `agent_closed`. To a named worker whose team is stopped: `intent_abandoned`. To an agent that is not there: `no_target`. To the owner of a stopped team: `intent_abandoned`. **To a role with no holder: `unclaimed`, not moot** | "not delivered" with the reason. The message stays in the channel | Does not pass it to anyone else. Its sender learns of it ([delivery.md](delivery.md) section 10) | @ someone else, or nothing |
| Gate answer | `not_accepted`: `already_answered`, `not_waiting`, `intent_abandoned`, `no_target`. Result empty | "did not take effect" with the reason | Nothing | Nothing |
| Approval answer | `moot`: the request was answered: `already_answered`. Withdrawn, or its agent restarted or closed: `request_ended`. No such request: `no_target` | "not delivered: …"; the card is already closed | Nothing | Nothing |
| Operation | **Stop**: `moot`: the agent closed → `agent_closed`; restarted → `agent_restarted`; the turn over → `turn_ended`; unknown → `no_target`. **Close**: already closed → `effect` when written (row 6c); a newer start → `moot`, `agent_restarted`; unknown → `moot`, `no_target`. **Sweep**: `confirmed`; a named process that is gone is `ended`, one that no longer matches is not signalled and is `unverifiable` | The outcome or the reason | Signals nothing that does not match exactly | Nothing; or acts on the present start |

### 4.5 A take-back racing the hand

The page shows "take-back requested" until the answer says which it was. Only a waiting
message can be taken back (1.5).

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message, still unclaimed or waiting | `taken_back` (rows 4, 8) | "taken back", the message struck through | No prompt; nothing more. No notice to anybody | Nothing |
| Message, already handed | Unchanged (row 20): `handed`, then whatever its end is | "came too late: it was already handed", then that message's own state | Carries the delivery on by the ordinary rows | Writes a new message if the effect is unwanted; or stops the turn |

### 4.6 The connection between B and the data service drops, or the data service restarts

Nothing is handed meanwhile, a stop and a close included. The sidecars keep running and
keep noting. When the connection is back each sidecar is given `owed` and reports from
its file ([services.md](services.md) 5.3).

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `waiting`: unchanged, with its numbers (row 10). `handed`: unchanged (row 19); `owed` names it and the sidecar reports from its file: its evidence → `effect`. One prompt in all. **Committed `handed` and never given**: `owed` gives it now, and the sidecar writes it, also when a turn runs by then (decision 116); where the adapter writes no prompt while one is outstanding it is "not written", `in_progress`, and waits again (delivery.md section 5) | "not delivered", or "in progress" then the outcome | Settles from the sidecar's reports, by position | Nothing |
| Gate answer | Written whole or not at all; none can be written while the data service is down | As before | One unit | Nothing |
| Approval answer | `waiting`: unchanged. `handed`: `owed` names it; the sidecar answers from its record, by sidecar.md 5.5's table of the answer (answered → `effect`, refused → `no_effect`, in doubt → `unknown`; not written and the request ended → `moot`, `request_ended`; written, no outcome yet → stays `handed`). The request is read apart, from its own `settled` row | "in progress", then the outcome; **the card is open while its request has no `settled` row, and no longer** | Settles from the record and the open requests | Nothing; a new card appears if needed |
| Operation | **Stop**: `waiting` waits for the connection, then as 4.2; `handed`: the sidecar interrupted or not, and reports. **Close**: `waiting` or `handed`: handed again in `owed`, first; a recorded outcome is kept. **Sweep**: owed again, acted on once per id: a recorded outcome is kept; one cut short is done with the outcome written beside its mark, "interrupted", nothing sent; one never begun runs on the list it was first asked with | "in progress", then the outcome | Nothing is carried out for a living sidecar but by it | Nothing |

### 4.7 The harness dies under its sidecar

The sidecar survives its harness long enough to report. It reports every delivery it holds
in progress before `state stopped`, then releases its lock and exits
([runtime.md](runtime.md) section 12.3). A sidecar that dies too is 4.8.

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `handed`, never written → back to `waiting` (row 14a). Written, with no evidence → `unknown`. Evidence seen → `effect` already. `waiting`: unchanged; it is handed to the agent's next start | "not delivered" (it waits); or "cannot be confirmed" with the agent's present state and its output since | Hands nothing again that may have been written. Its sender learns of it ([delivery.md](delivery.md) section 10) | Looks at the output; writes again or not |
| Gate answer | Unchanged | No change | No sidecar is involved in a gate | Nothing |
| Approval answer | By the sidecar's own reports (sidecar.md 5.5): an outcome it recorded stands; `handed`, not written → `moot`, `request_ended`; written, no outcome → `unknown`. `waiting` → `moot`, `request_ended` (row 9). **The request, apart**: its own `settled` row as the sidecar reports it (`answered`, `withdrawn`, `gone`) | The recorded outcome's words (for `effect`: "answered: <option>"); "not delivered: the agent restarted and the request ended with it"; or "cannot be confirmed" | Nothing | Nothing; a new card appears if needed |
| Operation | **Stop**: `waiting`, or `handed` and never written → `moot`, `turn_ended`; marked, with no outcome → `unknown`. **Close**: the sidecar's own `closed`. **Sweep**: unchanged | The outcome | The close's row stays, so recovery does not bring a closed agent back | Sweeps what is left |

### 4.8 The sidecar is gone: it died, or its machine service restarted

Nothing is judged from the rows a dead start wrote in the agent's file: not what became
of a thing handed to it, not which processes it left. The file is the agent's: rows not
yet sent are sent, and the next start goes on writing it. `harness.json` and
`launch.json` are records of processes and are read as before. Nothing of the dead
sidecar is waited for ([delivery.md](delivery.md) section 5.2). Whether the agent is started is decided by the
rules that start agents ([permissions.md](permissions.md) X1, X10, X12), and a worker ended
by its machine service's restart by the unit that records the deaths
([services.md](services.md) 5.3).

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `waiting`: unchanged, with its numbers; it is handed to the agent's next start. A role's message stays with the holder that crashed. `unclaimed`: unchanged. **`handed`: `unknown`** (row 17) | "not delivered" (it waits); or "cannot be confirmed" with the agent's present state and its output since | Its sender learns of an `unknown` | Looks at the output; writes again or not |
| Gate answer | Unchanged | No change | Nothing | Nothing |
| Approval answer | `waiting` → `moot`, `request_ended`. `handed` → `unknown`. **The request**: `settled`, `gone` | "not delivered: the agent restarted and the request ended with it"; or "cannot be confirmed" | Marks the dead start's requests gone | Nothing; a new card appears if the harness asks again |
| Operation | **Stop**: `waiting` → `moot`, `turn_ended`; `handed` → `unknown`. **Close**: `waiting` or `handed` → the machine's service ends what the start left, then `effect` (rows 18, 18a), with any leftover processes in `agent.close_outcome`. **Sweep**: unchanged | The outcome; leftovers listed | Close: the close's row stays, so the agent is not started again | Sweeps what is left |

### 4.9 Two for one object, and their order

| Kind | State | The page shows | The system | The user |
|---|---|---|---|---|
| Message | A message written later with a smaller order number is handed before those that wait, and never before the one in progress. Equal order numbers go by written number | The channel in `pos` order; a waiting message's place in the line | One message in progress per agent | Nothing |
| Gate answer | Two answers to one gate: the first written is `confirmed`; the second `not_accepted`, `already_answered` | Both, each with its outcome | Nothing more | Nothing |
| Approval answer | Two answers to one request: the first written is handed; the second waits, then `moot`, `already_answered`, when the request ends with the first written to it | Both, each with its outcome | One answer in progress per request | Nothing |
| Operation | A stop then a close of the same start: both wait; the close is handed first (100 before 200); the stop is `moot`, `agent_closed`, in the unit that writes the close if it still waited, or as its sidecar reports if it was handed. A close then a stop: the stop is `moot`, `agent_closed`, when written. Two closes of one start: one is carried out and both take effect from its one outcome. A close of a start the agent has left: `moot`, `agent_restarted`. A sweep asked again under its id sends nothing: it is answered from its record, or ended as interrupted (B4) | Its outcome | The row's key and the action id | Nothing; or closes the present start |
