# next, revision 3.5: delivery — everything sent to an agent

**Status: FIXED NOW.** The main document is [README.md](README.md). This file is the one
place that defines how something sent to an agent goes from written to dealt with. Every
other file points here and repeats none of it.

It is the user's decisions 102 to 115 of 2026-12-02, written from the page "a message's
life" (third draft), which traced one message from first principles and which the user
answered question by question. **One mechanism and one set of states** for a message, an
answer, a stop and a close (decision 106: «我希望统一成一个机制»).

**Why a file of its own.** [inputs.md](inputs.md) is about what the user does on the
page. Half of what is sent to an agent is not the user's: an agent's message, a system
notice, a teamlead's stop, workriver's own close. And two of the user's inputs are not
sent to an agent at all (a gate answer, a sweep). So the mechanism belongs to neither
inputs.md nor [chat.md](chat.md); both now point here.

Where a sentence is marked **(Fn)** it is this file's answer to something the page did
not cover. Section 12 lists them, each with where it stands: accepted in the review of
this text, still proposed, or open with the user. None is the user's decision.

## 1. Terms

The page used plain names. These are the fixed terms, used in every file.

| The page said | Term | Stored as |
|---|---|---|
| A thing | **delivery**: one thing sent to one agent | One row of `delivery` ([data.md](data.md) section 6.2) |
| Its four kinds | **message**, **answer**, **stop**, **close** | `delivery.kind` |
| The agent program | **harness** | — |
| The supervisor | **sidecar** | — |
| The service | **daemon** | — |
| The agent's machine | the **side** that keeps the delivery: the page machine's side for a manager, the team's machine for a teamlead or a worker | The row's stream |
| The role keeper | The side that answers for the role (`message.recipient_side`). It is the same side that keeps the delivery | — |
| The keeper of a thing | The **keeper**: the one side that may change a delivery's state | — |
| The situation | The **situation**: what the sidecar states when it asks | The `take` frame |
| "There is something" | The notice **`more`** | A frame, no content |
| The supervisor asks | The sidecar **takes**: the frame **`take`** | — |
| The service gives one | The daemon **hands**: the frame **`ask`**, sent after `handed` is committed | — |
| The echo | The **echo**: the harness repeats the id given with an input it took | Evidence (section 5) |
| The order number | **order number** | `order_no` |
| The arrival number | **arrival number** | `delivery.arrival_no` |
| The run of the supervisor | The **generation** it was handed to (one sidecar per generation, [sidecar.md](sidecar.md) section 1) | `delivery.handed_to` |
| Taking back | **Take back**. It is the void of [inputs.md](inputs.md) section 1.5 | `void_at` on the thing's own row |

The nine states:

| The page | Term | `delivery.state` | The page's word for the user |
|---|---|---|---|
| 待认领 | unclaimed | `unclaimed` | not delivered |
| 排队 | waiting | `waiting` (or no row yet: not arrived) | not delivered |
| 已递出 | handed | `handed` | in progress |
| 已接收 | taken | `taken` | in progress |
| 起效 | took effect | `effect` | took effect |
| 未起效 | no effect | `no_effect` | did not take effect |
| 无法确认 | unknown | `unknown` | cannot be confirmed |
| 已收回 | taken back | `taken_back` | taken back |
| 落空 | moot | `moot` | not delivered, with why |

Two wait, two are in progress, five are ends. The five words of the page are unchanged:
not delivered, in progress, took effect, did not take effect, cannot be confirmed.

**"Receipt" is no longer a word for these four kinds.** `accepted`, `confirmed`,
`unconfirmed`, `not_accepted`, `handed` as a result, `not_issued`, `no_echo`,
`agent_gone`, `already_ended`: none is a state or a result of a delivery. A receipt is
left for a gate answer and a sweep only ([inputs.md](inputs.md) section 1.2).

## 2. The mechanism

1. The daemon tells the sidecar `more`. No content.
2. The sidecar takes: `take`, with its situation.
3. The daemon commits `handed`, then hands **one** delivery in `ask`: the waiting one with
   the smallest order number that fits the situation.
4. The sidecar acts: it writes the prompt, writes the answer, interrupts, or closes.
5. The harness reacts. The sidecar notes it in its file, then reports. The daemon writes
   the state.

The sidecar takes one delivery at a time. It takes again when its situation changes
(**the harness coming up is such a change**), when it receives `more`, and after each
`ask`.

**The daemon never looks at whether an agent is idle and never chooses by an agent's
state.** It reads only what the `take` says. Nothing in the daemon waits for an agent,
walks waiting messages to see who is free, or orders a hand-over by anything but the two
numbers of section 6.

The four kinds differ in one respect: whether the sidecar can take the delivery now.

| | Message | Answer | Stop | Close |
|---|---|---|---|---|
| Its object | The agent, or a role | An open request of the agent (`(agent, generation, request)`) | A turn (`(agent, generation, turn)`) | A generation of the agent |
| Fits when | The sidecar says it is free | That request is in the situation's open requests | That turn is the situation's running turn | Always |
| Order number | 1000, 2000, 3000, 4000 | 300 | 200 | 100 |
| In progress at once | One per agent | One per request | One per turn | One per generation |
| May be written for a role | Yes | No | No | No |
| Passes `taken` | Yes | No | No | No |

The situation, as `take` states it ([sidecar.md](sidecar.md) section 3.3):

| Field | Means |
|---|---|
| `free` | A message can be written now. The sidecar's own judgement, whole: the harness is up, nothing is under way (no harness turn, no open request that holds, no prompt written and without its end), the quota is not known to be used up, no close was read ([sidecar.md](sidecar.md) section 4.4) |
| `turn?` | The running turn, as the sidecar counts turns. Absent between turns |
| `open` | The ids of the requests that are open |

**A stop names its turn by its number, not by a message** (F1). The page said
"named by the message that started it". A harness can start a turn by itself, and a
request can open outside any harness turn, so a turn is the sidecar's span and its number
is what is stored ([sidecar.md](sidecar.md) section 4.5). Nothing of the mechanism
changes.

## 3. The states

| State | Kinds | Certain | Not known | Who may change it |
|---|---|---|---|---|
| `unclaimed` | message | Written for a role. No agent has it | Who will receive it, when | Its side, when the role has a holder |
| `waiting` | all | The agent is fixed. **Not given to any sidecar** | When its turn comes | Its side |
| `handed` | all | A sidecar of one generation was allowed to act | Whether it acted, whether the harness took it | Its side, on that sidecar's report or on its death |
| `taken` | message | The harness took it; a turn runs | Whether the model will use it | The same |
| `effect` | all | Evidence: done (section 5) | Nothing | Nobody |
| `no_effect` | message, answer, stop | Evidence of one of three: the harness refused it outright; it was taken and not used; or it was handed and provably never written (`not_written`) | A message that was taken stays in the conversation, and a later turn may see it. One that was never written is not there | Nobody |
| `unknown` | message, answer | It was handed, then watching ended, or the evidence cannot be read | Whether it was taken, whether it was used | Only later positive evidence, to `effect` and nowhere else (row 25) |
| `taken_back` | message, answer, stop | Its writer took it back before it was handed | Nothing | Nobody |
| `moot` | all | Nothing was written to the harness and its object is gone | Nothing | Nobody |

Rules that make this one place:

- **One keeper at a time, and it is one side.** The side named when the thing was written
  keeps the delivery from arrival to its end. For a role's message this is also the side
  that answers for the role, so `unclaimed` and `waiting` are kept in one place.
- **The sidecar holds no state and nothing that waits.** Its file holds evidence
  ([sidecar.md](sidecar.md) section 4.2).
- Every other machine and the page read a copy. A copy can be late. It is never ahead.
- **The stored state may lag only towards caution**: `handed` is committed before the
  sidecar is given anything, and before the daemon does anything itself (row 18).
- **Nothing after `handed` is ever handed again**, to this generation or a later one.
- **An end never changes**, with one exception: `unknown` may become `effect`. Nothing
  goes from an end back to a state in progress.
- **A thing that has not arrived has no row.** It is waiting (or unclaimed) all the same:
  the page shows "not delivered", with the machine offline when it is.

## 4. The transitions

One table for the four kinds. An arrow that is not in it does not exist.

**Actor**: the one that writes. **W** the unit that writes the thing; **S** the side that
keeps the delivery (its daemon); **—** nothing is written. The sidecar is never an actor:
it notes in its file and reports, and S writes. Kinds: M message, A answer, St stop,
C close.

| # | From | Event | Kinds | Actor | Written, in this order | To |
|---|---|---|---|---|---|---|
| 1 | — | Written for an agent | all | W | The thing's row with its order number (section 6) | `waiting` |
| 2 | — | Written for a role | M | W | The message row with its order number | `unclaimed` |
| 3 | `unclaimed` | The role has a holder: at arrival, or later when one is there | M | S | The agent | `waiting` |
| 4 | `unclaimed` | The writer takes it back | M | S | `taken_back` | `taken_back` |
| 5 | `unclaimed` | Any death; any machine away | M | — | Nothing. It waits | unchanged |
| 6 | (not arrived) | The thing arrives on its side | all | S | The delivery row: its arrival number, the order number copied from the thing. **A close, in the same unit: the fence** ([inputs.md](inputs.md) section 2.4), and every other waiting delivery of that agent goes by row 9 | `waiting` or `unclaimed` |
| 6a | (not arrived) | It arrives and its object is gone or was never there | all | S | The row, `moot` and the reason (section 4.1) | `moot` |
| 6b | (not arrived) | It arrives with a take-back already asked | M A St | S | The row, `taken_back` | `taken_back` |
| 6c | (not arrived) | A close arrives for a generation that is already closed | C | S | The row, `effect`, from the recorded outcome. Nothing is carried out | `effect` |
| 7 | `waiting` | A `take` from the bound sidecar of the agent's present generation, and this is the waiting delivery with the smallest order number that fits | all | S | 0. In the same unit, first: the thing's `void_at` is read; set, it is row 8 and the next candidate is looked at (section 4.2). 1. `handed`, `handed_to` that generation. 2. Only after the commit, `ask` with the content. 3. The sidecar acts | `handed` |
| 8 | `waiting` | The writer takes it back | M A St | S | `taken_back`. The answer says what really happened | `taken_back` |
| 9 | `waiting` | Its object is gone: a close of its agent arrived; a stop's turn ended; an answer's request ended; a role's holder was closed or replaced | M A St | S | **In the unit that records the object's end**: `moot` and the reason. A role's message instead goes back with its arrival number kept (decision 112) | `moot` / `unclaimed` |
| 10 | `waiting` | The harness, the sidecar, the daemon or the machine dies; the agent starts again | all | — | Nothing. It keeps its numbers. (A waiting close: row 18) | unchanged |
| 11 | `handed` | The sidecar reports the matching echo | M | S | `taken`, the turn | `taken` |
| 12 | `handed`, `taken` | The same generation's sidecar connects again | all | — | Nothing. `owed` gives it the same deliveries; it answers from its file and never acts twice. (The page gave the same thing again at a repeated ask. Here a repeated `take` gives nothing that was handed, and the binding's `owed` does: section 12, F18) | unchanged |
| 13 | `handed` | The sidecar reports the kind's evidence of done: the turn ended interrupted by this stop (St); the processes are gone (C); the harness took the answer (A) | A St C | S | `effect`. The same unit settles what it affects (section 8) | `effect` |
| 14 | `handed` | The sidecar reports that the harness refused it outright | M A St | S | `no_effect`, `refused` (or `not_supported`) | `no_effect` |
| 14a | `handed` | The sidecar reports that it wrote nothing of this message: the harness did not take input, or was gone | M | S | `no_effect`, `not_written` | `no_effect` |
| 15 | `handed` | The sidecar reports that, after it acted, the harness died or was closed and the evidence never came | M A | S | `unknown` | `unknown` |
| 16 | `handed` | The sidecar reports that the object went before it acted (for a message: it read a close first), or that after the interrupt the turn ended another way | M A St | S | `moot` and the reason (a message: `agent_closed`) | `moot` |
| 17 | `handed`, `taken` | The generation it was handed to is known dead | M A St | S | Reads the dead sidecar's file and writes what the evidence shows; **a file that cannot be read is no evidence: `unknown`** (section 5.2). **Before the agent is started again** | `effect` / `no_effect` / `unknown` / `moot` |
| 17a | `handed`, `taken` | The page machine changed, and the delivery was handed on the old one to a manager whose file the new page machine cannot read | M A St | S (the new page machine) | A message, an answer: `unknown`. A stop: `moot`, `turn_ended` ([inputs.md](inputs.md) section 4.10) | `unknown` / `moot` |
| 18 | `waiting` | No living sidecar can take this close: the generation is known dead | C | S | **The daemon's own hand**: `handed`, `handed_to` that generation, committed first. No `ask`. Then it starts ending what the generation left (section 9) | `handed` |
| 18a | `handed` | The generation is known dead (it was handed by row 18, or to a sidecar that died), and what the generation left is ended: the sweep's `Swept` | C | S | `effect`; what is left alive in `agent.close_outcome` | `effect` |
| 19 | `handed`, `taken` | The daemon dies | all | — | Nothing. The sidecar goes on noting; it reports when the daemon is back | unchanged |
| 20 | `handed`, `taken` | The writer asks to take it back | all | — | Nothing. The answer gives the real state: already handed | unchanged |
| 21 | `taken` | The sidecar reports the model's first output in that turn | M | S | `effect` | `effect` |
| 22 | `taken` | The sidecar reports that the turn ended (finished or failed, stopped, or closed) with no output | M | S | `no_effect` and why | `no_effect` |
| 23 | `taken` | The sidecar reports that the harness died with no output | M | S | `unknown` | `unknown` |
| 24 | rows 6a, 9, 14, 14a, 15, 16, 17, 17a, 22, 23 | A message written by an agent or by the system ends `no_effect`, `unknown` or `moot`, and is not itself such a notice | M | S | **In the unit that writes the end**: one system message to the agent that wrote it (section 10) | unchanged |
| 25 | `unknown` | The sidecar of the generation it was handed to reports, later, the evidence of done that names it: `used` (a message); the answer's proof (an answer) | M A | S | `effect`. **A late echo alone moves nothing: there is no arrow from `unknown` to `taken`** | `effect` |

Why a death at any moment leaves a true or a cautious state:

- Before row 7 commits nothing was given: `waiting` is true. The same for row 18 and the
  daemon's own close.
- After row 7 commits and before the sidecar acts: the row says `handed` and nothing
  happened. Cautious.
- Rows 1 and 6 are two units when the writer is another machine than the keeper (and two
  transactions on the page machine). Between them the thing has not arrived: nothing is
  handed and no fence is set. For a thing written on its own side they are one unit (F11).
- The order number is in the thing's own row and the arrival number in the delivery's.
  Nothing later changes either.
- The sidecar notes before it reports. A lost report is repeated from the file. A note
  lost with the sidecar is row 17's "not enough evidence".

### 4.1 Arrival

Arrival is the moment a delivery gets its row and its arrival number. It is a reaction of
the side that keeps it ([code.md](code.md) section 2), in one unit per thing.

| The thing | Arrives |
|---|---|
| Written in the project stream (the user's and a manager's messages, an answer, a stop, a close) | When project state is current and settled ([inputs.md](inputs.md) section 1.6), **in `ord` order** |
| A message written in a machine stream | When it is there, in the order it came to this machine. Not held back by project state |
| A teamlead's stop or close of a worker; workriver's own close | It is written on its side: the delivery row is the thing, in the writing unit |

At arrival the side checks, once, what it can know from its rows. A check that fails is
row 6a: `moot` with the reason. **The reason is the first of this table, in its order,
that applies**: a stop or an answer for an agent that is closed is `agent_closed`, not
`turn_ended` or `request_ended`. (F3: the page listed only "the agent was
closed"; these are the refusals the present rules already had, kept as reasons.)

| Reason | When | The page says |
|---|---|---|
| `agent_closed` | A named agent with a close arrived for its present generation, or closed | "not delivered: the agent is closed" |
| `no_target` | No such agent, request or turn on this side | "not delivered: it is not there" |
| `agent_restarted` | A stop, a close or an answer that names a generation the agent has left | "not delivered: the agent restarted since; look at it as it is now" |
| `turn_ended` | A stop whose turn is not running any more | "not delivered: that turn has ended" |
| `request_ended` | An answer whose request has ended | "not delivered: the request has ended" |
| `intent_abandoned` | The intent is abandoned or gone from the project stream; the team is stopped | "not delivered: the intent is abandoned" |
| `not_visible` | The recipient may not read that place (a blind worker @-ed outside its review's thread). An agent's scope never changes, so this is asked once | "not delivered: it sees only its review's thread" |
| `already_answered` | Another answer to the same request took effect: before this one arrived (row 6a), or while it waited (row 9) | "not delivered: answered by another answer" |
| `input_lost` | Only by row 9: the thing itself is gone from the project stream after an emergency ([inputs.md](inputs.md) section 4.11) | (not shown: there is nothing to show it on) |

- **A close of a generation that is already closed** takes effect at arrival, from the
  recorded outcome: `effect` (row 6c). A second close of a generation whose close is waiting or
  handed gets its own row, and ends with the first one's end, in the same unit. The
  user's close takes the fence over as before ([inputs.md](inputs.md) section 2.4).
- **A second answer to one request** waits while the first is in progress, and is `moot`
  when the first takes effect (row 9). (The present "one answer in flight" stays; what
  changes is that the second waits and is not refused at once.)
- **An answer that does not fit its request** (an option not offered, a form it does not
  match) is refused when it is written, on the page machine, and no delivery exists
  (F4). A request's options and form never change after it is opened, and the
  page machine has the request's row, or it could not have shown the card.
- **A role has a holder** when the agent with that role (the project's manager; the
  intent's teamlead) on this side has no close arrived for its present generation. A
  holder that only crashed is still the holder: its deliveries wait for the next
  generation (row 10).

The reasons of `no_effect` (sections 5.1, 5.2): `refused`, `not_written`,
`not_supported`, `no_output` (the turn finished or failed with no output), `stopped`,
`closed`.

### 4.2 Take back

Take back is a request, written by the writer's side on the thing's own row (`void_at`,
[inputs.md](inputs.md) section 1.5). The keeper decides, in its database: rows 4, 6b, 8,
or row 20's "already handed". The page has the button for a waiting **message** only
(decision 111). A waiting answer or stop can be taken back by the same rows and has no
button now. A close cannot: when it arrived it already ended the other waiting
deliveries.

**How the keeper learns of a take-back.** `void_at` is an update of a row that may have
arrived long ago, so the arrival's bound ([data.md](data.md) section 6.3) does not see
it. Two reads do, and the first alone is enough for the rule:

1. **Every unit that moves a delivery towards an agent reads the thing's `void_at`
   first, by the thing's key**: the claim (row 3) and the hand (row 7). Set, the unit
   writes `taken_back` (rows 4, 8) and gives nothing. So a thing taken back while it
   waited is never handed, however late the keeper looked.
2. So that the page says "taken back" without waiting for a `take`: a reaction of the
   keeper, on "rows changed" of a table that holds things (a local write or an applied
   packet), reads the things with `void_at` set whose delivery on this side is
   `unclaimed` or `waiting`, and writes rows 4 and 8. It reads by a partial index of each
   such table on rows with `void_at` set ([data.md](data.md) section 6.2), and probes
   `delivery` by key. On the page machine, for a manager's delivery, the unit that sets
   `void_at` does this itself.

## 5. Evidence

Evidence moves a delivery out of `handed` or `taken`. It is defined per kind and per
harness, **and only evidence that names the delivery counts**: the action id it carries,
or, where the harness names none, being the only action issued for that exact target
(agent, generation, and the request or the turn). Another turn's end, time passing, or
"not seen" is never evidence of "not taken". This is the present matching rule, kept.

| Kind | About to act | Taken | Done | Refused outright | Its object went first |
|---|---|---|---|---|---|
| Message | The sidecar's mark before the first byte | **The echo**: the harness's own item that carries the action id | **The model's first output in the turn the echo is in** (decision 107). Not the turn's end | An error reply to the write that the adapter knows as a refusal | — (a close read first: 5.1) |
| Answer | The mark | — | The harness took the answer (the adapter's proof), and the request settled answered | The harness refused the answer | The request was withdrawn or ended before the write |
| Stop | The mark | — | That turn ended interrupted, and this stop is the one named, or the only one issued for it | An error reply to the interrupt | The turn was not running; or it ended another way after the interrupt |
| Close | The mark | — | The harness's processes are gone | — | — |

Per harness:

| | Codex ([sidecar.md](sidecar.md) section 5.2) | Claude |
|---|---|---|
| The echo | `item/started` or `item/completed` of a `userMessage` whose `clientId` is the action id. **The success reply to `turn/start` is not the echo**: it can come before the item, and only the item carries the id (F10) | N3 states it |
| Output | The first item of the model in that turn: a message, reasoning, a tool call. N2.4's contract test fixes the list | N3 states it |
| A refused prompt | An error reply to `turn/start` | N3 |

### 5.1 What the sidecar reports, and the state it gives

| The sidecar reports ([sidecar.md](sidecar.md) section 3.3) | The delivery | Row |
|---|---|---|
| `outcome`, done, prompted in turn n | `taken`, turn n | 11 |
| `used` for that action | `effect` | 21 |
| `turn_ended` naming the action, with no `used` before it: finished; interrupted; unknown after a close was handed | `no_effect`: `no_output`; `stopped`; `closed` | 22 |
| `turn_ended` naming the action, unknown, with no `used` and no close handed (the harness died) | `unknown` | 23 |
| `outcome`, done, answered | `effect` | 13 |
| `outcome`, done, interrupted | Stays `handed`: the interrupt was written, the turn's end decides | — |
| `turn_ended`, interrupted, `stopped_by` this stop | `effect` | 13 |
| `turn_ended` of that turn otherwise | The stop: `moot`, `turn_ended` | 16 |
| `outcome`, done, already ended | The stop: `moot`, `turn_ended` | 16 |
| `outcome`, refused | `no_effect`, `refused` | 14 |
| `outcome`, not written (request ended; closed; harness gone), for an answer or a stop | `moot`, with that reason | 16 |
| `outcome`, not written, closed, for a message: the sidecar read a close before it wrote | `moot`, `agent_closed` (proposed, F17) | 16 |
| `outcome`, not written, harness gone, for a message | `no_effect`, `not_written` (F2) | 14a |
| `outcome`, not written, not supported | `no_effect`, `not_supported` | 14 |
| `outcome`, in doubt | `unknown` (a message or an answer). A stop: `moot` | 15, 16 |
| `closed` | The close: `effect`. Every other delivery in progress was reported before it | 13 |
| A later `used` for a message that is `unknown`; a later `outcome`, done, answered, for an answer that is `unknown` | `effect` | 25 |
| A later `outcome`, done, prompted (the echo), for a message that is `unknown` | Stays `unknown`. The echo is kept in the file; only `used` moves it | — |

**A message handed and known not to have been written ends `no_effect`, `not_written`**
(F2). The page's row 17 said "anything less than output is unknown". The file
can show more: a mark that is absent in a readable file proves that no byte was written.
It cannot go back to `waiting` (nothing after `handed` is handed again), so it ends, and
row 24 tells its writer. `unknown` stays for a mark that is there, and for a file that
cannot be read.

**When the agent is not free any more as the sidecar reads a message it was handed**
(F13, **pending the user**). The situation can change between the `take` and the `ask`,
and a delivery committed `handed` can reach the sidecar only in a later `owed`, after a
daemon restart. As written before the review: the sidecar never keeps the prompt; it
writes it if the harness takes input then (under Codex the prompt joins the running
turn), else reports "not written". The review found that this writes a message into a
running turn, against "never interrupt a running turn" (decisions 33, 102), and proposed:
written only if the sidecar is free when it reads it, else "not written", `no_effect`,
`not_written`, the writer told. **Neither is applied**: the user is being asked about the
rule "never interrupt a running turn" itself, and this place follows his answer. Until
then the text of [sidecar.md](sidecar.md) sections 4.4 and 5.3 stands as it was.

### 5.2 A generation known dead (row 17)

Before the agent's next generation is claimed, the daemon settles what was handed to the
dead one. From the dead sidecar's file ([sidecar.md](sidecar.md) section 4.2), in order:

1. It applies the reports that the file holds and the daemon never applied (the event
   rows above its position), as if the sidecar had sent them: an echo, a `used`, a turn's
   end, an outcome.
2. For what is still `handed` or `taken`:

| | The file shows | Ends |
|---|---|---|
| Message | No mark, in a readable file | `no_effect`, `not_written` |
| | The mark, no echo | `unknown` |
| | The echo, no output, the turn's end not noted | `unknown` (row 23) |
| Answer | No mark, in a readable file | `moot`, `request_ended`: the request ended with its generation, and nothing was written (proposed, F16: the page said `unknown`) |
| | The mark, no proof | `unknown` |
| Stop | Anything | `moot`, `turn_ended`: the turn ended with its generation |
| Message, answer | The file or its directory cannot be read, or is gone | `unknown`. Less than proof is `unknown` |

**An unreadable file never blocks the agent.** The deliveries end by the table and the
next generation may be claimed. (Before, such a delivery stayed in progress and the agent
was not started again until the file could be read: a deleted directory would have held a
manager or a teamlead for good.) A close of the dead generation is rows 18 and 18a and
needs no file.

Nothing is inferred from what a later generation's history shows. Row 25 is written only
on a report of the sidecar of the generation the delivery was handed to, so after a
death it has nothing to come from: an `unknown` of a dead generation stays `unknown`
(proposed, F15; [sidecar.md](sidecar.md) section 5.6).

## 6. The order

**The order is stored as one number. The rule is one sentence: the smaller order number
first; with equal order numbers, the smaller arrival number first** (decisions 105, 108:
«优先级的存储全部设计成数字»).

| Close | Stop | Answer | Message, level 1 | Level 2 | Level 3 | Level 4 |
|---|---|---|---|---|---|---|
| 100 | 200 | 300 | 1000 | 2000 | 3000 | 4000 |

| A message written by | Level |
|---|---|
| The user; **the system** (decision 108) | 1 |
| A manager | 2 |
| A teamlead | 3 |
| A worker | 4 |

- **Nobody sets it.** The writing unit takes the number from what the writer is at that
  moment and stores it in the thing's own row. No request names a level
  («不由谁定，写死了 人高于manager高于teamlead高于worker»).
- **It never changes**, in any state, also when the writer's role changes later.
- **No code maps a kind to an order.** The number is computed once, when the thing is
  written. Handing compares numbers.
- **Why the gaps**: a level or a kind added later takes a number between two, and no
  stored row changes. The three below 1000 stay before every message for ever.
- **The arrival number** is taken on the side that keeps the delivery, from that side's
  counter, at arrival. It is never a clock and never an id.
- A delivery that arrives late with a smaller order number goes ahead of those that wait.
  It never goes ahead of the message in progress.
- **Starvation is not handled** (decision 109). A lower level waits as long as higher
  ones keep coming. The page shows each waiting message's place and how long it has
  waited.
- **One message is one turn.** Twenty waiting messages are twenty turns, one after
  another.

## 7. What holds, and what releases

- **No time limits.** `handed` and `taken` end by events (decision 87). When a message
  was handed and no echo comes, no later message passes it. **The hold must be visible**:
  the agent's line says "held at an unconfirmed message", for how long, and how many
  wait behind it. The user's stop or close releases it.
- **A restart keeps the line.** What waits belongs to the agent, not to one generation.
- **Settle before starting again** (row 17). Settling never waits: what cannot be read
  is `unknown`.
- **While the daemon of the agent's machine is down nothing is handed**, a stop and a
  close included. Running turns go on and their evidence is in the sidecar's file. This
  cost was accepted with decision 104.
- **A machine that is away**: its deliveries keep the last state the page saw, and the
  page says the machine cannot be reached.
- **An agent that is not running** (starting, crashed, lost): its deliveries wait.

## 8. What a stop and a close do to other deliveries

All of it is rows of section 4.

- **A stop takes effect: the message in progress.** Output already seen: `effect` stays.
  `taken` with no output: `no_effect`, `stopped` (row 22). Still `handed` with no echo:
  the sidecar settles it by its own rule ([sidecar.md](sidecar.md) section 4.4) and
  reports, and nothing is assumed here. Open requests end with the turn: a waiting or
  handed answer is `moot` (rows 9, 16).
- **A stop and what waits: nothing is touched.** After the stop the agent is between
  turns and the sidecar takes the next delivery by the ordinary rule (decision 110,
  «先按a做 简单», for now). **Known consequence**: if the user stops and writes nothing, the
  agent goes on at once with what waits. If the user wrote, that message is level 1 and
  comes next.
- **A stop when no turn runs**: `moot` (row 6a or 16; for an agent that is closed the
  reason is `agent_closed`, section 4.1). It leaves no message in the
  channel.
- **A close arrives (row 6)**: in that unit every other waiting delivery of the agent
  is `moot`, and a role's message goes back to `unclaimed` (row 9). From then on only
  closes of that generation are handed. A delivery that arrives later for that agent is
  `moot` at arrival. So no death can lead to anything handed after a close.
- **A close takes effect: what is in progress.** The sidecar reports each before
  `closed`: a message with output seen stays `effect`; `taken` without output:
  `no_effect`, `closed`; written and never echoed: `unknown`; **handed and not yet written when the
  close was read: `moot`, `agent_closed`** (row 16: nothing was written and the agent is
  closed, so the word is "not delivered", not "did not take effect"); an answer written
  and not proved: `unknown`; a stop: `moot`.
- **A close, a stop and a message wait together**: the close is handed first, then the
  stop; the message waits until the sidecar says it is free.

## 9. The one exception

**A close may have nobody to be handed to.** The other three kinds then wait or become
moot. A close cannot wait: "closed" is a promise to the user. So when the generation is
known dead, **the daemon carries the close out itself**, in the same two steps as any hand: it
commits `handed` first (row 18: its own hand, no sidecar and no `ask`), then ends what
that generation left (the marker sweep, [runtime.md](runtime.md) section 12.2), and on
the sweep's `Swept` writes `effect` (row 18a). Same states; only the hand differs. So
the page says "in progress" while processes are being ended, and "`handed` is stored
before anything is done" holds on this path too. A daemon that dies between the two
steps finds the close `handed` for a generation known dead and starts the sweep again:
it is idempotent under the close's action id.

- Not connected and **not** known dead (`lost`, or `starting` before the first `hello`):
  the close waits. Nothing is ended on a guess.
- **A close asked while the agent is starting** (decision 86) is a waiting close. The
  binding of a generation is itself a take for its close: a close always fits, so the
  daemon hands a waiting close in the unit that binds, and it is first in `owed`. The
  sidecar starts no harness. One that never connects: the launch's deadline makes the
  generation known dead, and rows 18 and 18a follow.

What is **not** an exception, checked on the page: a close affecting other deliveries
when it arrives (rows 6 and 9); a close of a generation already closed (row 6c: nothing is carried
out); "fits" being one of four conditions; "one in progress"
holding for messages only; and speed. Between the user's press and the sidecar acting lie
one `more`, one `take` and one commit, on one machine. That is an estimate, not a
measurement; [perf.md](perf.md) measures it. If it fails, the smallest change is "`more`
carries the stop or the close", with `handed` still committed first.

A request the agent itself makes (an approval, a question) is not a delivery. It goes
from the agent to the user and keeps its own row, open or settled (`approval`).

## 10. A failed message, and who is told

Decisions 114 and 115.

- When a message written **by an agent or by the system** ends `no_effect`, `unknown` or
  `moot`, the side that writes the end posts, in the same unit, **one system message to
  the agent that wrote it**: which message, and how it ended. It is an ordinary message
  of level 1, in the failed message's place, with `record_kind` `delivery_failed` and the
  failed message as its record.
- **A notice that itself fails causes no further notice.** No loop.
- **When the writer cannot be told** (it is closed; or the system wrote the message, a
  failed notice included), the failed message appears under **"needs you"**
  (decision 115).
- The user's own message gets no notice: the user sees its state.
- When `unknown` later becomes `effect` (row 25) nothing more is posted.
- A stop, a close and an answer get no notice: whoever asked sees the state.

**OPEN, asked of the user (F8).** The bullets above are decisions 114 and 115 taken by
their words, and they stand until the user answers. Taken by their words they cost this:
every system message that ends `moot` because its recipient is closed (an idle reminder,
"assigned to you", a failure notice) is under "needs you", so stopping or abandoning a
team with waiting messages fills it; and each failed message of an agent is one level-1
notice, one turn of its writer, so closing a worker with k waiting messages of the
teamlead gives the teamlead k turns. **Proposed, not decided**:

1. A system message that ends `moot` because its recipient is closed goes nowhere: no
   notice and no "needs you". Every other failure as decision 115 says.
2. The failure notices that one unit owes to one writer are **one** message that lists
   the failed messages, not one each.
3. How such an item leaves "needs you": when the user has read it, as an unread @ does.
   [README.md](README.md) section 5.2 names it among what "needs you" holds.

Point 3 is needed whatever the answer to 1 and 2, and is written into README 5.2 and
[chat.md](chat.md) section 7 as proposed.

## 11. Resending is not done

Decision 113 («先不做重发了»). It sets aside decision 71. No transition, no button, no
command, no word in a guide. Whoever sees "did not take effect" or "cannot be confirmed"
and wants it sent writes again; that is an ordinary new message.

What is already built for it stays in the code and is not offered, as with the merge
queue (decision 74): chat's `resend`, its `resendable` check, the port's `resent`, and the
column `message.resend_of`, which nothing sets.

## 12. What the page did not cover

None of these is the user's decision. **Accepted** means the review of this text agreed
and the manager took it over. **Proposed** is still to be agreed. **Open** is with the
user. The page shown to the user gets the same rows: 6c, 14a, 17a, 18 and 18a are rows
the page does not have yet.

| # | What the page did not cover | The answer written here | Stands |
|---|---|---|---|
| F1 | The page names a stop's turn "by the message that started it". A turn can start without a message | The turn's stored number, as now (section 2) | Accepted |
| F2 | A message handed and provably never written | `no_effect`, `not_written`, by a row of its own (14a; from a dead generation's file, row 17); the writer is told. The state table says so: such a message is not in the conversation (sections 3, 5.1) | Accepted |
| F3 | The refusals the present rules make at acceptance, beyond "the agent was closed" | All are row 6a, `moot` with the present reason codes, the first that applies. The page's word changes from "did not take effect" to "not delivered" (section 4.1) | Accepted |
| F4 | An answer that does not fit its request | Refused when written; no delivery (section 4.1) | Accepted |
| F5 | How arrival finds what has no row yet, without a walk over history | One bound per side and source ([data.md](data.md) section 6.3). A take-back written after arrival is not behind that bound: section 4.2 says how it is read | Accepted |
| F6 | The order number must be in the delivery's row for one index to order by it | Copied at arrival from the thing's row, never computed again ([data.md](data.md) section 6.2) | Accepted |
| F7 | A close and "not delivered": the page's table of words has none for a close | A close that names a generation the agent has left, or an agent that is not there, is `moot` (row 6a). A close of a generation already closed takes effect at arrival (row 6c) | Accepted |
| F8 | Decision 115 by its words puts every system message to a closed agent under "needs you", and row 24 costs the writer one turn per failed message | Written as decided. The proposal of section 10: a system message `moot` because its recipient is closed goes nowhere; the notices of one unit to one writer are one; an item leaves "needs you" when read | **Open** |
| F9 | Closing a finished team's teamlead read only "idle" | Also: nothing waiting or in progress for it ([permissions.md](permissions.md) X3; [README.md](README.md) sections 5.2 and 11) | Accepted |
| F10 | The Codex adapter took either the reply to `turn/start` or the `userMessage` item as the confirmation, whichever came first. The page's conclusion is that only the matching echo counts | The item alone is the echo. The reply is kept in the file and moves nothing ([sidecar.md](sidecar.md) section 5.2) | Accepted |
| F11 | The page ends the other waiting deliveries "when the close is written". The writer can be another machine than the keeper | It is done at the close's arrival on the agent's side, with the fence; for a close written on its own side that is the writing unit (section 4) | Accepted |
| F12 | After an emergency a delivery's thing can be gone from the project stream | Waiting: `moot`, `input_lost`. In progress: it ends by its evidence like any other, and the row stays with nothing to belong to ([inputs.md](inputs.md) section 4.11) | Accepted |
| F13 | The situation can change between a `take` and its `ask` (the harness starts a turn by itself), and a delivery committed `handed` can reach the sidecar only in a later `owed` | As first written: the sidecar never keeps the prompt; it writes it if the harness takes input then, else reports "not written" and the delivery ends `no_effect`, `not_written`. The review's change (write only if free when read, else not written) is **not applied**: the user is being asked about "never interrupt a running turn" itself (section 5.1) | **Pending the user** |
| F14 | Row 25 on the page is a message's. An answer can be `unknown` too | Row 25 holds for an answer: its proof, reported later by the same sidecar, makes it `effect` | Proposed |
| F15 | The page's example for row 25 is an agent that came back. Whose evidence counts | Only a report of the sidecar of the generation the delivery was handed to. A later generation's history is not read (the history could confirm it; adding that is one new notice kind, [sidecar.md](sidecar.md) section 5.6). So an `unknown` of a dead generation stays | Proposed |
| F16 | Row 17 on the page: anything less than proof is `unknown`. For an answer the file can prove that nothing was written | An answer with no mark in a readable file is `moot`, `request_ended` (section 5.2). An unreadable file is `unknown`, as the page says | Proposed |
| F17 | A message handed, and the sidecar reads a close before it writes it | `moot`, `agent_closed`, shown "not delivered: the agent is closed" (row 16, widened to a message). Before: "not written (closed)", shown "did not take effect" | Proposed |
| F18 | The page gives the same thing again at a repeated ask | A repeated `take` gives nothing that was handed; the `owed` of the next binding gives it (row 12). The effect is the same: the sidecar gets it again and acts once | Accepted |

## 13. Earlier decisions, on this mechanism

None is reopened. Each is said again in these terms.

| Decision | On this mechanism |
|---|---|
| 33: an @ never interrupts a running turn | A message fits only when the sidecar says `free`. The sidecar alone keeps this. (The rule itself is with the user now: F13) |
| 83, 85: the sidecar subscribes; one dispatch, one queue, one consumer | Kept. What the subscription carries changed: `more`, `owed` (what was handed to this generation) and `ask` (one delivery). The sidecar's queue is gone: what waits is in the database only (decision 104) |
| 86: a close while starting | A waiting close, handed at the binding (section 9) |
| 87: events first | `handed` and `taken` have no deadline. The launch deadline and the forced end of a close stay |
| 89: quota | The sidecar says `free: false` while the quota is used up. Messages wait in the database. When the harness says the account may be used again the sidecar takes. workriver sends no prompt of its own. The message whose turn hit the limit was echoed, so it is `taken`, and ends `no_effect`, `no_output`, unless output came first |
| 90, 94: the restart message | A system message, level 1, to the restarted agent. It is handed before any message of a lower level that waited. **Stated consequence**: it gets its arrival number when it is written, so level-1 messages that waited earlier (the user's, the system's) are handed before it. A restarted agent can act on such a message before it is told that it was restarted (a new session: before it is told to run its brief). Not changed here; the gaps below 1000 leave room for a number of its own if that is wanted |
| 91, 92, 100: a question, a denied card, its 1 minute | The click is an answer delivery. At the limit the sidecar settles the request and a waiting answer is `moot`, `request_ended`; one already written is not cut off. `effect` on a denied card means "the approval was submitted" |
| 93, 96, 97: what a close ends | Unchanged. It is how the close's evidence "the processes are gone" is reached. What is left alive is in `agent.close_outcome` and on the page; the close is `effect` when the harness is gone |
| 88, 95: a sidecar that does not answer; the user's sweep | Unchanged. A sweep is not a delivery: it names processes and the machine's daemon carries it out |
| 98, 99: raw frames | Unchanged; the file is also the evidence |
| 101: the page's three columns | Unchanged. The page shows the five words, a waiting message's place and wait, and an agent's hold |
| 71: resend once | Set aside by decision 113 (section 11) |
