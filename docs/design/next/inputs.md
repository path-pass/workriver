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
request an answer answers, what a close does when it is written, and the case table of
the gate answer and the sweep.

## 1. The shared shape

**Every row here is written by the data service** ([services.md](services.md) S1), and an
input and what became of it (a delivery `waiting`, or a receipt) are written in one unit. A
delivery's state then follows its sidecar's statements ([delivery.md](delivery.md) R6).

### 1.1 What became of an input: a delivery, or a receipt on the input's own row **[one-way]**

| The input | Is it sent to an agent | Its row, and what became of it |
|---|---|---|
| A message | Yes | `message` ([chat.md](chat.md)); a **delivery** ([delivery.md](delivery.md)) |
| An approval answer | Yes | `approval_answer` (2.3); a delivery, kind `answer` |
| A stop, a close | Yes | **The delivery alone**, kind `stop` or `close`, `origin` `local` (2.4) |
| A gate answer | No: it completes a task | `gate_answer`, with its **receipt** in its own columns (2.2) |
| A sweep | No: the machine's service ends processes | `sweep`, with its receipt in its own columns (2.4) |

**A gate answer and a sweep are one row each**, the input and its receipt together. They
were two rows (the input, and `gate_receipt` or `order_receipt` beside it) when the input
and what became of it were written on two sides, by different machines; with one store
([services.md](services.md) 11.3 step 4) both are written by the data service in one unit,
one to one, and that reason is gone (the manager's decision of 2026-12-09).

**What a delivery holds is not repeated on an input row**: the agent, the start, the turn or
the request, the sender (`by`) and the order number are the `delivery` row's ([data.md](data.md)
6.1), computed once in the unit that writes it ([delivery.md](delivery.md) section 5: a
close 100, a stop 200, an answer 300, the user's message 1000). So a stop and a close have
no row but their delivery, as a teamlead's have none, and no input row names a machine: the
agent's row does. A sweep names its machine (`machine_id`): the processes are that
machine's. A message alone has `void_at?`, the user's request to take it back (1.5).

- Every such row carries the input's id and the exact target it acted on.

### 1.2 What the page shows: its words **[one-way]**

| The page | A delivery ([delivery.md](delivery.md) section 4) | A receipt (a gate answer, a sweep) |
|---|---|---|
| **not delivered** (with what stands beside it, the first that holds: what keeps the agent from running whatever its machine does (it is closed or stopped, it never started, its machine was removed); that its machine is cut off, in place of "its sidecar does not answer" and of "starting"; the agent's state when it is not running for another reason; that its harness cannot be used, with the reason and since when; for a message, its place among the agent's waiting messages and how long it has waited. An answer, a stop and a close have no place) | `waiting` | — |
| **not delivered**, ended, with the reason | `not_done` with any reason but `refused` and `no_output` | — |
| **in progress** | `begun` | `accepted` (a sweep only) |
| **took effect** (an approval's answer reads "answered: <option>": the answer's exchange with the harness is complete (for a reply: its write is done), or the harness said the request is over; nothing of what came of it, sidecar.md 5.5) | `effect` | `confirmed`, with the result |
| **did not take effect**, with the reason | `not_done`, `refused` or `no_output` | `not_accepted` |
| **cannot be confirmed** (rare) | `unknown` | — |
| **taken back** | `taken_back` | — |

Seven words for a delivery's six states: `not_done` has two, by its reason. A receipt has
three of them. Nothing is sent again.

**A receipt is two columns of its input's row**, and only a gate answer and a sweep have
a receipt:

| `progress` | `reason` | Means |
|---|---|---|
| `not_accepted` | a code | It was checked and nothing is done. `result` is empty |
| `accepted` | | A sweep only: the machine's service is carrying it out, or is owed it |
| `confirmed` | | The action happened; `result` says how |

| Kind | Result |
|---|---|
| Gate answer | `done` / `problem` |
| Sweep | per process: `ended` / `alive` / `unverifiable` |

After `accepted` a receipt never becomes `not_accepted`.

**A receipt's reason codes.** A delivery's reasons are in
[delivery.md](delivery.md) section 4.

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
  here gives anything, waits for an agent, looks at an agent's state, or ends a
  delivery**: it writes the row `waiting`, and what becomes of it is what the agent's
  sidecar states.
- What the machine's service itself carries out is one attempt: one worker ever
  passes an action's mark ([sidecar.md](sidecar.md) 6.0, B4). A sweep cut
  short sends nothing more under its id; it is done with the outcome written beside its
  mark ("interrupted"), and who still wants the effect asks under a new id, which reads
  the machine afresh. The close of a start whose sidecar is dead is asked again under its
  id and answered from that record ([delivery.md](delivery.md) R8).
- Three things are kept apart everywhere: an attempt to write; an effect observed outside;
  not knowing.

### 1.4 After a failure

- **A delivery**: [delivery.md](delivery.md) section 8.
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

**What the user sent and did not get through** (an end `not_done` or `unknown`)
shows its state, and the user is told by one system message that @s the user (the user's
decision 125; [delivery.md](delivery.md) section 9). A stop whose turn had already
ended shows its state without a message.

### 1.5 Taking back

- **Only a message can be taken back, and only while it is `waiting`** (the user's
  decisions 111 and of 2026-12-06). A gate answer, an approval answer, a stop, a close and
  a sweep are carried out as written; none has a `void_at`.
- The user asks to take a message back: the request sets `void_at` on the message's row
  ([chat.md](chat.md) section 2; its delivery has no such column), and the message is
  given again, now void. A message has one recipient, so it is all or
  nothing.
- **The unit that sets it decides nothing** (decision 173). The agent's sidecar states
  which it was: `taken_back` when the entry was still to do; the message's own state when
  it had begun ([delivery.md](delivery.md) section 7).
- **A schedule's run is asked back too, by the schedule alone**: a change, a pause or a deletion
  (W42) sets its `void_at`, by chat's `ask_back`, in the same unit, on every run that has not
  ended: also on one that has `begun`, for the quota can put it back to `waiting`, and then the
  sidecar states `taken_back` before it is tried again. W25 refuses a run. Its card has no
  take-back button, and says the same words as any other.
- Once asked, the page shows "take-back asked" while the row is `waiting`, and that the take-back
  came too late once it is `begun` or has ended otherwise: for a run asked back after its begin,
  at once. While the agent's machine is cut off or the agent is not running, a row that waits
  stays so until it is back.

### 1.6 The order **[one-way]**

A thing sent to an agent gets its delivery row, its order number and its written number
in the unit that writes it. **Writing waits for no agent and for no machine**: it asks
nothing about whether an agent is free, running or connected. Which of them is done
first is decided in the agent's sidecar, by the two numbers. So a stop, a close and
an answer never stand behind a message.

## 2. The four kinds

### 2.1 Channel message

[chat.md](chat.md). The input is the `message` row; what became of it is its delivery. A
message whose recipient is the user has no delivery.

A message of the user that answers a question of an agent's is one of these, and the table of the question
says so. [chat.md](chat.md) section 7 has what changes it, and what is refused:

**`question`** — key: `id`, its card's message. `agent_id` (who asked), `project_id` and `intent_id?` (where
the card stands: a manager may ask in an intent), `state`: `open` / `answered` / `settled`, `opening` INTEGER
(1, and one more each time an answer came to nothing), `answer?`: the user's message that answers it. The table
holds that an answered one has its `answer` and no other does. The open ones have a partial index,
`question(agent_id, id) WHERE state = 'open'`, as the answers have: the unit that records the end of a delivery looks there.

### 2.2 Gate answer

**`gate_answer`** — key: `id` (the task's `answer_id` when accepted). `task_id`, `no` (its
written number among the task's answers, given by the unit that writes it: the order they
were written, [data.md](data.md) section 3), `result`: `done` / `problem` / `answered`,
`option?` (the id of the option picked, or `other`: with `answered`, and only then), `text?` (the
user's note: required for `problem`, for `other` and for an option that asks for one); its receipt: `progress`: `confirmed` /
`not_accepted`, `reason?`, `message_id?`: the message of an accepted answer, none of a
refused one. The receipt's result is the answer's own `result`: a gate
answer is never `accepted` without being `confirmed`.

A gate with options takes `answered` and `problem`, any other `done` and `problem`; an answer that is not of its gate's
kind, picks what is not offered or lacks a note it needs is refused with nothing written (task-panel.md 2.5).

Accepted when: the gate is `waiting`, the team is `working`. Then in the
same transaction: `task.state = answered`, `task.result`, `task.answer_id`; a message in the
task's thread to the teamlead (a system message: order number 1000; the result or the option's id, and the note
when there is one); **the files given with the answer, which are that message's**; the row
`confirmed`. All or nothing. A refused answer has no message, so no files: the page still has
them. The page holds an answer three seconds, so that it can be undone, before it sends it
([page.md](page.md) 5.1a): an answer sent is not taken back.

Not accepted: `already_answered`, `not_waiting`, `intent_abandoned`, `no_target`.

### 2.3 Approval answer

**`approval`** (the request) — key: `id`; `agent_id`, `generation` (the start's number), `request` name it and
are unique. `turn?`, `source?`, `kind`, `summary`, `cwd?` (where what it asks for runs, as
the sidecar stated it; [sidecar.md](sidecar.md) 4.3), `why?`, `why_kind?`,
`shape`: `options` / `form`, `state`: `pending` / `settled`,
`settled_how?`: `answered` / `withdrawn` / `gone`, **`card`**: the message that shows the
request (X9), written in the request's own unit with no recipient. The pending approval
itself tells the user through its row and number ([page.md](page.md) sections 4 and 7.2).
An answer's failure notice goes to the user. Its place is the card's, found through
this column ([delivery.md](delivery.md) section 9).

**`approval_answer`** — key: `id` (its delivery's `thing_id`). `approval_id`, `option?`
or `answer?`. Its order number (300), its start and its request are its delivery's.

An answer is a delivery of kind `answer` ([delivery.md](delivery.md)); there is no
`approval_receipt`. Its object is the request: `(agent, start, request)`.

- **Refused when it is written**: an option that is not offered, or an
  answer that does not fit the request's recorded form. No delivery exists. This is the
  one place that check is made; `cannot_read` is the sidecar's alone, for an answer its
  adapter cannot address to the harness's request.
- **The writing unit does not look at the request's state.** An answer to a request that
  is not open any more (answered, withdrawn, or of a start that is over) is `not_done`,
  `request_ended`, as the sidecar states it ([delivery.md](delivery.md) section 5). So
  is the second of two answers to one request.
- It fits whenever its request is open, whatever else the agent does: also in the middle
  of a turn, and when the harness is blocked on it.
- **The request stays `pending` until the sidecar reports it settled**: `answered`
  (its answer's exchange with the harness is complete: for a reply, the write is done),
  `withdrawn` or `gone`. The card closes by that report, never by the answer's
  delivery alone.
- **`team finish` waits for the user's decision** (the manager, 2026-12-23). For each
  pending request of the team, does any of its answers have a delivery `waiting`,
  `begun` or `effect`? If none does, the request still needs the user and refuses
  the finish. This includes a request whose only answer failed (`cannot_read`, for
  example). The user alone writes an answer, with its delivery, before the harness
  can run the approved command. That command can itself be `team finish` and reach
  the data service before the sidecar's report. The same reading applies to every
  agent and every kind of request.
- **Settlement still ends the wait everywhere that needs the exchange to be over.**
  The sidecar releases the agent if this was its last blocking request. When the data
  service records settlement the card folds, the request leaves "needs you" and the
  briefs, and it no longer holds back an idle reminder, the close of a finished
  team's teamlead or `intent done`. What was approved may still run (the user's
  decision of 2026-12-06 on answers).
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
    gets no idle reminder ([runtime.md](runtime.md) section 6); `team finish` is refused
    while it needs the user's answer;
    a finished team's teamlead is not closed ([permissions.md](permissions.md) X3);
    `intent done` is refused ([README.md](README.md) 9.1 items 9 and 11). Each lasts at
    most the limit and ends without anybody's click.
  - An answer after the limit is like any answer to a request that ended: `not_done`,
    `request_ended`. An answer the sidecar wrote before the limit is not cut off by it.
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
    answer** (the user's decision of 2026-12-06 on answers): that is seen in the agent's output and in what
    it delivers. **The request's state is read apart from its answer's delivery, from
    its own settlement** (sidecar.md 5.5).

  The limit is one more way a request ends `withdrawn`.

### 2.4 Operation on an agent

The user may stop any agent's current turn and close any agent. Closing leftover processes
is the user's alone. A teamlead does the first two to its own workers with a command.

**A stop and a close are deliveries** ([delivery.md](delivery.md) sections 5 and 7): order
numbers 200 and 100, so they go before any message. A stop is carried out while the turn
it names runs; a close always. **With no sidecar connected a stop waits, and a close waits
unless its sidecar is known dead: then the machine's service carries it out.** **The
delivery row is the whole of a stop and of a close, the user's as a teamlead's** (`origin`
`local`, `by` the user or the teamlead; 1.1): the user's is written by the page's request,
a teamlead's by its command, each in its own unit, which answers from it without waiting
for any delivery; while a teamlead's machine is cut off its command is kept like any other
([services.md](services.md) section 7). **That row is what
says a close of that start was asked**: a close of (agent, start) that is `waiting`,
`begun` or `effect`. There is no fence beside it (the manager's decision from the base
rules, 2026-12-03; [README](README.md) 3.4). A close is a fact written once: it is not
taken back.

**A sweep is not a delivery.** It names processes, not an agent's sidecar; the machine's
service carries it out and its report is the receipt in the sweep's row.

**`sweep`** — key: `id` (the order's id, which the machine acts on once).

| Column | |
|---|---|
| `machine_id` | The machine whose processes it names |
| `no` | Its written number among the machine's sweeps, given by the unit that writes it: the order they are asked in ([data.md](data.md) section 3) |
| `processes` | **Not empty**: the list the page showed, each entry whole as the machine gave it ([sidecar.md](sidecar.md) 6.3): machine id (must match the machine of the sweep), pid, start time, boot, how it was found (one field with two forms: the marker read, as `name=value`, or the `harness.json` record its maker wrote; the second has no marker and needs none), as what it was listed, its agent, whether the list marked it as the sidecar, and the fence (the number the machine's `launch.json` gave when it was listed; attribution and fence are read as one fact). There is no "all". The entry is what gives the right to end the process, so the order carries it unchanged into the receipt and the machine's action record; one without these is `unverifiable` |
| `progress` | The receipt (1.2): `accepted` when written, then `confirmed`. A sweep is never `not_accepted`: one that names no process is refused before anything is written |
| `result?` | The machine's report, written with `confirmed`, in the form of an agent's `close_outcome` ([data.md](data.md) 6.1): each process of the list `ended`, `alive` or `unverifiable` with why, and what it needed and could not read (the list cut short). A report that failed is none: the sweep stays `accepted` and its machine's pass asks for it again after the pause ([sidecar.md](sidecar.md) 12.2). A removed machine's stays `accepted` for good and is shown as "cannot be confirmed" |

**The writing unit writes a stop and a close `waiting`**, and a sweep `accepted`. It ends
none of them but a close of a start that is over, which is `effect` in that unit, what it
asks being so ([delivery.md](delivery.md) R8); a stop whose turn is over is `not_done`,
`turn_ended`, as the sidecar states it ([delivery.md](delivery.md) section 5). A sweep acts
only on the processes it names, each checked again at the signal.

**A close of an agent that is starting waits as a row** (the user's
decision 86, replacing decision 80: the code `agent_starting` is gone and the page does
not disable Close), for the user's close (W29) and a teamlead's close of a worker (T16)
alike. What follows is [delivery.md](delivery.md) section 8's line for it. A close names
an existing start. A launch already under way runs to its outcome. A start request saved
before the user's close does not count, by the rule below.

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
- **The agent's messages that were not begun stay to do** (decision 171): they go on if
  the agent is started again, and until then they are shown `waiting` beside the closed
  agent.
- **What the user closed, only the user starts again**, and only by a start request of the
  user newer than the close: `intent.start_try` above `team.tried` (for a manager, whom only the user starts,
  `project.start_try` above its `launch_try`); after that close only the user may raise it (W13). A start request saved before the close
  does not count: the close used it up. The manager's `intent start-again` is refused for a teamlead the user
  closed.
- **The user's close counts over one that is not the user's.** When workriver's or an
  agent's close of that start is not yet accounted for, the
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

A close that took effect leaves a message in the agent's place ([chat.md](chat.md) section
7), written in the unit that records the agent closed, not by a handler here; it says what
is left when something is. **A stop that took effect leaves none as built**
([permissions.md](permissions.md) X7): the agent's line shows it. A sweep leaves none. The page asks once before a close and not
before a stop.

## 3. What is not an input

- Abandoning, superseding, splitting, delegating an intent, starting again: these change the
  `intent` or `project` row itself.
- A merge request and its result: the teamlead writes them (`merge_request`,
  `merge_result`; [README.md](README.md) section 5.6).
- The user's view of a finding, a request to the teamlead: said in a channel.
- On the machine page, "add harness" ([permissions.md](permissions.md) W33, O5) lets the
  user select harnesses. The machine finds their paths and versions. The user can edit
  the paths in the same dialog. Nothing is recorded until the user confirms
  ([runtime.md](runtime.md) section 9, the user's design of 2026-12-13, not built yet).
- The behaviour test on the machine page remains a separate order to that machine
  ([permissions.md](permissions.md) W34, O5).

## 4. The case table

Each cell is an acceptance case: a fixture with the precondition named, and assertions on
the receipt's two columns (for what is sent to an agent: the delivery's state and reason),
what the page's read call returns, the effects counted on the stand-in, and what the user
can do. "B" is the agent's machine. The page's column uses the words of 1.2.

**For a message, an approval answer, a stop and a close the cases are
[delivery.md](delivery.md) sections 7 (the lives) and 8 (every failure), one case per
line there**; they are not repeated here. This table has what is this file's own: the gate
answer and the sweep in the same situations, and what the user does.

| Situation | Gate answer | Sweep | What is sent to an agent: the page, and the user |
|---|---|---|---|
| Online, the agent free | Receipt `confirmed`, `done`, `problem` or `answered`, in one transaction: completes the gate, posts to the teamlead, writes the receipt, all or nothing. The gate card shows the answer; this "needs you" clears | Receipt `confirmed`, each process's outcome; no message. Each named process is checked at the signal | "not delivered", "in progress", "took effect" (an answer: "answered: <option>", the card closed when its request is settled). A stop with no turn running: "not delivered: that turn has ended". After a close that left processes the user sweeps what is listed |
| A turn is running | The gate does not wait for anyone. Its notice to the teamlead is a message of order number 1000 and waits its turn: "not delivered" | `confirmed`, per process, whatever the turn does | A message: "not delivered", its place among the waiting and how long; the user takes it back, or stops the turn. An answer, a stop and a close are not held behind it |
| B is cut off, and comes back | `confirmed` or `not_accepted` at once: the gate is a record, not on B. Its notice waits as a message | `accepted`, owed to B, carried out when it is back. Nothing is signalled while cut off | Every input is written at once ([services.md](services.md) 6.3). "not delivered: B cut off since …", or, for what B's sidecar stated begun before the cut, "in progress" until B is back (decision 174). A close is not carried out by any other machine |
| The target is gone | `not_accepted`: `already_answered`, `not_waiting`, `intent_abandoned`, `no_target`; result empty. "did not take effect" with the reason | `confirmed`; a named process that is gone is `ended`, one that no longer matches is not signalled and is `unverifiable` | A message to an agent that is closed, or whose team is stopped: "not delivered" beside the agent's state; it stays so (decision 171) and the user may take it back. An answer whose request ended: "not delivered: the request has ended"; the card is already closed |
| A take-back | — | — | "take-back asked" (1.5); then "taken back", the message struck through, and no notice to anybody; or that it came too late and the message's own state. Then the user writes a new message if the effect is unwanted, or stops the turn |
| The connection between B and the data service drops, or the data service restarts | Written whole or not at all; none can be written while the data service is down | Owed again, acted on once per id: a recorded outcome is kept; one cut short is done with the outcome written beside its mark, "interrupted", nothing sent; one never begun runs on the list it was first asked with | As "B is cut off" |
| The harness dies under its sidecar | Unchanged: no sidecar is involved in a gate | Unchanged | "cannot be confirmed" with the agent's present state and its output since, for what was begun; the user looks at the output and writes again or not. A request of that start is settled `gone` and its card closes; a new card appears if the harness asks again |
| The sidecar is gone: it died, or its machine service restarted | Unchanged | Unchanged | What was begun stays "in progress" beside the agent's state until the agent's next start says "cannot be confirmed" (decision 172). A close: the machine's service ends what the start left, then "took effect", with any leftover processes in `agent.close_outcome`; the user sweeps what is left. Whether the agent is started again is decided by the rules that start agents ([permissions.md](permissions.md) X1, X10, X12; [services.md](services.md) 5.3) |
| Two for one object | Two answers to one gate: the first written is `confirmed`; the second `not_accepted`, `already_answered`. Both shown, each with its outcome | A sweep asked again under its id sends nothing: it is answered from its record, or ended as interrupted (B4) | [delivery.md](delivery.md) section 8, the line of a second stop, answer and close. The channel is in `pos` order; a waiting message shows its place among the waiting |
