# next, revision 3.4: the user's inputs

**Status: FIXED NOW.** The main document is [README.md](README.md).

An **input** is something the user does on the page that must take effect on a row another
side owns. There are four kinds: a channel message, a gate answer, an approval answer, an
operation on an agent. Each has its own table, target, handler and result. They share the
shape of section 1 and nothing else.

## 1. The shared shape

This file says where a row is stored as the SQLite backend stores it: "the project stream",
"a machine stream", `owner`, "packet". In the terms of the storage ports
([code.md](code.md) section 4.5) a transaction is a unit of work; "in the project stream"
is a unit opened for the page machine's side, "in a machine stream" one opened for that
machine; and a receipt is read by `receipt_of(input)`, which returns the responsible side's
row only. `inputs`' logic uses those terms and names no stream.

### 1.1 One row for the input, one row for its receipt **[one-way]**

1. The page machine writes the input as one row in the project stream, in a transaction of
   its own (one input, one packet).
2. It reaches the side that must answer, by sync or at once.
3. That side writes a **receipt**: one row whose key is the input's id (for a message, the
   message's id and its recipient) and `owner`.
4. The receipt syncs back.

Every input carries: **[one-way]**

| Column | |
|---|---|
| `ord` INTEGER | The order the user wrote inputs in. Taken from the `counter` row of P in the input's own transaction (`inputs`' own table and port method, `next_ord`); one counter for the four kinds; it goes with the role. Ids and clocks are not used |
| The side that must answer | For a gate answer, an approval answer, an operation: `machine_id`, the owner of the target row as the page machine sees it. For a message: `recipient_side`, `hub` when the recipient is the manager, else the team's machine ([chat.md](chat.md) section 2) |
| `void_at?` | The user's request to void it (1.5) |

- **Only a receipt whose `owner` is the side the input names is read.**
- Every receipt carries the input's id and the exact target it acted on.

### 1.2 Progress and result are two columns; the page shows five states **[one-way]**

Stored:

| `progress` | `reason` | Means |
|---|---|---|
| (no receipt) | | The side has not taken it up |
| `not_accepted` | a code | The side looked and will not act. `result` is empty |
| `accepted` | | The side has taken it up and is acting |
| `confirmed` | | The action happened; `result` says how |
| `unconfirmed` | a code | Reconciling ended without a confirmation. Final. `result` is empty |

- `result` exists only with `confirmed` and is the action's own:

| Kind | Result |
|---|---|
| Message | `handed`; after that turn ended `answered`, `not_answered` or `ended` ([chat.md](chat.md) 3.2) |
| Gate answer | `pass` / `fail` |
| Approval answer | `accepted_by_harness` |
| Stop turn | `stopped` (only on evidence that names this order) / `already_ended` |
| Close | `closed` / `failed` + why |
| Close leftover processes | per process: `ended` / `alive` / `unverifiable` |

- **After `accepted` a receipt never becomes `not_accepted`.**
- **A final `unconfirmed` may still become `confirmed`**, and only that, and only on
  evidence that names its action id or that belongs to it alone (1.4). Nothing else changes a
  final receipt.

**What the page shows** is one of five:

| The page | Stored |
|---|---|
| **not delivered** (with why, when known: the machine is offline; the agent is busy) | no receipt |
| **in progress** | `accepted` |
| **took effect**, with the result | `confirmed` |
| **did not take effect**, with the reason | `not_accepted`; or `unconfirmed` with `not_issued` or `request_ended` |
| **cannot be confirmed** (rare), with **Resend** for a message eligible under 1.4 | `unconfirmed` with `no_echo` or `agent_gone` |

**The reason codes.** A fixed set. Three different facts are stored apart: *definitely not
issued*; *possibly issued, and the request it answered has ended*; *possibly issued, nothing
shows*.

| Code | With | When | The page says | Shown as | The user |
|---|---|---|---|---|---|
| `no_target` | `not_accepted` | No such gate, request or agent on this side | "it is not there" | did not take effect | Nothing |
| `agent_closed` | `not_accepted` | The agent named is closed | "the agent is closed" | did not take effect | @ someone else |
| `agent_restarted` | `not_accepted` | The input names a generation the agent has left | "the agent restarted since; look at it as it is now" | did not take effect | Acts again if still wanted |
| `intent_abandoned` | `not_accepted` | The intent is abandoned, or gone from P; the team is stopped | "the intent is abandoned" | did not take effect | Nothing |
| `voided` | `not_accepted` | `void_at` is set | "voided" | did not take effect | Nothing |
| `already_answered` | `not_accepted` | The gate has its answer; the request was answered; or another answer to it is in flight | "answered by another answer" | did not take effect | Nothing |
| `not_waiting` | `not_accepted` | The gate is dropped or not waiting yet | "the gate is not waiting" | did not take effect | Nothing |
| `misfit` | `not_accepted` | The option is not offered, or the answer does not fit the form | "the answer does not fit the request" | did not take effect | Answers again |
| `not_visible` | `not_accepted` | The recipient may not read that place: a blind worker, @-ed outside its review's thread | "not visible to it: it sees only its review's thread" | did not take effect | Writes it in that thread, or to someone else |
| `request_ended` | `not_accepted` | Before acceptance the request was withdrawn by the harness, or its agent restarted or closed | "the harness withdrew the request" / "the agent restarted and the request ended with it" | did not take effect | Nothing; a new card appears if still needed |
| `not_issued` | `unconfirmed` | After acceptance: **it is known that nothing was given to the harness** | "it did not reach the agent" | did not take effect | Writes it again if still wanted |
| `request_ended` | `unconfirmed` | After acceptance: **possibly given**; the request it answered has ended (the agent restarted). The stored row claims nothing about whether the old write was taken | "the agent restarted and the request ended with it" | **did not take effect** (it is that old request's disposition) | Nothing; a new card appears if still needed |
| `no_echo` | `unconfirmed` | After acceptance: possibly given; the harness is alive and nothing shows it took it | "could not confirm" | cannot be confirmed | Looks at the agent's output; Resend or not |
| `agent_gone` | `unconfirmed` | After acceptance: possibly given; the harness is gone and its confirmation was lost | "could not confirm: the agent went away" | cannot be confirmed | Looks at the recovered agent's output; Resend or not |
| `input_lost` | `unconfirmed` | The input itself was voided by an emergency while the action was in flight | (not shown: there is no input to show it on) | — | Nothing |

### 1.3 The four steps of a handler, and what the sidecar must keep **[one-way]**

1. **Accept**, in one transaction: check that the target is exactly what the input names and
   still what the user saw; write the receipt `accepted`, or `not_accepted` with a code.
2. **Act**: for a gate, in step 1's transaction. For what is asked of an agent, the
   accepted receipt is the request: it is published to the agent's sidecar with the
   **action id** (the input's id; for a message the message's id and recipient) and the
   exact target, and the handler waits for nothing
   ([runtime.md](runtime.md) section 12.1). A sweep is carried out by the machine's daemon.
3. **Confirm or not**: the sidecar's outcome, as a notice.
4. **Record**, in one transaction: `confirmed` with the result, or `unconfirmed`.

A gate answer has no external effect: steps 1 and 4 are one transaction.

**An action id does not prove an effect.** The sidecar keeps, per action id, durably:

| State | Written |
|---|---|
| `accepted` | When the command arrives |
| `possibly_issued` | **Before** it writes to the harness |
| `done` + outcome | When the harness's own confirmation is in |

- A repeat of a `done` id gets that outcome. While the same sidecar still awaits confirmation
  of its own write, even across a reconnect or daemon restart, it makes no new write or
  outcome. The recovery rule below applies to an older mark or a confirmation now lost.
- An id that is only `accepted` was never written: it is written now, for the same live
  generation, subject to the write conditions in 1.4.
- **An id marked `possibly_issued` is issued again only when the earlier write cannot have a
  second effect**: the harness deduplicates it by that id; or the effect is idempotent on
  its exact target (a stop of a named turn, a close of a named generation, a signal to a
  process that still matches); or the harness takes exactly one answer per request and that
  request is still open. Otherwise it is not issued again.
- Three things are kept apart everywhere: an attempt to write; an effect observed outside;
  not knowing.
- Which of these a real harness gives is N2's and N3's to show. N1's stand-in can lose the
  connection with an undelivered notice after the effect, and the tests count effects, not ids. Where a
  harness gives none, the safe branch holds: nothing is issued twice.

### 1.4 Reconciling

An `accepted` receipt stays in progress while the sidecar awaits confirmation. After a
reconnect, `owed` carries it again. The sidecar answers from its action record under 1.3.
If a notice could not be applied, the daemon drops the binding to trigger that exchange.
With no binding the daemon can settle from a readable action file of a generation known
dead, even when that agent's close was already accounted for. Section 12.2 of [runtime.md](runtime.md) defines the three liveness answers.

| Kind | The facts | Outcome |
|---|---|---|
| Message | The sidecar's state for the action id; the echo; a turn's end that names the action | `done` → `confirmed`, `handed`. Only `accepted` and the same generation alive → written now, **if the sidecar has read no close and sees no running turn or open request; after `busy` it stays `accepted`, and the sidecar keeps it and writes it when the agent is free** ([runtime.md](runtime.md) section 12.5). Only `accepted` and the agent gone → `not_issued`. `possibly_issued` with confirmation pending on the same sidecar → stays `accepted`. With an older mark or confirmation lost and the harness alive → `no_echo` unless the harness deduplicates, in which case it is issued again. When the harness dies or a close ends it without confirmation → `agent_gone` |
| Approval answer | The sidecar's state; whether that request is still open | `done` → `confirmed`. Only `accepted`: written now if the request is open; `not_issued` if it has ended. `possibly_issued` and the request open → wait for a pending confirmation; on recovery issue again **only under the last condition of 1.3**; else it stays in progress until the request settles. `possibly_issued` and the request ended → `request_ended` |
| Stop turn | Whether that turn is still running; how it ended; which action the end names | Still running: a `done` interrupt waits for its turn's end; a pending confirmation follows 1.3; an interrupt needing recovery may be issued again for that exact turn. Not written because a close was read → `confirmed`, `already_ended`. Ended, and **the turn's end names this order, or this order was the only stop issued for that exact turn** → `confirmed`, `stopped`. Ended otherwise → `confirmed`, `already_ended` |
| Close | The sidecar's record; whether that generation's process is there | A recorded outcome is kept. Gone → the daemon sweeps that generation's marker under the close's action id. Its `Swept` event settles the matching close by runtime.md §12.2. There → sent again. What could not be ended → `confirmed`, `failed`, with it |
| Sweep | The record; each named process, checked again (pid, start time, marker, account) at the signal | A recorded outcome is kept. Run again: only a named process that still matches is signalled; per process `ended` / `alive` / `unverifiable` |

For a message, if the sidecar never received the action id after the receipt was committed,
use the "only `accepted`" case for the agent and generation named by the receipt. A missing
id in a readable file establishes this; a file or directory that cannot be read decides
nothing, and the receipt stays in progress.

**Evidence, and what it may confirm.** Evidence is matched to a receipt by the action id it
names, or, where the harness names none, by being the only action issued for that exact
target (agent and generation, and the request or the turn). So matched, it confirms a
receipt that is in progress, **and may promote a final `no_echo`, `agent_gone` or
`request_ended` to `confirmed`**. A turn's end "interrupted" that names no action and has
two stops issued for it confirms neither as `stopped`.

**An input that is gone.** When P was replaced and an accepted action's input is no longer
there, its receipt ends `input_lost`. The dispatch sends a fresh whole `owed` on the
current binding so the sidecar drops the unwritten request it held. An effect that already happened stands. The receipt is found without its input: the
side reads its own receipts in progress, and each says whether its input is still here (for
a message: [chat.md](chat.md) section 4, `in_progress`).

**Resend** is offered only for a final `no_echo`, `agent_gone` or `not_issued` delivery.
Only the user's own messages qualify: an agent's and the system's have no resend. Each may
be resent once, and the new message, the user's too, may in turn qualify (the user's decision
of 2026-12-02). The server checks
the author, the receipt and the absence of a resend in the transaction that writes it.
A resend is a new message (`resend_of`), a new possible effect, and says so. It has the original's place,
text and recipient: an agent named stays that agent, a role is resolved anew when the new
delivery is accepted. Only chat's `resend` writes one ([chat.md](chat.md) section 4).

### 1.5 Void

- The user may ask to void an input **while it has no receipt on the page machine**. The
  page machine sets `void_at` on its own row. This is a request. A message has one
  recipient, so a void is all or nothing.
- The side decides. If it sees `void_at` at step 1: `not_accepted`, `voided`. If it had
  already accepted, the input runs to whatever its end is, uncertainty included, and the
  page shows "void came too late".
- Once a receipt is on the page machine the page does not offer void.
- The page shows "void requested" until the receipt says which it was.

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

**It holds back everything new that comes from the project stream**: taking up an input
(a message written in P included, whichever reaction hands it over), and starting a team
from a delegation, also at the daemon's start.

**It does not hold back**: a team's own messages and work, and delivering a message written
in a machine stream; recovering the teamlead of a working team; reconciling a receipt that
is already `accepted`; cleaning up.

When it holds, in this order:

1. **Project-level state is settled first**, in a transaction of its own: an abandoned
   intent's team, and the team of an intent that is no longer in P, is stopped. **Settled
   means the team's row is `stopped`: that commit is the cut-off** between "accepted before"
   and "refused after".
2. **Inputs are accepted in `ord` order**, one at a time, whichever kind and however they
   arrived. The rule for picking is "this input names my side and has no receipt".

What does not block the queue:

- A message for an agent the daemon sees as busy is not accepted yet; the queue passes over it. For one agent
  the hand-over order is in [chat.md](chat.md) section 3; a message is neither handed over
  nor accepted while another delivery to that agent is in progress (`accepted`). The
  accepting transaction checks that
  ([chat.md](chat.md) section 3.2).
- A held message written in P does not stand in front of a message written in a machine
  stream for the same agent: where project state is not current, the hand-over order is
  taken over the machine-stream messages alone.
- An accepted input waiting for its confirmation does not hold back the next input for another target.
- Stop, close and an approval answer never wait behind a held message.

Rows that arrive as history trigger nothing by arriving ([code.md](code.md) section 2).

### 1.7 When the target is on the page machine

The same path without sync. A gate, approval or operation receipt for something that runs
on the page machine is in M(page machine); a manager's delivery is in P. In both cases the
receipt is a second transaction after the input's.

## 2. The four kinds

### 2.1 Channel message

[chat.md](chat.md). The input is the `message` row; the receipt is `chat_delivery`. A
message whose recipient is the user has no receipt.

### 2.2 Gate answer

**`gate_answer`** (P): `task_id`, `machine_id`, `ord`, `result`: `pass` / `fail`, `text?`
(required for `fail`), `void_at?`.

**`gate_receipt`** (M) — key: `answer_id`, `owner`. `task_id`, `progress`, `reason?`,
`result?`.

Accepted when: the gate is `waiting`, the team is `working`, `void_at` is empty. Then in the
same transaction: `task.state = answered`, `task.result`, `task.answer_id`; a message in the
task's thread to the teamlead; the receipt `confirmed`. All or nothing.

Not accepted: `already_answered`, `not_waiting`, `intent_abandoned`, `voided`, `no_target`.

### 2.3 Approval answer

**`approval`** (M, the request) — key: `id`; `agent_id`, `generation`, `request` name it and
are unique with `owner`. `turn?`, `source?`, `kind`, `summary`, `why?`, `why_kind?`,
`shape`: `options` / `form`, `state`: `pending` / `settled`,
`settled_how?`: `answered` / `withdrawn` / `gone`.

**`approval_answer`** (P): `approval_id`, `machine_id`, `ord`, `option?` or `answer?`,
`void_at?`.

**`approval_receipt`** (M) — key: `answer_id`, `owner`. `approval_id`, `agent_id`,
`generation`, `request`, `progress`, `reason?`, `result?`.

Accepted when: the request is `pending`; the agent is still that generation; the answer
fits; `void_at` is empty; **and no other answer to that request is in flight**.

- **One answer in flight per `(agent, generation, request)`**: an `accepted` receipt. While one is
  in flight, another is `not_accepted`: `already_answered`.
- A final answer is not in flight. Whether another can then be accepted is decided by the
  request alone: it must still be `pending`. (A request the harness still holds open after a
  final `not_issued` or `input_lost` can be answered anew. One that ended cannot.)
- **The request stays `pending` until an answer is `confirmed`** or the sidecar reports it
  settled another way. No uncertain answer closes the card.
- A request already answered refuses a later answer with `already_answered`; one withdrawn
  or gone, with `request_ended`.
- **A request opened by a turn that was already running when its team finished is still a
  request**: it is opened, shown and answered as any other, and blocks `intent done` until
  it settles. A notice of a new request for a generation that is closed is dropped.
- No timeout, with the one exception below (a `denied` request). workriver never answers
  for the user. An agent never answers for another.
- **Two kinds that are not an approval of an operation use this same request, answer and
  receipt** ([sidecar.md](sidecar.md) section 5.5; the user's decisions 91, 92 and 100).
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
  - An answer after the limit is refused like any answer to a request that ended:
    `not_accepted`, `request_ended`; one accepted here and read by the sidecar after the
    limit ends `unconfirmed`, `not_issued`. An answer the sidecar wrote before the limit
    is not cut off by it.
  - Its `confirmed`, `accepted_by_harness` means "the approval was submitted". **The card
    does not show what came of the retry** (a stated limit of decision 92, whose words
    were that it would): no field ties a later command to the click, so the retry, if
    the agent makes one, is a new command in its output and nothing on the card.
  - **The page's sentences for a `denied` card are chosen by the request's `kind`** (the
    i18n dictionaries only): "took effect" would read as "the retry ran", and
    `request_ended`'s "the agent restarted and the request ended with it" is not what an
    error reply to the approval is. The states of 1.2 are unchanged: `confirmed` is
    "took effect" and `unconfirmed` with `request_ended` is "did not take effect"; only
    the words beside them differ. sidecar.md 5.5 has the table.

  Every cell of section 4 holds for both kinds as written; the limit is one more way a
  request ends `withdrawn`.

### 2.4 Operation on an agent

The user may stop any agent's current turn and close any agent. Closing leftover processes
is the user's alone. A teamlead does the first two to its own workers with a local command:
the same handler, the same exact target, the same sidecar record, and a receipt of its own
(below) so the action is durable and can be reconciled without an input row. **That receipt
is written `accepted` in the command's own unit, with the fence for a close, and the
command answers from it at once**; its `order_id` is the action id
([runtime.md](runtime.md) section 12.6).

**A stop and a close wait behind nothing.** The agent's sidecar acts on each when it reads
it, also in the middle of a turn and before a prompt it holds; after a close it writes
nothing more ([runtime.md](runtime.md) section 12.1). With no sidecar connected the receipt
stays "in progress" and a close is not immediate.

**`agent_order`** (P)

| Column | |
|---|---|
| `kind` | `stop` / `close` / `sweep` |
| `machine_id`, `ord`, `void_at?` | |
| `agent_id?`, `generation?` | **Required for `stop` and `close`**: the generation the user saw |
| `turn?` | **Required for `stop`** |
| `processes?` | **Required for `sweep`, not empty**: the list the page showed (pid, start time, marker). There is no "all" |

**`order_receipt`** (M) — key: `order_id`, `owner`. `origin`: `input` (then `order_id` is
the `agent_order`'s id) or `local` (a teamlead's command; `order_id` is made for it).
`kind`, the target as named, `progress`, `reason?`, `result?`, `detail?`.

| Kind | Accepted when | Otherwise |
|---|---|---|
| `stop` | The agent exists on this machine | `no_target`. (An older generation, or one known dead or whose close is accounted for: `confirmed`, `already_ended`, at acceptance. A turn that is not the running one: accepted, and the sidecar says `already_ended`) |
| `close` | The agent exists on this machine and **is that generation** (including if already closed, and **including while it is `starting`**) | `no_target`; `agent_restarted` when it has moved to a newer generation: the user never saw that one, and a stale close never changes it |
| `sweep` | Always; it acts only on the processes it names | Each is checked again at the signal |

**A close of an agent that is starting is accepted and waits as a row** (the user's
decision 86, replacing decision 80: the code `agent_starting` is gone and the page does
not disable Close), for the user's close (W29) and a teamlead's close of a worker (T16)
alike. The fence is set at acceptance. The sidecar gets the close first in what is owed
at its `hello` and closes at once, writing no prompt; one that never connects has its
close settled when the launch deadline fails the launch
([sidecar.md](sidecar.md) section 2.7). A close names an existing generation. A launch already
under way runs to its outcome. A start request saved before the user's close does not
count, by the fence rule below.

**A close is a fence, from the moment it is accepted.** In the accepting transaction:

- the agent's row gets `closed_by`, `closed_generation` and `closed_try` (the start counter
  of its intent, or of its project for a manager, as it stands then);
- for a manager the page machine also writes `project.manager_closed_try` in the project
  stream (a second transaction), so the fence moves with the role.

From then on:

- Recovery leaves that agent alone.
- The same tuple (agent, generation) is carried by the published close and checked again
  when its outcome is recorded.
- **What the user closed, only the user starts again**, and only by a start request of the
  user newer than the close: `intent.human_try` above `closed_try` (for a manager,
  `project.start_try` above `manager_closed_try`). A start request saved before the close
  does not count. The manager's `intent start-again` is refused for a teamlead the user
  closed.
- **The user's close takes over a fence that is not the user's.** When workriver's or an
  agent's close of that generation is accepted and not yet accounted for, the user's close
  is accepted too: `closed_by` becomes `human`, `closed_try` the counter as it stands then,
  and for a manager `project.manager_closed_try` follows from the row. The close is carried
  out once, and every receipt of it is confirmed from its one outcome.
- **Nothing starts the agent while its close is owed**: a new generation is claimed only
  after the close is accounted for, and a start request that arrives meanwhile is kept, not
  used up ([runtime.md](runtime.md) section 12.4).
- An agent that died by itself is recovered as before. A manager stopped because the page
  service stopped was closed by workriver, not by the user: it starts with the service.
- While a teamlead is closed its intent shows it; the workers may finish and deliver what
  they hold.

**After a team is `finished` or `stopped`** nothing spawns or resumes for it
([README.md](README.md) section 5.2 lists what still goes through).

A confirmed close, and a stop that stopped a turn, leave a message in the agent's place
([chat.md](chat.md) section 7); a failed close's message says what is left. A stop that
found nothing to stop and a sweep leave none. The page asks once before a close and not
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
the precondition named, and assertions on the receipt's two columns (an empty result
included), what the page's read call returns, the effects counted on the stand-in, and what
the user can do. N1 runs it with a stand-in runtime and a second data directory; the segment
named in [README.md](README.md) section 9 runs it again for real.

"H" is the page machine, "B" the team's machine. "Operation" covers stop, close and sweep,
each stated.

### 4.1 Online, the target idle

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `accepted` → `confirmed`, `handed`; at that turn's end `answered`, `not_answered` (only with a complete window) or `ended` | At once "not delivered"; then "delivered"; at the end nothing, or "read, not answered" | Accepts, prompts once under the action id, confirms on evidence matched to it, binds the turn then. The user's message with no @ goes to the channel's owner | Nothing |
| Gate answer | `confirmed`, `pass` or `fail`, in one transaction | The gate card with the answer; this "needs you" clears | Completes the gate, posts to the teamlead, writes the receipt, all or nothing | Nothing |
| Approval answer | `accepted` → `confirmed`, `accepted_by_harness` | "in progress", then the card closed. The card stays open until confirmed | Issues the answer once under the action id; settles the request on confirmation | Nothing |
| Operation | **Stop**: `accepted` → `confirmed`, `already_ended` (the sidecar sees no running turn); no message. **Close**: `accepted` → `confirmed`, `closed`, with a message; or `confirmed`, `failed` with what is left, and a message saying so. **Sweep**: `confirmed`, each process's outcome; no message | Stop stays "in progress" while disconnected, then shows the outcome; for a failed close what is left | Stop: nothing to interrupt. Close: sets the fence, closes that generation, sweeps its marker. Sweep: checks each named process at the signal | After a failed close: sweeps what is listed |

### 4.2 The target busy

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Daemon sees busy: no receipt. Only the sidecar sees busy: stays `accepted` | "not delivered: busy" before acceptance; "in progress" after | Before acceptance chat holds it in delivery order; after acceptance the sidecar keeps it until free (1.4) | May void only before acceptance; or "stop turn" |
| Gate answer | `confirmed`, `pass` or `fail` | The gate answered. Its notice to the teamlead: "not delivered: busy" | The gate does not wait for anyone; the notice is a message and waits | Nothing |
| Approval answer | `accepted` → `confirmed`, `accepted_by_harness` | "in progress", then closed | A request is answerable whatever the agent's state, also when the harness is blocked on it | Nothing |
| Operation | **Stop**: `accepted` → `confirmed`; `stopped` when the turn's end names this order or it was the only stop issued for that turn; else `already_ended`. **Close**: `accepted` → `confirmed`, `closed` or `failed`. **Sweep**: `confirmed`, per process, whatever the turn does | "in progress", then the outcome | Stop: interrupts that exact turn. Close: stops the turn, closes, sweeps. Sweep: checks each named process again and signals only a match | After a failed close: sweeps |

### 4.3 The target's machine offline

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | none | At the end of the channel, "not delivered: B offline" | Keeps it in P; no effect anywhere | Nothing; or void |
| Gate answer | none; the gate stays `waiting` | The gate waiting, the answer "not delivered: B offline" | Keeps it in P | Nothing; or void |
| Approval answer | none; the request stays `pending` | The card open, the answer "not delivered: B offline" | Keeps it in P. The agent waits; no timeout | Nothing; or void |
| Operation | none, for stop, close and sweep | "not delivered: B offline" | Keeps it in P; nothing is signalled | Nothing; or void |

### 4.4 Catching up after a reconnect

Several inputs wait. B applies P to the head H reported last, settles project-level state,
then accepts by `ord`.

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Each: as 4.1 or held as 4.2; `not_accepted`, `intent_abandoned`, result empty, when the intent was abandoned meanwhile | Each message's own state | Accepts in `ord`; hands over per agent in the hand-over order | Nothing |
| Gate answer | `confirmed` with `pass`/`fail`; or `not_accepted` with its code, result empty | Each answer's own outcome | Checks the gate as it is now | Reads a refusal's reason |
| Approval answer | `confirmed`, `accepted_by_harness`; `not_accepted`, `already_answered`, when the request was answered meanwhile; `not_accepted`, `request_ended`, when it was withdrawn or its agent restarted. Result empty in both refusals | The outcome; a card already closed stays closed | Checks the request as it is now | Nothing; a new card appears if the harness asks again |
| Operation | **Stop**: for the live generation `accepted` → `confirmed`, `already_ended` when the sidecar sees the turn is over. It stays in progress while disconnected. **Close**: the agent is that generation and live → as 4.1 (`closed`, or `failed` with what is left); already closed → `confirmed`, `closed`; **moved on → `not_accepted`, `agent_restarted`**. **Sweep**: `confirmed`, each named process's outcome | The outcome; for `agent_restarted`: "the agent restarted since; look at it as it is now" | Compares the named turn and generation with the present ones; signals only named processes that still match | After `agent_restarted`: closes the present generation if still wanted |

### 4.5 The target is gone

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | To a named agent with a close accepted: `not_accepted`, `agent_closed`. To a named worker whose team is stopped and whose close has yet to be accepted: `not_accepted`, `intent_abandoned`. To an agent that never was on that side: `no_target`. To the owner of a stopped team: `intent_abandoned`. Result empty | "did not take effect" with the reason. The message stays in the channel | Does not pass it to anyone else | @ someone else, or nothing |
| Gate answer | `not_accepted`: `already_answered`, `not_waiting`, `intent_abandoned`, `no_target`. Result empty | The reason on the answer | Nothing | Nothing |
| Approval answer | The request was answered: `not_accepted`, `already_answered`. Withdrawn, or its agent restarted or closed: `not_accepted`, `request_ended`. No such request: `no_target`. Result empty | "did not take effect: …"; the card is already closed | Nothing | Nothing |
| Operation | **Stop**: known agent, closed or restarted → `confirmed`, `already_ended`; unknown → `not_accepted`, `no_target`. **Close**: already closed → `confirmed`, `closed`; newer generation → `not_accepted`, `agent_restarted`; unknown → `no_target`. **Sweep**: `confirmed`; a named process that is gone is `ended`, one that no longer matches is not signalled and is `unverifiable` | The outcome or the reason | Signals nothing that does not match exactly | Nothing; or acts on the present generation |

### 4.6 A void racing the execution

A void can be asked only while no receipt is on the page machine. Until the receipt arrives
the page shows "void requested" in every cell.

**The void is seen at acceptance**

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `not_accepted`, `voided`; result empty | "voided", the message struck through | No prompt; nothing more | Nothing |
| Gate answer | `not_accepted`, `voided`; the gate still `waiting`, nothing of it changed | "voided"; the gate still needs the user | No effect | Answers again when ready |
| Approval answer | `not_accepted`, `voided`; the request still `pending` | "voided"; the card still open | Nothing issued | Answers again |
| Operation | `not_accepted`, `voided`, for stop, close and sweep | "voided" | Nothing signalled, no fence set | Nothing |

**The side had already accepted**

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Unchanged: `accepted`, then whatever its end is (`confirmed`, `handed`; or a final `unconfirmed`) | "void came too late: it was already taken up", then that message's own state | Carries the delivery on by the ordinary rules | Writes a new message if the effect is unwanted |
| Gate answer | `confirmed`, the result stands (the gate was completed in the accepting transaction) | "void came too late: the gate was answered" | Nothing more | Tells the teamlead |
| Approval answer | Runs on: `confirmed`, or a final `unconfirmed` by 1.4 | "void came too late", then that outcome | Carries the answer on by the ordinary rules | Nothing |
| Operation | Stop: on to `stopped` or `already_ended`. Close: on to `closed` or `failed`. Sweep: on to its per-process outcome | "void came too late", then the outcome | Carries the operation on | Starts the agent again if the close was unwanted |

### 4.7 The target machine's daemon restarts

After the restart nothing new from P is taken up until project state is current again; a
receipt already `accepted` is reconciled at once. The sidecar kept running.

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Held: none, then as 4.1. Accepted before the restart: record `done` → `confirmed`, `handed`; only `accepted` → written when the write checks of 1.4 pass and the sidecar sees no running turn or open request, one prompt in all; `possibly_issued` with its confirmation still pending → stays `accepted`, then the outcome of the original write. If confirmation can no longer come, apply 1.4 | "not delivered", or "in progress" then the mark; for `no_echo` "cannot be confirmed" with Resend | Reconciles by the action id | For `no_echo`: looks at the output; resends or not |
| Gate answer | None, or `confirmed`; never in between | As before the restart | One transaction: whole or not at all; an untaken answer is taken up when project state is current | Nothing |
| Approval answer | Record `done` → `confirmed`. Only `accepted`: written now if the request is open; `not_issued` if it ended. `possibly_issued`, request open → wait while this sidecar can still receive confirmation; if confirmation is lost, issue again only under 1.3's last condition, else stay in progress. `possibly_issued`, request ended → `request_ended` | "in progress", then the outcome; the card open until confirmed | Reconciles by the record and the open requests | Nothing; a new card appears if needed |
| Operation | **Stop**: the same sidecar keeps a pending confirmation; a recorded interrupt waits for the turn's end. Then as 4.2. **Close**: a recorded outcome is kept; sent again if that generation's process is there; `closed`, or `failed` with what is left. **Sweep**: a recorded outcome is kept; else run again on the same list; a process whose identity changed is not signalled and is `unverifiable` | "in progress", then the outcome | Reconciles from the record, the turn, the process, the named list | After a failed close: sweeps |

### 4.8 The target's sidecar restarts

The sidecar's record is durable. The harness may or may not have survived. When only the
harness dies, the surviving sidecar reports all unfinished requests before `state stopped`,
then releases its lock and exits (runtime 12.3). The gone results are those of 4.9.

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Record `done` → `confirmed`, `handed`. Only `accepted` and the same generation alive → written when the write checks of 1.4 pass and the sidecar sees no running turn or open request. `possibly_issued` and the harness alive → `no_echo`, final, unless the harness deduplicates (then issued again); a later turn's end that names it promotes it to `confirmed`. Harness gone → 4.9 | "in progress", then the mark; for `no_echo` "cannot be confirmed" with Resend | Reconciles from the record | For `no_echo`: looks; resends or not |
| Gate answer | Unchanged: the gate's receipt and the gate are as before | No change | No sidecar is involved in a gate | Nothing |
| Approval answer | Record `done` → `confirmed`. Only `accepted`: written now if the request is open, `not_issued` if it ended. `possibly_issued`: request open → by 1.3's last condition, else in progress; request ended → `request_ended` | "in progress", then the outcome | Reconciles from the record and the open requests; never decides from "the request is not there" alone whether the answer was issued | Nothing; a new card appears if needed |
| Operation | **Stop**: the turn may have survived: a `done` interrupt is not repeated; otherwise a still-needed interrupt may be sent again for that turn under 1.3; `stopped` only on evidence matched to this order, else `already_ended`. **Close**: sent again; `closed`, or `failed` with the reason and what is left. **Sweep**: run again on the same list | "in progress", then the outcome | As 4.7 | After a failed close: sweeps |

### 4.9 The sidecar and the agent are both gone

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Not yet accepted: none; a role recipient is resolved to whoever holds the role when it is accepted; a named one waits for that agent's recovery. **Accepted: it never moves to another agent.** Record `done` (the record survived) → `confirmed`, `handed`. Only `accepted` → `not_issued`. `possibly_issued` → `agent_gone` | "not delivered"; or "did not take effect: it did not reach the agent"; or "cannot be confirmed: the agent went away", the agent's present state, its output since it recovered, Resend | Recovers a manager or teamlead that died by itself (a worker: its teamlead decides; one the user closed: nobody). Hands nothing again | Looks at the output; resends or not |
| Gate answer | Unchanged | No change | Nothing | Nothing |
| Approval answer | Not yet accepted: `not_accepted`, `request_ended`. Accepted: record `done` → `confirmed`; only `accepted` → `not_issued`; `possibly_issued` → `request_ended`. The request is `settled`, `gone` | "took effect", or "did not take effect: the agent restarted and the request ended with it" | Marks the request gone | Nothing; a new card appears if the recovered agent asks again |
| Operation | **Stop**: a recorded outcome is kept; else `confirmed`, `already_ended`. **Close**: a recorded outcome is kept; else `confirmed`, `closed`, with any leftover processes in `detail`. **Sweep**: the captured list only; `confirmed`, per process | The outcome; leftovers listed | Close: the fence stays, so recovery does not bring that agent back | Sweeps what is left |

### 4.10 The page machine is switched (the previous service stopped)

The user stopped the page service on A and ran `workriver serve` on B. B took A's final
project stream and A's own stream before serving ([sync.md](sync.md) section 5.1). **Every
receipt that exists is kept as it is.** Only outstanding rows go on, by the ordinary rules.
A clean stop closed A's managers after their turns; a killed service can leave receipts
`accepted`.

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | To a team: unchanged. To A's manager, already `confirmed` in P: unchanged. To `manager` (the role), not yet accepted: accepted by B for its manager. **To A's manager by name: never B's manager**; `not_accepted`, `agent_closed`, once A's stream shows that agent closed. **Left `accepted` by a killed service: B writes that receipt (it is in P, which B now writes) and ends it `unconfirmed`, `agent_gone`.** B cannot see A's action record, which is a file on A, so it does not choose `not_issued` | On B, each message's own state | A's facts come from A's own stream; nothing is guessed. A delivery left `accepted` is ended by B as `agent_gone`, offered with Resend | For `agent_gone`: Resend or not. To reach the manager by name: @ the new one |
| Gate answer | Unchanged: existing receipts stand; an outstanding answer is taken up by the team's machine whichever machine wrote P | On B, the same state as on A | Receipts flow to B | Nothing |
| Approval answer | For a team's agent: unchanged. For a request of A's manager: an existing receipt stands; an outstanding answer follows 4.9 on A, from A's own facts | The outcome | A marks its closed managers' requests gone | Nothing |
| Operation | For a team's agent: unchanged. For an agent on A: an existing receipt stands; an outstanding one is answered by A as any machine does, on the exact target (stop → `already_ended`; close → `closed`, or `agent_restarted`; sweep → per process) | The outcome | A manager the user had closed stays closed on B (`manager_closed_try` is in P) | Nothing |

While no page service runs anywhere, no input can be written.

### 4.11 Emergency activation

A cannot be reached. The user confirmed on B. B continues P from its own watermark; **what A
wrote after it is void**. No compensation, no lookup, no list.

**The input was in the voided tail**

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | On B: no input, no receipt. On a team machine that had it: not acted on → gone with B's P; in flight → `unconfirmed`, `input_lost`; already `confirmed` → that row stays in its stream, with no input to belong to | Nothing: the message is not there | Dispatches nothing for it. The turn it may have started is not undone | Writes it again if still wanted |
| Gate answer | On B: none. On the team machine: not acted on → gone, the gate still `waiting`; acted on → the gate stays `answered`, its receipt stays, its answer is gone | The gate as it is: waiting, or answered with no answer to show | Nothing | Answers again if the gate still waits |
| Approval answer | On B: none. On the agent's machine: not acted on → gone; in flight → `input_lost`; taken by the harness → stays. **The request is whatever the sidecar says it is**: nothing is assumed | The card open only if the request is still `pending` | Dispatches nothing for it | Answers again if the card is open |
| Operation | On B: none, and no new receipt appears. On the agent's machine: not acted on → nothing happened; acted on → the agent stays stopped or closed (the fence stays), the receipt stays in its stream | The agent as it is | No replay | Starts the agent again if that close is unwanted |

**The input had synced before the watermark**

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | To a team: as it was; an outstanding one goes through the ordinary gate. **To `manager`, where A's receipt was in the voided tail: B's manager is handed it again** (a second effect; nothing shows the first) | Its state on B | Accepts it as a message without a receipt | Nothing; this is accepted |
| Gate answer | As it was; an outstanding one is taken up by the ordinary gate | Its state | Nothing special; nothing is retried for a vanished input | Nothing |
| Approval answer | As it was | Its state | Nothing special | Nothing |
| Operation | As it was | Its state | Nothing special | Nothing |

When A returns it sees the higher number, stops its page service, drops its tail and takes P
whole.

### 4.12 Arriving twice

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | One receipt per `(message, recipient)` on the side it names; a second arrival finds it, whatever state it is in. It stays the only action; it is issued again only by 1.3 | Nothing new | A repeated packet is skipped by `seq` and `id`; one prompt effect in all | Nothing |
| Gate answer | The same answer twice: unchanged. Two different answers: the first by `ord` `confirmed`; the second `not_accepted`, `already_answered` | Both, each with its outcome | Nothing more | Nothing |
| Approval answer | The same answer twice: unchanged; **one answer effect** on the harness, even where 1.3 allows the write to be repeated. Two different answers: the first is in flight (an unresolved possibly issued one too); the second `not_accepted`, `already_answered` | Both, each with its outcome | One answer in flight per request | Nothing |
| Operation | One receipt. No new target is ever touched. A process that still matches may be signalled again by a repeat; one interrupt effect on a turn, one closed generation | Nothing new | The receipt's key and the action id | Nothing |

### 4.13 Out of order

Under one page machine P is applied in order and the gate of 1.6 is closed until it is
complete, so a lower `ord` cannot arrive after a higher one was accepted. What does happen:

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | A lower `ord` passed over because its agent was busy is handed over later, in the hand-over order ([chat.md](chat.md) section 3). After an emergency the `ord` and project-channel `pos` numbers of the voided tail are used again; ids keep them apart | The channel in `pos` order. A read or mark-read carrying another page machine (its number **and** its machine) is refused and the page reloads | Picks "names my side, no receipt" in `ord` every time | Nothing |
| Gate answer | Checked against the gate as it is: `confirmed` with its result, or `not_accepted` with its code and no result | Its outcome | The same picking | Nothing |
| Approval answer | Each names its request. For a pending request: 4.1. For one answered: `already_answered`; ended: `request_ended`. Two for one request: 4.12 | Its outcome | The same picking | Nothing |
| Operation | A stop then a close of the same generation: each is accepted; the stop may still be in progress while the close goes on; the stop ends `stopped` or `already_ended`, the close `closed` or `failed`. A close then a stop: `confirmed`, `already_ended`. A stop the sidecar reads after the close gets that result from S5. When only the fence exists, the timing at acceptance is open (runtime 12.6). A close of G after the agent reached G+1: `not_accepted`, `agent_restarted` | Its outcome | The same picking | Nothing; or closes the present generation |
