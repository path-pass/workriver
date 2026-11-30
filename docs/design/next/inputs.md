# next, revision 3: the user's inputs

**Status: FIXED NOW.** The main document is [README.md](README.md).

An **input** is something the user does on the page that must take effect on a row another
machine owns. There are four kinds: a channel message, a gate answer, an approval answer,
an operation on an agent. Each has its own table, its own target, its own handler and its
own result. They share the shape of section 1 and nothing else.

## 1. The shared shape

### 1.1 One row for the input, one row for its receipt **[one-way]**

1. The page machine writes the input as one row in the project stream, in a transaction of
   its own (one input, one packet).
2. It reaches the target machine by sync (or at once, when the target is the page machine).
3. The target machine writes a **receipt**: one row in its machine stream whose key is the
   input's id (for a message: the input's id and the recipient). There is never a second
   receipt for an input.
4. The receipt syncs back.

Every input row carries: **[one-way]**

| Column | |
|---|---|
| `ord` INTEGER | The order the user wrote inputs in. Assigned by the page machine from one counter in the project stream, shared by the four kinds. It survives a handover. It is the only order between inputs; ids and clocks are not used |
| `machine_id` | The machine that must answer: the owner of the target row, as the page machine sees it. A receipt from any other machine is ignored |
| `void_at?` | The user's request to void it (1.5) |

Every receipt carries the input's id, the target's id (so a receipt can be read even when its
input no longer exists, 4.11), and the two columns of 1.2.

### 1.2 Progress and result are two columns **[one-way]**

**Progress** says how far the input got. It is the same for the four kinds.

| Progress | Stored as | Means |
|---|---|---|
| not delivered | no receipt | The target machine has not taken it up. The page adds why, from what it knows: the machine is offline; the agent is busy |
| not accepted | `not_accepted` + `reason` | The target machine looked and will not act. Reasons: the target is gone; voided; the intent is abandoned; the answer does not fit |
| accepted, in progress | `accepted` | The target machine has taken it up and is acting |
| confirmed | `confirmed` | The action happened and its outcome is known |
| cannot be confirmed | `unconfirmed` | Handed on, but the confirmation did not come. The system reconciles this by itself (1.4) |

**Result** exists only once progress is `confirmed`. It is the action's own:

| Kind | Result |
|---|---|
| Message | `handed` (given to the agent as a prompt); later `answered` or `not_answered` when that turn ends |
| Gate answer | `pass` / `fail` |
| Approval answer | `accepted_by_harness` |
| Stop turn | `stopped` / `already_ended` |
| Close | `closed` / `failed` + why |
| Close leftover processes | per process: `ended` / `alive` / `unverifiable` |

A handler never writes one column to say what belongs to the other.

### 1.3 The four steps of a handler **[one-way]**

1. **Accept**, in one transaction: check that the target is still what the user saw; write
   the receipt as `accepted`, or as `not_accepted` with the reason. No waiting inside.
2. **Act**, outside any transaction: the external effect, carrying the **action id** (the
   input's id; for a message the input's id and the recipient). The receiver of an action
   records the id durably before acting and answers a repeat with its first outcome. So a
   redo is never a second execution.
3. **Confirm or not**: the effect's own confirmation arrives (the harness's acknowledgement,
   the turn's end, the process's exit, the message's echo), or it does not.
4. **Record**, in one transaction: `confirmed` with the result, or `unconfirmed`.

A gate answer has no external effect: steps 1 and 4 are one transaction, and a gate answer
is never `unconfirmed`.

### 1.4 Reconciling "cannot be confirmed"

`unconfirmed` is not left for the user. The target machine reconciles it against the facts,
at once and again whenever the sidecar reconnects or the daemon starts. Nothing is redone
before reconciling.

| Kind | The question asked | Outcome |
|---|---|---|
| Approval answer | Does the sidecar's record show this action id? Is the request still pending? | Recorded as taken → `confirmed`. Not recorded and still pending → sent again under the same id. The request no longer exists (the agent ended) → `not_accepted`: the target is gone |
| Stop turn | Is that turn still running? | Ended → `confirmed`, `stopped` if the sidecar recorded the interrupt, else `already_ended`. Still running and the id unknown to the sidecar → sent again |
| Close | Is the process still there? | Gone → `confirmed`, `closed`. There → sent again |
| Message | Did the sidecar record the harness's echo of this action id? | Echoed → `confirmed`, `handed`. Accepted by the sidecar but never written to the harness → written under the same id. Written, no echo, sidecar and harness both gone → **stays `unconfirmed`** |

Only the last case is the user's: a message, and the target's sidecar and agent both went
away. The page shows the agent's present state, its output since it recovered, and a
**Resend** button. Resend writes a new message that names the old one (`resend_of`).

### 1.5 Void

- The user may ask to void an input that has no receipt on the page machine. The page
  machine sets `void_at` on its own row. This is a **request**.
- The target machine decides. If it sees `void_at` at step 1, the receipt is `not_accepted`:
  voided. If it had already accepted, the input runs to its end and the page shows
  "void came too late".
- The page never shows an input as voided before the receipt says so; until then it shows
  "void requested".
- `void_at` is the one column of an input that changes after it is written.

### 1.6 Order **[one-way]**

A target machine takes inputs up only when all three hold:

1. **Project state is current.** It has applied the project stream up to the head the page
   machine reported when this connection opened (on the page machine itself: always). After
   a daemon restart on another machine, inputs wait for the next connection. The team's own
   work does not wait.
2. **Project-level state is settled.** What that state calls for is done first (an abandoned
   intent's team is being stopped).
3. **In `ord` order.** Step 1 of each handler (accept or not) runs in `ord` order, one input
   at a time, whichever kind and however the input arrived (an increment or a whole content).
   The rule for picking is "this input is mine and has no receipt".

What does not block the queue:

- A message for a busy agent is not accepted yet; the queue passes over it. Messages to one
  agent are handed over in `ord` order, one at a time.
- An accepted input waiting for its confirmation does not hold back the next input.
- Stop, close and an approval answer never wait behind a held message: they name an exact
  turn, agent or request.

Historical rows never trigger an effect by arriving. Reactions read the present state
([code.md](code.md) section 2).

### 1.7 When the target is on the page machine

The same path, without sync: the receipt is written by a reaction after the input's
transaction commits (two streams, two transactions).

## 2. The four kinds

### 2.1 Channel message

Tables and rules: [chat.md](chat.md). The input is the `message` row; the receipt is
`chat_delivery`, one per recipient. A message must also get its place in the channel
(`chat_order`) from the channel's ordering machine; that is not a receipt.

### 2.2 Gate answer

A gate is a task only the user can do. When it reaches `waiting`, a system message shows it
in its thread and the intent is marked "needs you".

**`gate_answer`** (P): `task_id`; `result`: `pass` / `fail`; `text?` (required for `fail`).

**`gate_receipt`** (M): `answer_id` (key), `task_id`, `progress`, `reason?`, `result?`.

Accepted when: the gate is `waiting`, the intent is not abandoned, the team is not stopped,
`void_at` is empty. Then, in the same transaction: `task.state = answered`, `task.result`,
`task.answer_id`; a system message in the gate's thread to the teamlead; the receipt
`confirmed`.

Not accepted, with the reason: answered by another answer; the gate was dropped; the gate is
not waiting yet; the intent is abandoned; voided; no such gate here.

### 2.3 Approval answer

**`approval`** (M, the request): `agent_id`, `generation`, `request` (unique together);
`turn?`; `source?` (a sub-agent of the harness); `kind`; `summary`; `why?`; `why_kind?`
(`hook` / `rule` / `classifier`); `shape`: `options` (JSON) or `form` (JSON);
`state`: `pending` / `settled`; `settled_how?`: `answered` / `withdrawn` / `gone`.
The request's full text stays with the sidecar and is fetched when the card is opened.

**`approval_answer`** (P): `approval_id`; `option?` or `answer?` (JSON, for a form).

**`approval_receipt`** (M): `answer_id` (key), `approval_id`, `progress`, `reason?`, `result?`.

Accepted when: the request is `pending`, the agent is still that generation, the option is
one the request offers (or the answer fits the form), `void_at` is empty.

**The request stays `pending` until an answer is `confirmed`** or the sidecar reports it
settled another way. A `not_accepted` or `unconfirmed` answer does not close the card: the
harness is still waiting, so the intent still needs the user.

No timeout. workriver never answers for the user. An agent never answers for another agent.

### 2.4 Operation on an agent

The user may stop any agent's current turn and close any agent. Closing leftover processes
is the user's alone. (A teamlead does the first two to its own workers with a local command;
that goes through the same handler and the same sidecar calls, without an input row.)

**`agent_order`** (P)

| Column | |
|---|---|
| `kind` | `stop` / `close` / `sweep` |
| `agent_id?`, `generation?` | The target. `sweep` may name an agent that is closed or unknown, or none |
| `turn?` | `stop`: the exact turn the user saw. Required |
| `processes?` | `sweep`: the processes to end (pid, start time, marker), as the page listed them; empty means all leftovers of that agent |

**`order_receipt`** (M): `order_id` (key), `agent_id?`, `progress`, `reason?`, `result?`,
`detail?` (JSON: for `sweep`, each process's outcome; for `close`, what could not be ended).

| Kind | Accepted when | Otherwise |
|---|---|---|
| `stop` | The agent exists on this machine | `not_accepted`: no such agent here. (A turn that is not the current one is not a refusal: the receipt is `confirmed`, `already_ended`) |
| `close` | The agent exists on this machine | `not_accepted`: no such agent here. (Already closed: `confirmed`, `closed`) |
| `sweep` | Always | Each process is checked again before any signal ([runtime.md](runtime.md) section 5) |

- The page asks once before a close. It does not ask before a stop.
- A confirmed stop or close leaves a system message in the agent's task thread (or its
  intent channel, or the project channel for a manager), to the teamlead. How the work is
  arranged afterwards is the teamlead's.
- A closed teamlead or manager is not restarted by itself. The user starts it again with
  "start again" (`intent.start_try`, `project.start_try`).

## 3. What is not an input

- Abandoning, superseding, splitting, delegating an intent, asking for a start again: these
  change the `intent` row itself. What a team machine does about it is settling project-level
  state; how it went is read from the `team` row.
- A merge: the manager writes `merge`.
- The user's view of a finding, a request to the teamlead: said in a channel.
- A blocked push: an ordinary approval, or a gate the project's rules ask for.

## 4. The case table

Four kinds × fourteen situations. Each cell is an acceptance case of N1 (cells that need a
second machine or a real sidecar are run with stand-ins in N1 and again for real in the
segment named in [README.md](README.md) section 9).

"H" is the page machine, "B" the target machine. Progress `—` means no receipt.

### 4.1 Online, the target idle

| Kind | Progress → | Result | The page shows | The system does | The user does |
|---|---|---|---|---|---|
| Message | — → `accepted` → `confirmed` | `handed`, then `answered` or `not_answered` at the turn's end | The message at once, marked "not delivered"; the mark goes when handed; "read, not answered" if the turn ends without a post in that place | Orders it, prompts the agent under the action id, confirms on the echo | Nothing |
| Gate answer | — → `confirmed` | `pass` / `fail` | The gate card with the answer; "needs you" clears | One transaction: the gate answered, a system message to the teamlead, the receipt | Nothing |
| Approval answer | — → `accepted` → `confirmed` | `accepted_by_harness` | The card "sent", then closed | Gives the answer to the sidecar under the action id; the request `settled` | Nothing |
| Stop / close / sweep | — → `accepted` → `confirmed` | Stop: `already_ended` (nothing was running). Close: `closed`. Sweep: per process | The outcome on the agent; a system message in its channel | Calls the sidecar under the action id | Nothing |

### 4.2 The target busy

| Kind | Progress | Result | The page shows | The system does | The user does |
|---|---|---|---|---|---|
| Message | — | none | "not delivered: busy" | Holds it; hands it over when the agent is idle, in `ord` order. Never interrupts the turn | Nothing; or "stop turn" |
| Gate answer | — → `confirmed` | `pass` / `fail` | As 4.1. The notice to the teamlead shows "not delivered: busy" | The gate does not wait for anyone; the notice is a message and waits | Nothing |
| Approval answer | — → `accepted` → `confirmed` | `accepted_by_harness` | As 4.1 | A request is answerable whatever the agent's state | Nothing |
| Stop | — → `accepted` → `confirmed` | `stopped`; or `already_ended` if the turn finished first | "stopping", then the outcome | Interrupts that exact turn; reads the outcome from the turn's end, not from the interrupt's acknowledgement | Nothing |
| Close | — → `accepted` → `confirmed` | `closed` / `failed` + why | "closing", then the outcome | Stops the turn, closes, sweeps | If `failed`: sees what is left and may sweep |

### 4.3 The target machine offline

| Kind | Progress | Result | The page shows | The system does | The user does |
|---|---|---|---|---|---|
| Message | — | none | At the end of the channel, "not delivered: B offline" | Keeps it in P; sends on reconnect | Nothing; or void |
| Gate answer | — | none | The gate still waiting, the answer "not delivered: B offline" | The same | Nothing; or void |
| Approval answer | — | none | The card still open, the answer "not delivered: B offline" | The same. The agent waits; no timeout | Nothing; or void |
| Stop / close / sweep | — | none | "not delivered: B offline" | The same | Nothing; or void |

### 4.4 Catching up after a reconnect

Several inputs wait. B first applies P to H's head and settles project-level state, then
accepts by `ord`.

| Kind | Progress | Result | The page shows | The system does | The user does |
|---|---|---|---|---|---|
| Message | Each: as 4.1 or 4.2; or `not_accepted` (the intent was abandoned meanwhile) | as there | The marks change one by one, in the order written | Orders and hands over in `ord` order | Nothing |
| Gate answer | `confirmed`, or `not_accepted` with the reason | `pass` / `fail` | Each answer's own outcome | Checks the gate as it is now | Reads a refusal's reason |
| Approval answer | `confirmed`, or `not_accepted`: the request is gone | `accepted_by_harness` | The same | Checks the request as it is now | If the harness asks again, a new card appears |
| Stop | `confirmed` | `already_ended` (that turn is long over), or `stopped` | The outcome | Compares the named turn with the current one | Nothing |
| Close / sweep | `confirmed` | as 4.1 | The outcome | Acts on what is there now | Nothing |

### 4.5 The target is gone

| Kind | Progress | Result | The page shows | The system does | The user does |
|---|---|---|---|---|---|
| Message to a named agent that is closed, or that never existed on B | `not_accepted`: the target is gone | none | "not accepted: the agent is closed". The message stays in the channel | Does not pass it to anyone else | @ someone else |
| Message to the channel's owner when the team is stopped | `not_accepted`: the intent is abandoned | none | "not accepted: the intent is abandoned" | Nothing | Nothing |
| Gate answer | `not_accepted`: answered by another answer / dropped / not waiting yet / no such gate / the intent is abandoned | none | The reason on the answer | Nothing | Nothing |
| Approval answer | `not_accepted`: the request is gone (answered / withdrawn / the agent restarted or closed) | none | The reason; the card is already closed | Nothing | Nothing |
| Stop | `confirmed` if the agent is known (closed or restarted: `already_ended`); `not_accepted` if no such agent here | `already_ended` | The outcome | Nothing | Nothing |
| Close | `confirmed` if the agent is known and closed; `not_accepted` if no such agent here | `closed` | The outcome | Nothing | Nothing |
| Sweep | `confirmed` | per process | The list | Signals only what still matches | Nothing |

### 4.6 A void racing the execution

| Kind | The void is seen before step 1 | The void arrives after step 1 |
|---|---|---|
| Message | `not_accepted`: voided. The page strikes the message through: "voided". Per recipient (4.14) | Stays as it is. The page: "void came too late: already handed to …" |
| Gate answer | `not_accepted`: voided. The gate still waits | `confirmed`, the result stands. The page: "void came too late: the gate was answered" |
| Approval answer | `not_accepted`: voided. The card stays open | Runs to its end. "void came too late" |
| Stop / close / sweep | `not_accepted`: voided | Runs to its end. "void came too late" |

In both columns: the system does nothing more; the user, if the effect is unwanted, acts on
the present state (a new message, a new task through the teamlead). Until the receipt
arrives the page shows "void requested", never "voided".

### 4.7 The target machine's daemon restarts

| Kind | Progress | Result | The page shows | The system does | The user does |
|---|---|---|---|---|---|
| Message, held | — | none | "not delivered" | After the restart, when P is current again: hands over as 4.1 / 4.2 | Nothing |
| Message, accepted but not confirmed | `accepted` → `unconfirmed` → `confirmed` | `handed` | "checking" for a moment | The sidecar kept running and reconnects; reconciles by the action id (1.4) | Nothing |
| Gate answer | — or `confirmed`; never in between | `pass` / `fail` | As before the restart | One transaction: it happened whole or not at all; an unprocessed answer is taken up after the restart | Nothing |
| Approval answer, accepted but not confirmed | `accepted` → `unconfirmed` → `confirmed` | `accepted_by_harness` | "checking" for a moment | Reconciles (1.4): taken → confirmed; not taken and still pending → sent again under the same id | Nothing |
| Stop / close, accepted but not confirmed | `accepted` → `unconfirmed` → `confirmed` | as 1.4 | "checking" for a moment | Reconciles: is the turn running, is the process there | Nothing |

### 4.8 The target's sidecar restarts

The sidecar's own record of action ids is durable (its file).

| Kind | Progress | Result | The page shows | The system does | The user does |
|---|---|---|---|---|---|
| Message | Recorded as echoed → `confirmed`. Accepted by the sidecar, never written → written again under the same id → `confirmed`. Written without an echo → 4.9 | `handed` | "checking", then the mark | Reconciles from the record | Nothing |
| Gate answer | not affected | | | No sidecar is involved | Nothing |
| Approval answer | Recorded as taken → `confirmed`. Not taken, request still pending → sent again. Request gone → `not_accepted`: the target is gone | `accepted_by_harness` | "checking", then the outcome | Reconciles from the record and the pending set | Nothing; a new card appears if the harness asks again |
| Stop | `confirmed` | `stopped` if recorded, else `already_ended` | The outcome | The turn did not survive | Nothing |
| Close | `confirmed` | `closed` / `failed` + why | The outcome | Finishes the close on what is left | Sweeps if something is left |

### 4.9 The sidecar and the agent are both gone

| Kind | Progress | Result | The page shows | The system does | The user does |
|---|---|---|---|---|---|
| Message, held | — | none | "not delivered" | Recovers a manager or a teamlead by itself (a worker: its teamlead decides); then hands the message to the recovered agent | Nothing |
| Message, written without an echo | **`unconfirmed`, and it stays** | none | "could not confirm", the agent's present state, a link to its output since it recovered, **Resend** | Recovers the agent as above. Does not hand the message again | Looks at the output; resends or not |
| Gate answer | not affected | | | | Nothing |
| Approval answer | `unconfirmed` → `not_accepted`: the target is gone | none | The reason | The request died with the process; marks it `settled`: `gone` | Nothing; a new card appears if the recovered agent asks again |
| Stop | `confirmed` | `already_ended` | The outcome | Nothing to stop | Nothing |
| Close | `confirmed` | `closed`, with any leftover processes in `detail` | The outcome and the leftovers | Sweeps by marker | Sweeps what is left |
| Sweep | `confirmed` | per process | The list | As always | Nothing |

### 4.10 During a normal handover

The old page machine stops writing before it hands over; the page is read-only in between.

| Kind | Progress | Result | The page shows | The system does | The user does |
|---|---|---|---|---|---|
| Message written before the stop, to a team | As 4.1–4.3 | as there | On the new page machine, the same marks | Everything written is synced before the handover packet; targets do not care which machine wrote P | Nothing |
| Message to the project channel's owner, not yet handed | — → handed to the **new** manager | `handed` | "not delivered" until the new manager is up | The owner is resolved when the message is handed over ([chat.md](chat.md) section 3) | Nothing |
| Message to the old manager by name | `not_accepted`: the target is gone | none | The reason | The old manager was closed by the handover | @ the new one |
| Gate answer, approval answer, stop / close / sweep | As 4.1–4.3 | as there | The same on the new page machine | Receipts flow to the new page machine | Nothing |
| Any input the user tries to write in between | not written | | "the page is being handed to B" | Refuses the write | Waits |

### 4.11 Emergency activation

The new page machine continues P from its own watermark. The old one's unsynced tail is
void: the manager's changes, the user's inputs, the user's and the manager's words. What
happened outside is not undone.

| Kind | The input was in the voided tail and no target had acted | A target had already acted on it |
|---|---|---|
| Message | It does not exist any more. The page does not show it | The delivery receipt stays, its message is missing. The machine page lists "a message lost in the emergency activation had been handed to …". The turn it started is not undone |
| Gate answer | It does not exist. The gate still waits | The gate stays answered; its answer is missing. Listed: "answered by an input lost in the emergency activation" |
| Approval answer | It does not exist. The card is still open | The harness took it; listed the same way |
| Stop / close / sweep | It does not exist | The agent stays stopped or closed; listed the same way |

In both columns the system does nothing more. The user reads the list and writes again what
is still wanted. An input that had synced before the watermark is not affected. The
confirmation before an emergency activation shows the watermark and says that what follows
it is lost.

### 4.12 Arriving twice

An input can arrive in an increment and again in a whole content, or in a repeated packet.

| Kind | Progress and result | The page shows | The system does | The user does |
|---|---|---|---|---|
| All four | Unchanged: the receipt's key is the input's id; the second arrival finds a receipt and is passed over | Nothing new | A repeated packet is skipped by its `seq` and `id`; a repeated action reaches the sidecar under the same action id and gets its first outcome | Nothing |
| Two different answers to one gate | The first by `ord`: `confirmed`. The second: `not_accepted`: answered by another answer | Both, each with its outcome | Nothing more | Nothing |
| Two different answers to one approval | The same | The same | Nothing more | Nothing |

### 4.13 Arriving out of order

Within increments this cannot happen: a stream is applied in order. It can after a whole
content, or when the target was passed over as busy.

| Kind | Progress and result | The page shows | The system does | The user does |
|---|---|---|---|---|
| Message | A lower `ord` that turns up after a higher one was handed: handed next. Its place in the channel is the place it got on arrival | The channel in `pos` order; each message's own mark | Takes "mine, without a receipt" in `ord` order every time | Nothing |
| Gate answer | Checked against the gate as it is: `confirmed` or `not_accepted` | Its outcome | The same | Nothing |
| Approval answer | Each names its request; they do not depend on each other | Its outcome | The same | Nothing |
| Stop / close / sweep | A stop names its turn; a close after a stop is `confirmed`; a stop after a close is `confirmed`, `already_ended` | Its outcome | The same | Nothing |

### 4.14 Several recipients, only some delivered

| Kind | Progress and result | The page shows | The system does | The user does |
|---|---|---|---|---|
| Message with several @ | One receipt per recipient, each with its own progress and result: one `handed`, one `—` (busy), one `not_accepted` (closed) | A mark per recipient under the message; the message's summary mark is the least advanced one | Handles each recipient alone; never re-sends to one because another failed | @ again whoever did not get it |
| A void of such a message | Per recipient: `not_accepted`: voided where not yet accepted; unchanged where already handed | "voided for X; too late for Y" | The same | Nothing |
| Gate answer, approval answer, stop / close / sweep | Does not apply: one target each | | | |
