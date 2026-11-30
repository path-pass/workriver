# next, revision 3.1: the user's inputs

**Status: FIXED NOW.** The main document is [README.md](README.md).

An **input** is something the user does on the page that must take effect on a row another
side owns. There are four kinds: a channel message, a gate answer, an approval answer, an
operation on an agent. Each has its own table, target, handler and result. They share the
shape of section 1 and nothing else.

## 1. The shared shape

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
| `ord` INTEGER | The order the user wrote inputs in. Taken from the `counter` row of P in the input's own transaction; one counter for the four kinds; it goes with the role. Ids and clocks are not used |
| The side that must answer | For a gate answer, an approval answer, an operation: `machine_id`, the owner of the target row as the page machine sees it. For a message: `recipient_side`, `hub` when the recipient is the manager, else the team's machine ([chat.md](chat.md) section 2) |
| `void_at?` | The user's request to void it (1.5) |

- **Only a receipt whose `owner` is the side the input names is read.** A manager's delivery
  is in P; every other receipt is in the named machine's stream.
- Every receipt carries the input's id and the exact target it acted on, so the action can
  still be reconciled when its input is no longer there.

### 1.2 Progress and result are two columns; the page shows five states **[one-way]**

Stored:

| `progress` | `reason` | Means |
|---|---|---|
| (no receipt) | | The side has not taken it up |
| `not_accepted` | a code | The side looked and will not act |
| `accepted` | | The side has taken it up and is acting |
| `confirmed` | | The action happened; `result` says how |
| `unconfirmed` | empty | Handed on, no confirmation yet; the system is reconciling |
| `unconfirmed` | a code | Reconciling ended without a confirmation. Final |

- `result` exists only with `confirmed` and is the action's own:

| Kind | Result |
|---|---|
| Message | `handed`; after that turn ended `answered`, `not_answered` or `ended` ([chat.md](chat.md) 3.2) |
| Gate answer | `pass` / `fail` |
| Approval answer | `accepted_by_harness` |
| Stop turn | `stopped` (only on evidence) / `already_ended` |
| Close | `closed` / `failed` + why |
| Close leftover processes | per process: `ended` / `alive` / `unverifiable` |

- **After `accepted` a receipt never becomes `not_accepted`.**
- A later fact from the target may still turn a final `unconfirmed` into `confirmed`
  (1.4); nothing else changes a final receipt.

**What the page shows** is one of five, computed from the two columns and the reason:

| The page | Stored |
|---|---|
| **not delivered** (with why, when known: the machine is offline; the agent is busy) | no receipt |
| **in progress** | `accepted`; or `unconfirmed` with no reason |
| **took effect**, with the result | `confirmed` |
| **did not take effect**, with the reason | `not_accepted`; or `unconfirmed` with a reason of the kind "nothing happened" |
| **cannot be confirmed** (rare), with **Resend** for a message | `unconfirmed` with a reason of the kind "it may have happened" |

**The reason codes.** A fixed set. Each says which of the two it is and whether the user has
anything to do.

| Code | When | The page says | Shown as | The user |
|---|---|---|---|---|
| `no_target` | At acceptance: no such gate, request or agent on this side | "it is not there" | did not take effect | Nothing |
| `agent_closed` | At acceptance: the agent named is closed | "the agent is closed" | did not take effect | @ someone else |
| `agent_restarted` | At acceptance: the input names a generation the agent has left | "the agent restarted since; look at it as it is now" | did not take effect | Acts again if still wanted |
| `intent_abandoned` | At acceptance: the intent is abandoned, or gone from P; the team is stopped | "the intent is abandoned" | did not take effect | Nothing |
| `voided` | At acceptance: `void_at` is set | "voided" | did not take effect | Nothing |
| `already_answered` | At acceptance: the gate has its answer; or another answer to this request is in flight or confirmed | "answered by another answer" | did not take effect | Nothing |
| `not_waiting` | At acceptance: the gate is dropped or not waiting yet | "the gate is not waiting" | did not take effect | Nothing |
| `misfit` | At acceptance: the option is not offered, or the answer does not fit the form | "the answer does not fit the request" | did not take effect | Answers again |
| `not_visible` | At acceptance: the recipient may not read that place now (a blind review) | "not visible to it during its review" | did not take effect | @ it later |
| `request_ended` | The request ended first: at acceptance (withdrawn, settled), **or after acceptance (the agent restarted)** | "the agent restarted and the request ended with it" (or "the harness withdrew the request") | **did not take effect** | Nothing; a new card appears if the agent still needs it |
| `not_issued` | After acceptance: it is known that nothing was given to the harness | "it did not reach the agent" | did not take effect | Writes it again if still wanted |
| `no_echo` | After acceptance: possibly given; the harness is alive and nothing shows it took it | "could not confirm" | cannot be confirmed | Looks at the agent's output; Resend or not |
| `agent_gone` | After acceptance: possibly given; the sidecar and the agent are gone | "could not confirm: the agent went away" | cannot be confirmed | Looks at the recovered agent's output; Resend or not |
| `input_lost` | After acceptance: the input itself was voided by an emergency while the action was in flight | (not shown: there is no input to show it on) | — | Nothing |

An approval answer whose agent restarted reads "did not take effect: the agent restarted
and the request ended with it", never "not accepted".

### 1.3 The four steps of a handler, and what the sidecar must keep **[one-way]**

1. **Accept**, in one transaction: check that the target is exactly what the input names and
   still what the user saw; write the receipt `accepted`, or `not_accepted` with a code.
2. **Act**, outside any transaction, carrying the **action id** (the input's id; for a
   message the message's id and recipient) and the exact target.
3. **Confirm or not.**
4. **Record**, in one transaction: `confirmed` with the result, or `unconfirmed`.

A gate answer has no external effect: steps 1 and 4 are one transaction.

**An action id does not prove an effect.** The sidecar keeps, per action id, durably:

| State | Written |
|---|---|
| `accepted` | When the command arrives |
| `possibly_issued` | **Before** it writes to the harness |
| `done` + outcome | When the harness's own confirmation is in |

- A repeat of a `done` id gets that outcome.
- An id that is only `accepted` was never written: it is written now.
- **An id marked `possibly_issued` is issued again only when** the harness deduplicates it by
  that id, **or** the effect is idempotent on its exact target (a stop of a named turn, a
  close of a named generation), **or** the target shows it is still waiting and takes one
  answer only (an approval request still pending). Otherwise it is not issued again.
- Which of these a real harness gives is N2's and N3's to show. The rule has a branch for
  each; N1's stand-in can lose the confirmation without losing the effect, and the tests
  count effects, not ids.

### 1.4 Reconciling

`unconfirmed` with no reason is not left for the user. The side reconciles it against facts,
at once and again whenever the sidecar reconnects or the daemon starts. Nothing is redone
before reconciling. **While the sidecar cannot be reached the receipt stays "in progress"**;
it becomes final when the sidecar answers or is known dead.

| Kind | The facts | Outcome |
|---|---|---|
| Message | The sidecar's state for the action id; the echo; a turn's end that names the action | `done` → `confirmed`, `handed`. Only `accepted` → written now. `possibly_issued`, harness alive, no echo → `no_echo`. `possibly_issued`, sidecar and agent gone → `agent_gone`. Never marked, agent gone → `not_issued` |
| Approval answer | The sidecar's state; whether the request is still pending | `done` → `confirmed`. Still pending → issued again. The request no longer exists → `request_ended` |
| Stop turn | Whether that turn is still running; how it ended | Still running → sent again. Ended, and the record or the turn's end says "interrupted" → `confirmed`, `stopped`. Ended otherwise → `confirmed`, `already_ended` |
| Close | Whether that generation's process is there | Gone → `confirmed`, `closed`. There → sent again |
| Sweep | Each named process, checked again (pid, start time, marker) | Run again: nothing but the named processes is signalled; per process `ended` / `alive` / `unverifiable` |

**Evidence from the target overrides the receipt.** A turn's end that names the prompt
confirms a delivery that was `no_echo`; the harness's notice that a request was answered
confirms the one answer in flight; a turn's end "interrupted" confirms a stop whose reply
was lost.

**An input that is gone.** When P was replaced and an accepted action's input is no longer
there: if the sidecar's record shows the outcome, the receipt is completed with it; else it
ends `input_lost`. Nothing is dispatched for an input that is gone.

**Resend** is offered only for a message whose delivery is final and either "cannot be
confirmed" or "did not take effect" after acceptance. The server checks that again in the
transaction. A resend is a new message (`resend_of`), a new possible effect, and says so.

### 1.5 Void

- The user may ask to void an input **while it has no receipt on the page machine**. The
  page machine sets `void_at` on its own row. This is a request. A message has one
  recipient, so a void is all or nothing.
- The side decides. If it sees `void_at` at step 1: `not_accepted`, `voided`. If it had
  already accepted, the input runs to its end and the page shows "void came too late".
- Once a receipt is on the page machine the page does not offer void.
- The page shows "void requested" until the receipt says which it was.

### 1.6 The gate that releases effects, and the order **[one-way]**

One predicate, **project state is current**, on every machine:

- On a machine that is not the page machine: a connection from the page machine with the
  highest number this machine has seen is open; the apply of P is not stopped; this copy of
  P is based on the present schema and is not waiting to be replaced; and P's progress here
  equals the head the page machine reported **last**.
- On the page machine: its page service is running and its own number is the highest it has
  seen.

**It holds back two things and nothing else**: taking up an input, and starting a team from
a delegation.

**It does not hold back**: a team's own messages and work; recovering the teamlead of a
working team; reconciling a receipt that is already `accepted`; cleaning up.

When it holds, in this order:

1. **Project-level state is settled first.** An abandoned intent's team, and the team of an
   intent that is no longer in P, is stopped. **Settled means the team's row is `stopped`:
   that commit is the cut-off** between "accepted before" and "refused after".
2. **Inputs are accepted in `ord` order**, one at a time, whichever kind and however they
   arrived. The rule for picking is "this input names my side and has no receipt".

What does not block the queue:

- A message for a busy agent is not accepted yet; the queue passes over it. For one agent
  the hand-over order is in [chat.md](chat.md) section 3; a message is never handed over
  while an earlier one for that agent is accepted and not yet issued.
- An accepted input waiting for its confirmation does not hold back the next.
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
same transaction: `task.state = answered`, `task.result`, `task.answer_id`; a system message
in the task's thread to the teamlead; the receipt `confirmed`.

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

- **One answer in flight per `(agent, generation, request)`.** While one is `accepted` or
  being reconciled, another is `not_accepted`: `already_answered`. An answer that ended
  without being issued (`not_issued`, `request_ended`, `input_lost`) is not in flight: the
  request can be answered again.
- **The request stays `pending` until an answer is `confirmed`** or the sidecar reports it
  settled another way. No uncertain answer closes the card.
- No timeout. workriver never answers for the user. An agent never answers for another.

### 2.4 Operation on an agent

The user may stop any agent's current turn and close any agent. Closing leftover processes
is the user's alone. A teamlead does the first two to its own workers with a local command:
the same handler, the same exact target, the same action record, an action id made for it,
and no input row.

**`agent_order`** (P)

| Column | |
|---|---|
| `kind` | `stop` / `close` / `sweep` |
| `machine_id`, `ord`, `void_at?` | |
| `agent_id?`, `generation?` | **Required for `stop` and `close`**: the generation the user saw |
| `turn?` | **Required for `stop`** |
| `processes?` | **Required for `sweep`, not empty**: the list the page showed (pid, start time, marker). There is no "all" |

**`order_receipt`** (M) — key: `order_id`, `owner`. `kind`, the target as named, `progress`,
`reason?`, `result?`, `detail?`.

| Kind | Accepted when | Otherwise |
|---|---|---|
| `stop` | The agent exists on this machine | `no_target`. (A turn that is not the current one, or an older generation: accepted, and the result is `already_ended`) |
| `close` | The agent exists on this machine and **is that generation**, or is already closed | `no_target`; `agent_restarted` when it has moved to a newer generation: the user never saw that one |
| `sweep` | Always; it acts only on the processes it names | Each is checked again before any signal |

**A close is a fence, from the moment it is accepted.** In the accepting transaction the
agent's row gets `closed_by` and `closed_generation`. From then on:

- Recovery leaves that agent alone.
- **A launch that is under way loses.** A start writes the agent's row `starting` with its
  generation before it spawns; when the spawn returns, the completion goes through only if
  the row is still `starting` for that generation. If a close came between, the process just
  spawned is ended and accounted for in the close's outcome.
- The same check is made again when the close is dispatched and when it is recorded.
- **What the user closed, only the user starts again**: "start again" on the project
  (its manager) or the intent (its teamlead). The manager's `intent start-again` is refused
  for a teamlead the user closed. An agent that died by itself is recovered as before.
- While a teamlead is closed its intent shows it; the workers may finish and deliver what
  they hold.

A confirmed stop or close leaves a system message in the agent's place
([chat.md](chat.md) section 7). The page asks once before a close and not before a stop.

## 3. What is not an input

- Abandoning, superseding, splitting, delegating an intent, starting again: these change the
  `intent` or `project` row itself. What a team machine does about it is settling
  project-level state.
- A merge: the manager writes `merge`.
- The user's view of a finding, a request to the teamlead: said in a channel.
- "Detect again" on the machine page: a fetch ([permissions.md](permissions.md)).

## 4. The case table

Four kinds × thirteen situations: 52 cells. Each cell is an acceptance case: N1 runs it with
a stand-in runtime and a second data directory; the segment named in
[README.md](README.md) section 9 runs it again for real.

"H" is the page machine, "B" the team's machine. Each cell gives: the receipt's two columns;
what the page shows; what the system does by itself; what the user must do.

### 4.1 Online, the target idle

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | `accepted` → `confirmed`, `handed`; at that turn's end `answered`, `not_answered` or `ended` | The message at once, "not delivered"; then "delivered"; at the end nothing, or "read, not answered" | Accepts, prompts under the action id, confirms on the harness's evidence; binds the turn then. A message from the user with no @ goes to the channel's owner | Nothing |
| Gate answer | `confirmed`, `pass` or `fail`, in one transaction | The gate card with the answer; this "needs you" clears | Completes the gate, posts to the teamlead, writes the receipt, all or nothing | Nothing |
| Approval answer | `accepted` → `confirmed`, `accepted_by_harness` | "in progress", then the card closed. The card stays open until confirmed | Issues the answer under the action id; settles the request on confirmation | Nothing |
| Agent operation | **Stop**: `confirmed`, `already_ended` (no turn runs). **Close**: `accepted` → `confirmed`, `closed`; or `failed` with what is left. **Sweep**: `confirmed`, each process's outcome | The outcome on the agent; a system message in its place | Stop: nothing to interrupt. Close: sets the fence, closes that generation, sweeps its marker. Sweep: checks each named process, then signals | After a failed close: sweeps what is listed |

### 4.2 The target busy

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | none while busy; then as 4.1 | "not delivered: busy" | Holds it; hands it over when the agent is idle, in the hand-over order. Never interrupts | Nothing; or "stop turn" |
| Gate answer | `confirmed`, `pass` or `fail` | The gate answered. Its notice to the teamlead: "not delivered: busy" | The gate does not wait for anyone; the notice is a message and waits | Nothing |
| Approval answer | `accepted` → `confirmed`, `accepted_by_harness` | "in progress", then closed | A request is answerable whatever the agent's state, also when the harness is blocked on it | Nothing |
| Agent operation | **Stop**: `accepted` → `confirmed`, `stopped` when the turn's end says interrupted, else `already_ended`. **Close**: `accepted` → `confirmed`, `closed` or `failed`. **Sweep**: `confirmed`, per process; it does not depend on the turn | "in progress", then the outcome | Stop: interrupts that exact turn and reads the outcome from the turn's end. Close: stops the turn, closes, sweeps | After a failed close: sweeps |

### 4.3 The target's machine offline

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | none | At the end of the channel, "not delivered: B offline" | Keeps it in P; no effect anywhere until B is back | Nothing; or void |
| Gate answer | none; the gate stays `waiting` | The gate waiting, the answer "not delivered: B offline" | Keeps it in P | Nothing; or void |
| Approval answer | none; the request stays `pending` | The card open, the answer "not delivered: B offline" | Keeps it in P. The agent waits; no timeout | Nothing; or void |
| Agent operation | none, for stop, close and sweep alike | "not delivered: B offline" | Keeps it in P; nothing is signalled | Nothing; or void |

### 4.4 Catching up after a reconnect

Several inputs wait. B applies P to the head H reported last, settles project-level state,
then accepts by `ord`.

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Each: as 4.1 or held as 4.2; `not_accepted`, `intent_abandoned`, with no result, when the intent was abandoned meanwhile | Each message's own state; those to a busy agent stay "not delivered: busy" | Accepts in `ord`; hands over per agent in the hand-over order | Nothing |
| Gate answer | `confirmed` with `pass`/`fail`; or `not_accepted` with its code and **no result** | Each answer's own outcome | Checks the gate as it is now | Reads a refusal's reason |
| Approval answer | `confirmed`, `accepted_by_harness`; or `not_accepted`, `request_ended` (withdrawn meanwhile) with no result | The outcome; a card already closed stays closed | Checks the request as it is now | Nothing; a new card appears if the harness asks again |
| Agent operation | **Stop**: `confirmed`, `already_ended` (that turn is over). **Close**: `confirmed`, `closed`, when the agent is that generation or already closed; **`not_accepted`, `agent_restarted`, when it has moved on**. **Sweep**: `confirmed`, each named process's outcome | The outcome; for `agent_restarted`: "the agent restarted since; look at it as it is now" | Compares the named turn and generation with the present ones; signals only named processes that still match | After `agent_restarted`: closes the present generation if still wanted |

### 4.5 The target is gone

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | To a named agent that is closed: `not_accepted`, `agent_closed`. To an agent that never was on that side: `no_target`. To the owner of a stopped team: `intent_abandoned`. No result in any | "did not take effect" with the reason. The message stays in the channel | Does not pass it to anyone else | @ someone else, or nothing |
| Gate answer | `not_accepted`: `already_answered`, `not_waiting` (dropped, or not waiting yet), `intent_abandoned`, `no_target`. No result | The reason on the answer | Nothing | Nothing |
| Approval answer | `not_accepted`, `request_ended` (answered, withdrawn, or the agent restarted or closed before acceptance); `no_target`. No result | "did not take effect: …"; the card is already closed | Nothing | Nothing |
| Agent operation | **Stop**: known agent, closed or restarted → `confirmed`, `already_ended`; unknown agent → `not_accepted`, `no_target`, no result. **Close**: already closed → `confirmed`, `closed`; newer generation → `not_accepted`, `agent_restarted`; unknown → `no_target`. **Sweep**: `confirmed`; a named process that is gone is `ended`, one that no longer matches is not signalled and is `unverifiable` | The outcome or the reason | Signals nothing that does not match exactly | Nothing; or acts on the present generation |

### 4.6 A void racing the execution

A void can be asked only while no receipt is on the page machine.

| Kind | The void is seen at acceptance | The side had already accepted |
|---|---|---|
| Message | `not_accepted`, `voided`. Page: "voided", struck through. System: nothing more. User: nothing | Unchanged (`accepted` or `confirmed`, `handed`). Page: "void came too late: already handed to …". System: nothing more. User: writes a new message if the effect is unwanted |
| Gate answer | `not_accepted`, `voided`; the gate still waits. Page: "voided". User: answers again when ready | `confirmed`, the result stands. Page: "void came too late: the gate was answered". User: tells the teamlead |
| Approval answer | `not_accepted`, `voided`; the card stays open. User: answers again | Runs to `confirmed`, or to `request_ended`. Page: "void came too late", then that outcome. User: nothing |
| Agent operation | `not_accepted`, `voided`, for stop, close, sweep. Nothing is signalled | Stop: runs to `stopped` or `already_ended`. Close: to `closed` or `failed`. Sweep: to its per-process outcome. Page: "void came too late", then the outcome. User: starts the agent again if the close was unwanted |

In both columns the page shows "void requested" until the receipt arrives.

### 4.7 The target machine's daemon restarts

After the restart nothing new is taken up until project state is current again; a receipt
already `accepted` is reconciled at once.

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Held: none, then as 4.1. Accepted before the restart: `accepted` → `confirmed`, `handed` when the sidecar's record says `done`; written now when only `accepted`; `no_echo` when `possibly_issued` and nothing shows it | "not delivered", or "in progress" then the mark; for `no_echo` "cannot be confirmed" with Resend | The sidecar kept running and reconnects; reconciles by the action id. Exactly one prompt reaches the harness in the first two cases | For `no_echo`: looks at the output; resends or not |
| Gate answer | None, or `confirmed`; never in between | As before the restart | One transaction: whole or not at all; an untaken answer is taken up when project state is current | Nothing |
| Approval answer | `accepted` → `confirmed` when the record says `done`; issued again when the request is still pending; `request_ended` when the request was withdrawn meanwhile | "in progress", then the outcome; the card open until confirmed | Reconciles by the record and the pending set | Nothing; a new card appears if needed |
| Agent operation | **Stop**: sent again if the turn still runs; `confirmed`, `stopped` on evidence, else `already_ended`. **Close**: sent again if the process is there; `confirmed`, `closed`. **Sweep**: run again on the same list; `confirmed`, per process | "in progress", then the outcome | Reconciles from the turn, the process, the named list. A sweep run twice signals only what still matches | Nothing |

### 4.8 The target's sidecar restarts

The sidecar's record of actions is durable. The harness may or may not have survived.

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Record `done` → `confirmed`, `handed`. Only `accepted` → written now, `confirmed`. `possibly_issued` and the harness alive → **`unconfirmed`, `no_echo`** (final; a later turn's end that names it makes it `confirmed`). `possibly_issued` and the harness gone → 4.9 | "in progress", then the mark; for `no_echo` "cannot be confirmed" with Resend | Reconciles from the record. Does not issue a `possibly_issued` prompt again | For `no_echo`: looks; resends or not |
| Gate answer | Not touched: the gate's receipt stays as it was | No change on the page | No sidecar is involved in a gate | Nothing |
| Approval answer | Record `done` → `confirmed`. Request still pending → issued again. Request no longer exists → `unconfirmed`, `request_ended` | "in progress", then the outcome; "did not take effect: the agent restarted and the request ended with it" | Reconciles from the record and the pending set | Nothing; a new card appears if needed |
| Agent operation | **Stop**: the turn may have survived: sent again (idempotent on the named turn); `stopped` only on evidence, else `already_ended`. **Close**: sent again; `confirmed`, `closed` or `failed`. **Sweep**: run again on the same list | "in progress", then the outcome | As 4.7 | After a failed close: sweeps |

### 4.9 The sidecar and the agent are both gone

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Held: none; handed to the agent once it is recovered (a role recipient: to whoever holds the role then). Accepted, never marked: `unconfirmed`, `not_issued`. `possibly_issued`: **`unconfirmed`, `agent_gone`** | "not delivered"; or "did not take effect: it did not reach the agent"; or "cannot be confirmed: the agent went away", the agent's present state, a link to its output since it recovered, Resend | Recovers a manager or teamlead that died by itself (a worker: its teamlead decides; one the user closed: nobody). Does not hand a `possibly_issued` message again | Looks at the output; resends or not |
| Gate answer | Not touched | No change | Nothing | Nothing |
| Approval answer | Not yet accepted: `not_accepted`, `request_ended`. Accepted: `unconfirmed`, `request_ended`. The request is `settled`, `gone` | "did not take effect: the agent restarted and the request ended with it" | Marks the request gone | Nothing; a new card appears if the recovered agent asks again |
| Agent operation | **Stop**: `confirmed`, `already_ended`. **Close**: `confirmed`, `closed`, with any leftover processes in `detail`. **Sweep**: `confirmed`, per process | The outcome; leftovers listed | Close: the fence stays, so recovery does not bring that agent back | Sweeps what is left |

### 4.10 The page machine is switched (the previous service stopped)

The user stopped the page service on A and ran `workriver serve` on B. B pulled the rest of
P from A before taking the role ([sync.md](sync.md) section 5). Nothing is lost.

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | To a team: unchanged, as 4.1–4.3. To `manager`, not yet accepted: accepted by B for **its** manager, `confirmed`, `handed`. To A's manager by name: `not_accepted`, `agent_closed`, written by B in P. Accepted on A and not confirmed when A's service stopped: reconciled on B, where that agent is not: `not_issued` if A's record said so before stopping, else `agent_gone` | On B, each message's own state | A's managers stopped with its service. Deliveries to a manager are in P, so B has them all; a role recipient is resolved by B | For `agent_gone`: Resend or not. To reach the manager by name: @ the new one |
| Gate answer | Unchanged: the team's machine answers whichever machine wrote P | On B, the same state as on A | Receipts flow to B | Nothing |
| Approval answer | For a team's agent: unchanged. For a request of A's manager: `not_accepted`, `request_ended`, written by A in its own stream | The outcome | A marked its managers' requests gone when its service stopped | Nothing |
| Agent operation | For a team's agent: unchanged. For an agent on A (now an ordinary machine): A answers as any machine does: stop → `confirmed`, `already_ended`; close → `confirmed`, `closed`; sweep → per process | The outcome | Nothing special | Nothing |

While no page service runs anywhere, no input can be written.

### 4.11 Emergency activation

A cannot be reached. The user confirmed on B. B continues P from its own watermark; **what A
wrote after it is void**. No compensation.

| Kind | The input was in the voided tail | The input had synced before the watermark |
|---|---|---|
| Message | It does not exist on B. If a team machine had it and had not acted: it is gone there too once that machine has B's P. **If a team machine had already handed it over: the turn it started is not undone, and nothing shows it.** An action in flight there: `unconfirmed`, `input_lost`, not shown. User: writes it again if still wanted | To a team: unchanged. **To `manager`, where A's receipt was in the voided tail: B's manager is handed it again** (the second effect; nothing shows the first). User: nothing; this is accepted |
| Gate answer | It does not exist on B; if the team machine had not acted, the gate still waits and the user answers again. **If it had acted: the gate stays answered, its answer is gone, nothing shows why** | Unchanged |
| Approval answer | It does not exist; if not acted on, the card is still open and the user answers again. If the harness had taken it: that stands. In flight: `input_lost`; the request stays `pending` and can be answered anew | Unchanged |
| Agent operation | It does not exist; if not acted on, nothing happened. **If acted on: the agent stays stopped or closed (the fence stays), with no order to show for it** | Unchanged |

The system does nothing more in either column. When A returns it sees the higher number,
stops its page service, drops its tail and takes P whole.

### 4.12 Arriving twice

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | Unchanged: one receipt per `(message, recipient)` on the side it names; a second arrival finds it | Nothing new | A repeated packet is skipped by `seq` and `id`; a repeated action reaches the sidecar under the same id and gets its recorded outcome; one prompt in all | Nothing |
| Gate answer | The same answer twice: unchanged. Two different answers: the first by `ord` `confirmed`; the second `not_accepted`, `already_answered` | Both, each with its outcome | Nothing more | Nothing |
| Approval answer | The same answer twice: unchanged, one issue. Two different answers: the first is in flight; the second `not_accepted`, `already_answered`, also while the first is not yet confirmed | Both, each with its outcome | One answer in flight per request | Nothing |
| Agent operation | Unchanged; one effect: one interrupt, one close, each named process signalled at most once | Nothing new | The receipt's key and the action id | Nothing |

### 4.13 Out of order

Under one page machine number P is applied in order and the gate of 1.6 is closed until it
is complete, so a lower `ord` cannot arrive after a higher one was accepted. What does
happen:

| Kind | Receipt | The page shows | The system | The user |
|---|---|---|---|---|
| Message | A lower `ord` passed over because its agent was busy is handed over later, in the hand-over order. After an emergency the `ord` and `pos` numbers of the voided tail are used again by new inputs; ids keep them apart | The channel in `pos` order; each message's own state. A page loaded under the old number is refused and reloads | Picks "names my side, no receipt" in `ord` order every time | Nothing |
| Gate answer | Checked against the gate as it is: `confirmed`, or `not_accepted` with its code | Its outcome | The same picking | Nothing |
| Approval answer | Each names its request. Two for one request: 4.12 | Its outcome | The same picking | Nothing |
| Agent operation | A stop then a close of the same generation: both `confirmed`. A close then a stop: the stop is `confirmed`, `already_ended`. A close of G after the agent reached G+1: `not_accepted`, `agent_restarted` | Its outcome | The same picking | Nothing; or closes the present generation |
