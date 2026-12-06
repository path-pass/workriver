# next, revision 3.5: delivery — everything sent to an agent

**Status: FIXED NOW.** The main document is [README.md](README.md). This file is the one
place that defines how something sent to an agent goes from written to dealt with. Every
other file points here and repeats none of it.

It is written from the user's decisions 102 to 125 of 2026-12-02 (115 is replaced by 117
and 118) and from the page "a message's life", whose states and transitions the user
confirmed. The user asked for it to be thought from the whole: «不要有个特殊情况就加个if，
应该从整体思考基础规则是怎样的，用第一性原理».

So it has **seven base rules** (section 2). They say what a thing sent to an agent is and
what can be known about it. They say nothing about situations. Everything after section 2
is derived: each row of the transition table names the base rule it is an instance of,
and each case people ask about is one line in the table of consequences (section 7).
Section 7.1 says what is left that does not follow from them: nothing in the table.

**Why a file of its own.** [inputs.md](inputs.md) is about what the user does on the
page. Half of what is sent to an agent is not the user's (an agent's message, a system
message, a teamlead's stop, workriver's own close), and two of the user's inputs are not
sent to an agent at all (a gate answer, a sweep).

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
| The keeper of a thing; the role keeper | The **keeper**: the one side that may change a delivery's state. For a role's message it is the side that answers for the role (`message.recipient_side`) | — |
| The situation | The **situation**: the condition of the objects, as the sidecar states it when it asks | The `take` frame |
| "There is something" | The notice **`more`** | A frame, no content |
| The supervisor asks | The sidecar **takes**: the frame **`take`** | — |
| The service gives one | The daemon **hands**: the frame **`ask`**, sent after `handed` is committed | — |
| The echo | The **echo**: the harness repeats the id given with an input it took | Evidence (section 5) |
| The order number | **order number** | `order_no` |
| The arrival number | **arrival number** | `delivery.arrival_no` |
| The run of the supervisor | The **generation** it was handed to (one sidecar per generation, [sidecar.md](sidecar.md) section 1) | `delivery.handed_to` |
| Taking back | **Take back**. It is the void of [inputs.md](inputs.md) section 1.5 | `void_at` on the thing's own row |

**"Receipt" is not a word for these four kinds.** A receipt is left for a gate answer and
a sweep only ([inputs.md](inputs.md) section 1.2).

## 2. The base rules

| # | Base rule | From |
|---|---|---|
| **B1** | **A delivery asks that one fact become true about one object.** The four kinds are four facts (the table below) | Decision 106: one mechanism for the four |
| **B2** | **Its state is what is known about that fact**: nothing tried; an attempt recorded; part of the evidence; known true; tried and known not true; tried and not knowable; no longer possible, with nothing having reached the object; withdrawn before any attempt | Decision 103: explicit state management, from one message's life |
| **B3** | **One keeper stores the state: the side where the object lives. It changes the state only on evidence about that delivery, and what is known only grows.** An end changes in one way only, from "not knowable" to "known true"; that it does not also change to "known not true" is a choice (the confirmed page), not a consequence | Decision 103. Facts: the sender and the object can be on different machines that sync later; a harness cannot be asked what it took; time passing shows nothing |
| **B4** | **An attempt is recorded before it is made, and a delivery has at most one attempt that may have reached the object.** When evidence shows that the recorded attempt was not made, what is known is again "nothing tried", and that an attempt was recorded for that generation and not made stays known: the delivery waits for a later generation, never for the one that reported. Known gap, accepted (decision 123): a loss of power can lose the mark that says "about to act", and then one message that was written is written a second time | Decisions 119, 123. Facts: any process can die at any moment, and a harness does not deduplicate (measured for Codex: the same write twice ran two turns). Decision 104 (the daemon stores `handed` first, then gives) |
| **B5** | **An attempt is made by whatever can touch the object, and only when no other attempt of that kind on that object is in progress, which the keeper knows from its own rows, and the object is in a condition where the attempt means something, which whoever can touch it states. The keeper reads nothing else** | Decisions 102 («为什么要看agent空闲？？»), 104 (the sidecar asks). Facts: only the sidecar sees its harness; what a dead generation left, only the daemon can reach; evidence must name the delivery (B3), and two attempts of one kind on one object can leave evidence that names neither |
| **B6** | **Among the attempts that are possible now, the order is one stored number, then the arrival number, smaller first.** The number comes from the kind and from who sent it; nobody sets it and it never changes | Decisions 104, 105 («不由谁定，写死了»), 108 («优先级的存储全部设计成数字») |
| **B7** | **Whoever sent it is told when its fact did not become true, by one system message; a message the system wrote has no sender** | Decisions 114, 117 («谁发的告诉谁啊»), 118, 125 (the user is told as an agent is) |

**B1, the four facts.**

| | Message | Answer | Stop | Close |
|---|---|---|---|---|
| The fact | The agent's model has produced output from this input | This answer's exchange with the harness is complete (for a reply: its write to that open request is done), or the harness said the request is over. Nothing of what the harness did with it ([sidecar.md](sidecar.md) 5.5) | That running turn is cut short | The agent, at that generation, is closed: nothing of it runs, and nothing but the user starts it again |
| The object, named as it is stored | The agent. Or a role: then the object is whoever holds the role; it is fixed when the role's holder is claimed for it (row 3), and is not fixed again if that holder goes before an attempt is recorded | A request: `(agent, generation, request)` | A turn, by its number: `(agent, generation, turn)` | The agent at a generation |
| The object is gone when | The agent is closed, or a close of its present generation has arrived at its keeper. For a role: when the role is, that is, its intent is abandoned, done or gone | The request has ended or was answered, or a close of the agent's present generation has arrived at its keeper | The turn has ended, or a close of the agent's present generation has arrived at its keeper | The agent has left that generation |
| What can touch it | The living harness, through its sidecar | The same | The same | The living harness through its sidecar; what a dead generation left, the daemon |
| The condition in which an attempt means something, as whoever can touch the object states it (B5) | `free`, as the sidecar states it (below). Today that is "between turns": **a condition, not a principle** (decision 116, section 8) | The request is open | That turn is running **and something of it can be interrupted now**: `turn`, as the sidecar states it (below; decision 137) | Always |
| "No other attempt of that kind on that object is in progress" (B5), from the keeper's own rows | No other message of that agent is `handed` | No other answer to that request is `handed` or `taken` | No other stop of that turn is `handed` or `taken` | No other close of that generation is `handed` or `taken` |
| Order number (B6) | 1000, 2000, 3000, 4000 | 300 | 200 | 100 |
| The evidence comes in two steps | No: either of two, each enough (section 5) | No | Yes: the interrupt was written, then the turn ended interrupted by it (not decided otherwise) | No |

**B2, the nine states.** They are the page's nine, each one thing known:

| What is known | The page | `delivery.state` | Kinds | The page's word for the user |
|---|---|---|---|---|
| Nothing tried; the object is not fixed (a role with no holder) | 待认领 | `unclaimed` | message | not delivered |
| Nothing tried; the object is fixed | 排队 | `waiting` (or no row yet: the keeper has not come to know the thing) | all | not delivered |
| An attempt is recorded, and it may have reached the object | 已递出 | `handed` | all | in progress |
| The first step of a stop's evidence: the interrupt was written | 已接收 | `taken` | stop | in progress |
| Known true | 起效 | `effect` | all | took effect |
| Tried, and known not true: refused outright; or a stop whose turn ended another way | 未起效 | `no_effect` | message, answer, stop | did not take effect |
| Tried, and not knowable: watching ended, or what it left cannot be read | 无法确认 | `unknown` | message, answer, stop | cannot be confirmed |
| Withdrawn before any attempt | 已收回 | `taken_back` | message, answer, stop | taken back |
| No longer possible: the object is gone, and nothing reached it | 落空 | `moot` | all | not delivered, with why |

Two wait, two are in progress, five are ends. The five words of the page are unchanged.

**B5, how an attempt comes about.** The sidecar is what can touch a living harness, so it
states the condition, and the keeper's daemon answers:

1. The daemon tells the sidecar `more`. No content. It does so when something comes to
   wait for that agent, and when an attempt ends while another of that kind on that
   object waits (the keeper holds that exclusion, so the keeper says when it lifts).
2. The sidecar takes: `take`, with the situation.
3. The daemon commits `handed` (B4), then hands **one** delivery in `ask`: among those
   whose condition the situation meets, the first by B6.
4. The sidecar makes the attempt: it writes the prompt, writes the answer, interrupts, or
   closes.
5. The harness reacts. The sidecar notes it in its file, then reports. The daemon writes
   the state (B3).

The sidecar takes when it has bound, when the situation changes (its harness comes up, a
turn begins or ends, a request opens or settles, the quota comes back), when it receives
`more`, and after each `ask`. **What waits is in the keeper's database and nowhere else**
(B3): the sidecar holds nothing that waits, and its file holds evidence, not state.

The situation, as `take` states it ([sidecar.md](sidecar.md) section 3.3):

| Field | Means |
|---|---|
| `free` | A message can be written now. The sidecar's own judgement, whole: the harness is up, nothing is under way (no harness turn, no open request that holds, no prompt written and without its end), the quota is not known to be used up, no close was read ([sidecar.md](sidecar.md) section 4.4) |
| `turn?` | **The turn a stop can be carried out on now**, as the sidecar counts turns: the running turn, once the harness has named its own turn of it, so that the sidecar has something to interrupt. Absent between turns, and while the running turn holds nothing a stop can end: a message written that the harness has not answered yet, or requests alone. Like `free`, the sidecar's own judgement, whole ([sidecar.md](sidecar.md) section 4.5; decision 137). A turn that runs and cannot be stopped yet is still a turn: `free` is false |
| `open` | The ids of the requests that are open |

Part of the condition does not change while a sidecar lives, so the sidecar states it
once, in `hello`: **what it can carry out** (`carries`: the kinds of request, and the
shapes of answer; [sidecar.md](sidecar.md) section 3.3; decision 122). The daemon hands a
sidecar only what it stated. Every sidecar carries the four kinds; what an older one
lacks is a kind or a shape added after it was built. Anything added later that changes
what an attempt does is a new name in `carries`, never a field of a request already
named: an older sidecar ignores a field it does not know, and would report the attempt
done. Such a delivery waits, as any whose condition is not met. A message or a close is
handed after the agent's restart, to a sidecar that states it; an answer or a stop is
`moot` when that generation ends, because its request or its turn ends with it.

## 3. The states

Section 2 has what each state means. This table adds what is not known in each, and who
may change it (B3).

| State | Not known | Who may change it |
|---|---|---|
| `unclaimed` | Who will receive it, when | Its side, when the role has a holder |
| `waiting` | When its turn comes. **Nothing was given to any sidecar** | Its side |
| `handed` | Whether the attempt was made, whether the harness took it | Its side, on that sidecar's report or on its death. Back to `waiting` only on evidence that no attempt was made (row 14a) |
| `taken` (a stop only: a message has no state between `handed` and its end. A stop's two steps are kept as they were; whether a stop is done when its interrupt is written is not decided) | Whether the turn will end by this stop | The same |
| `effect` | Nothing | Nobody |
| `no_effect` | Nothing about the fact | Nobody |
| `unknown` | Whether the harness has it; for a stop, whether it cut the turn short | Only later evidence of done, to `effect` (row 25) |
| `taken_back` | Nothing | Nobody |
| `moot` | Nothing | Nobody |

**A thing the keeper has not come to know has no row.** It is waiting (or unclaimed) all
the same: the page shows "not delivered", with the machine offline when it is. When a delivery
waits because the agent's running sidecar did not state it can carry it out, the page
says so: "this agent's running sidecar is older", and for a message or a close "it is
delivered after the agent's restart". A delivery that came back by row 14a shows how many
times an attempt was recorded for it and not made.

## 4. The transitions

One table for the four kinds. An arrow that is not in it does not exist. **Every row is a
base rule applied to a kind and an event; the column "By" names it.** The row numbers are
the page's; 6c, 14a, 17a and 18a are rows the review of this text showed to happen.

**Actor**: the one that writes. **W** the unit that writes the thing; **S** the side that
keeps the delivery (its daemon); **—** nothing is written. The sidecar is never an actor:
it notes in its file and reports, and S writes. Kinds: M message, A answer, St stop,
C close.

| # | From | Event | Kinds | Actor | Written, in this order | To | By |
|---|---|---|---|---|---|---|---|
| 1 | — | Written for an agent | all | W | The thing's row with its order number (section 6) | `waiting` | B1, B6 |
| 2 | — | Written for a role | M | W | The message row with its order number | `unclaimed` | B1: the object is not fixed |
| 3 | `unclaimed` | The role has a holder: at arrival, or later when one is there | M | S | The agent | `waiting` | B1: the object is fixed |
| 4 | `unclaimed` | The sender takes it back | M | S | `taken_back` | `taken_back` | B2: withdrawn before any attempt |
| 5 | `unclaimed` | Any death; any machine away | M | — | Nothing. It waits. (The role itself ending: row 9) | unchanged | B3: no evidence |
| 6 | (not arrived) | The thing arrives on its side | all | S | The delivery row: its arrival number, the order number copied from the thing. **A close, in the same unit**: its row, with its intent's `start_try` (`closed_try`), **is** the keeper's record that a close of that generation has arrived: there is no fence beside it (the manager's decision from the base rules, 2026-12-03; [README.md](README.md) 3.4; [inputs.md](inputs.md) section 2.4). The agent is closed: every other waiting delivery of that agent goes by row 9, its object is gone (B1). Nothing of the close is attempted: it is `waiting` | `waiting` or `unclaimed` | B3: the keeper comes to know it. B6 |
| 6a | (not arrived) | It arrives and its object is gone or was never there | all | S | The row, `moot` and the reason (section 4.1) | `moot` | B2: no longer possible |
| 6b | (not arrived) | It arrives with a take-back already asked: the take-back is read first, before its object (section 4.2) | all | S | The row, `taken_back`. A close: it does not count as arrived, and nothing is ended. Nobody is told: the sender did it | `taken_back` | B2 |
| 6c | (not arrived), `waiting` | A close of a generation that is already closed: it arrives so, or the generation is known closed while it waits (the sidecar's `closed`, or another close of it takes effect) | C | S | `effect` (with the row, at arrival), from the recorded outcome. Nothing is attempted | `effect` | B2, B3: known true, by the keeper's own rows |
| 7 | `waiting` | A `take` from the bound sidecar of the agent's present generation, and this is the first by B6 among those that this sidecar stated it can carry out, that have no other attempt of their kind on their object in progress, whose condition the situation meets, and that has no attempt recorded for this agent at this generation or a later one | all | S | 1. `handed`, `handed_to` that generation, and the attempt of (agent, generation) recorded. 2. Only after the commit, `ask` with the content. 3. The sidecar makes the attempt | `handed` | B4, B5, B6 |
| 8 | `waiting` | The sender takes it back | all | S | `taken_back`. The answer says what really happened. A close: from then it no longer counts as arrived (only a close `waiting`, `handed` or `effect` does), so with the last such close of that generation the agent is no longer closed; nothing else is written. What its arrival ended stays ended (B3) | `taken_back` | B2 |
| 9 | `waiting`, `unclaimed` | Its object is gone (B1): its agent is closed, **one event however it came about** (a close of its present generation arrived, row 6; its sidecar's own `closed`; the sweep's end, row 18a): reason `agent_closed`; a stop's turn ended; an answer's request ended or was answered; the harness of its generation is gone (an answer, a stop: the one entry that the sidecar's `stopped` and `closed` and a generation known dead all reach); a role's intent is abandoned, done or gone. Or a role's holder was closed or replaced before an attempt was recorded | M A St | S | **In the unit that records the object's end**: `moot` and the reason. When that unit did not end it (a unit that failed, a sidecar's `closed` applied on another side first), the daemon's pass does, read from the keeper's rows: every delivery that has not ended, `waiting` included and also after the agent moved on, whose object the agent's row shows gone (runtime.md 12.1), before the next holder takes or the next generation is claimed (12.4). A role's message whose holder went goes back instead, with its arrival number kept: its object is not fixed again. An attempt is of (agent, generation): the attempts recorded stay, whoever holds the thing next, so a new holder takes it at once and the generation that reported never gets it again; `not_made` stays | `moot` / `unclaimed` | B2; B1 for the role; B4 |
| 10 | `waiting` | The harness of its generation is gone, or the sidecar, the daemon or the machine dies; the agent starts again; and the object is not gone: a message, a close | M C | — | Nothing. It keeps its numbers. (An answer or a stop: its object went with the harness, row 9; a death that is not the harness's is no evidence about them. A close is about the processes, which may outlive the harness: the generation's `closed` (row 13, 6c) or, known dead, the daemon (row 18)) | unchanged | B3: no evidence; B1: the object is not gone |
| 11 | `handed` | The sidecar reports that the interrupt was written (a stop) | St | S | `taken` | `taken` | B3: the first step of a stop's evidence; what is known only grows |
| 12 | `handed`, `taken` | The same generation's sidecar connects again | all | — | Nothing. `owed` gives it the same deliveries; it answers from its file and never acts twice | unchanged | B4 |
| 13 | `handed` | The sidecar reports the kind's evidence of done: the processes are gone (C: the generation's `closed`); the request ended with the answer written (A) | A C | S | `effect`. The same unit settles what it affects (section 7); the generation's `closed` settles nothing of its own, since it ends every close of the generation itself | `effect` | B3 |
| 14 | `handed` | The sidecar reports that the harness refused it outright | M A St | S | `no_effect`, `refused` | `no_effect` | B2: tried, known not true |
| 14a | `handed` | The sidecar reports that it made no attempt, and the object is not gone: its harness was gone (a message), it cannot read the request (any kind), another attempt of its kind on its object was in progress there (`in_progress`, any kind), or the turn held nothing to interrupt when the stop was read (`nothing_to_stop`: what the `take` stated had changed) | all | S | `waiting`. `handed_to` stays, and the count of attempts recorded and not made goes up by one (`not_made`). The order number and the arrival number are kept, so it is in its old place for a later generation | `waiting` | B4: no attempt that may have reached the object was made; that one was recorded stays known. B2: nothing tried |
| 15 | `handed` | The sidecar reports that, after it acted, the harness died or was closed and the evidence never came | M A St | S | `unknown` | `unknown` | B2: not knowable |
| 16 | `handed` | The sidecar reports that the object went before it acted (for a message: it read a close first; for a stop: the turn had ended before the interrupt was written) | M A St | S | `moot` and the reason (a message: `agent_closed`) | `moot` | B2: no longer possible, nothing reached it |
| 17 | `handed`, `taken` | The generation it was handed to is known dead | M A St | S | Reads the dead sidecar's file in the reports' own terms (B3: evidence is evidence whoever reads it): what its action row proves has gone the live report's one path first (section 5.2). What is still `handed` or `taken` after it ends by how far the record went: no mark, as row 14a (or `moot` when its object went with the generation); past the mark, or a file that cannot be read, `unknown` | `unknown` / `moot` / `waiting` | B3: no more evidence can come, so what there is decides |
| 17a | `handed`, `taken` | The page machine changed, and the delivery was handed on the old one to a manager whose file the new page machine cannot read | M A St | S (the new page machine) | `unknown` ([inputs.md](inputs.md) section 4.10) | `unknown` | B2: not knowable; the turn is gone |
| 18 | `waiting`, `handed` | The generation of this close is known dead: no sidecar can touch what it left | C | S | **The daemon makes the attempt**, by the one hand (row 7's, its take-back read first): `handed`, `handed_to` that generation, committed first. No `ask`. It is the daemon's own entry, taken in the pass from the keeper's rows (runtime.md 12.1), apart from the reading of the file (row 17). A close already handed to that generation stays `handed`: **a close `handed` to a dead generation is the sweep in progress**. Then it starts ending what the generation left (section 9), under the close's own action id | `handed` | B5: the daemon is what can touch it. B4 |
| 18a | `handed` | The generation is known dead (handed by row 18, or to a sidecar that died), and what it left is ended: the sweep's `Swept`, under the action id of this close, while this close is still handed to that generation (an end that names no such close changes nothing) | C | S | `effect`; what is left alive in `agent.close_outcome`, written in the same unit on the agent's own side (for a manager: the agent's row first, then P's rows). The agent is closed (row 9) | `effect` | B3 |
| 19 | `handed`, `taken` | The daemon dies | all | — | Nothing. The sidecar goes on noting; it reports when the daemon is back | unchanged | B3 |
| 20 | `handed`, `taken` | The sender asks to take it back | all | — | Nothing. The answer gives the real state: already handed | unchanged | B4: a recorded attempt cannot be unmade |
| 21 | `handed` (a message); `taken` (a stop) | A message: **either evidence, whichever comes first**: the harness's echo of it (`outcome`, done, prompted), or the model's first output that is its own (`used`; section 5). A stop: the turn ended interrupted by this stop | M St | S | `effect`. A message's turn is the one the evidence names, and is kept; the other evidence, when it comes after, moves nothing. A stop: the same unit settles what it affects (section 7) | `effect` | B3 |
| 22 | `taken` | The sidecar reports that the stop's turn ended another way, known (decision 120) | St | S | `no_effect`, `ended_otherwise` | `no_effect` | B2: known not true |
| 23 | `taken` | The sidecar reports that how the stop's turn ended is not known (the harness died or was closed while it ran) | St | S | `unknown` | `unknown` | B2: not knowable |
| 24 | rows 6a, 9, 14, 15, 16, 17, 17a, 22, 23 | A delivery **the user or an agent sent** ends `no_effect`, `unknown` or `moot` | all | S | **In the unit that writes the end**: one system message to whoever sent it (section 10) | unchanged | B7 |
| 25 | `unknown` | Evidence of done that names it is reported later: the echo or `used` (a message); `outcome`, done, answered (an answer); the turn's end interrupted by this stop (a stop) | M A St | S | `effect`. There is no arrow from `unknown` to `taken` | `effect` | B3: what is known only grows |

A death at any moment leaves a true or a cautious state, by B4 and B3: before row 7 (or
18) commits nothing was attempted, so `waiting` is true; after it commits and before the
attempt, the row says `handed` and nothing happened, which is cautious, and row 14a puts it back
when the evidence shows it; the sidecar notes before it reports, so a lost report is repeated from the file, and a note lost with the
sidecar is row 17's "less than proof".

**No loop within a generation; across generations the returns are not bounded.** A
delivery goes back to `waiting` only on evidence that no attempt was made, and by B4 it is
never handed again to the generation that reported; so within one generation nothing
returns twice, and nothing returns by time or by a retry. The evidence is of two kinds.
The sidecar's report is positive. "No mark in a readable file" of a generation known dead
is an absence: it is good only while the mark is durable before the first byte, which a
loss of power can break (B4's known gap, decision 123). Across generations nothing limits
the rounds: whatever ends the sidecar or the harness after `handed` and before the mark
returns the delivery, in its old place, to the next generation, and if the cause repeats
so does the return. Each round is a real start and a real end of a generation; the row
counts them (`not_made`), the page shows the count, and a take-back ends it (row 8).
**The rounds are not bounded for now** (the user's decision 126: «先不设上限»). What was written with
an outcome not known stays `unknown` and is never given again by itself.

### 4.1 Arrival

Arrival is the moment the keeper comes to know a thing: the delivery gets its row and its
arrival number, in one unit per thing ([code.md](code.md) section 2). It reads nothing
about whether an attempt is possible now (B5); it reads the keeper's own rows of the
object, to see whether the object is gone (row 6a).

| The thing | Arrives |
|---|---|
| Written in the project stream (the user's and a manager's messages, an answer, a stop, a close) | When project state is current and settled ([inputs.md](inputs.md) section 1.6, which is that file's rule, not this one's), **in `ord` order** |
| A message written in a machine stream | When it is there, in the order it came to this machine |
| A teamlead's stop or close of a worker; workriver's own close | It is written on its side: the delivery row is the thing, in the writing unit |

Why a delivery is `moot` (rows 6a, 9, 16). The reasons are names for B2's "no
longer possible", by what the keeper's rows show: most say that the object is gone
(section 2's table), `not_visible` that the fact can never be true of an object that is
there, `input_lost` that the thing itself is gone; where several apply, the first in
this order is stored.

| Reason | The object | The page says |
|---|---|---|
| `agent_closed` | A message, an answer, a stop: a close arrived for the agent's present generation, or it is closed. (A second close is not `moot`: row 6c) | "not delivered: the agent is closed" |
| `no_target` | No such agent, request or turn on this side | "not delivered: it is not there" |
| `agent_restarted` | A stop, a close or an answer: the agent has left the generation it names | "not delivered: the agent restarted since; look at it as it is now" |
| `turn_ended` | A stop: the turn is not running any more | "not delivered: that turn has ended" |
| `request_ended` | An answer: the request has ended | "not delivered: the request has ended" |
| `already_answered` | An answer: the request ended with another answer written to it | "not delivered: answered by another answer" |
| `intent_abandoned` | A message: the intent is abandoned, done or gone from the project stream, or the team is stopped, so its agents are closed or being closed and its roles are gone. Also for a message still `unclaimed` | "not delivered: the intent is abandoned" |
| `not_visible` | A message: the recipient may not read that place (a blind worker @-ed outside its review's thread), so the fact can never be true. An agent's scope never changes | "not delivered: it sees only its review's thread" |
| `input_lost` | The thing itself is gone from the project stream after an emergency ([inputs.md](inputs.md) section 4.11) | (not shown: there is nothing to show it on) |

**A role has a holder** when the agent with that role (the project's manager; the
intent's teamlead) on this side has no close arrived for its present generation. A holder
that only crashed is still the holder.

Why a delivery is `no_effect` (section 5): `refused`, `ended_otherwise`
(a stop that was written, and its turn ended another way: "did not take effect: the turn
ended another way"). A message has `refused` alone: `no_output` and `stopped` went
when its two evidences stopped being steps in sequence.

### 4.2 Take back

B2 and B4: a thing can be withdrawn while nothing was attempted, and not after. The
sender's side sets `void_at` on the thing's own row ([inputs.md](inputs.md) section 1.5);
the keeper decides, in its database: rows 4, 6b, 8, or row 20's "already handed".

Since the keeper decides at the moment it acts, **every unit that moves a delivery
towards an agent reads the thing's `void_at` first**: the claim (row 3) and the hand
(row 7). So that the page says "taken back" before the next `take`, the keeper also
reacts to a change of a table that holds things and writes rows 4 and 8 for what still
waits ([data.md](data.md) section 6.2 has the index).

The page has the button for a waiting message only (decision 111). That is the page's
choice, not a rule of the mechanism: an answer, a stop and a close can be taken back by the same
rows. A close that waits was not attempted: its arrival only made the keeper know that
the other deliveries' object is gone.

## 5. Evidence

B3. Evidence is defined per kind and per harness, **and only evidence that names the
delivery counts**: the action id it carries, or, where the harness names none, being the
only attempt made on that exact object. Another turn's end, time passing, or "not seen"
is never evidence.

| Kind | About to act | Taken | Done | Refused outright | Its object went first |
|---|---|---|---|---|---|
| Message | The sidecar's mark before the first byte | — | **Either of two, whichever comes first** (the user's decision of 2026-12-06, «现在的两步保留 条件改成or», which replaces decision 107's two steps in sequence). **The echo**: the harness's own frame that names this message. **The model's output that is this message's**: what the harness's protocol ties to it (below). Output that cannot be tied to one message is evidence of none, and **order in time ties nothing**. Not the turn's end | An error reply to the write that the adapter knows as a refusal | A close was read first |
| Answer | The mark | — | The sidecar's `outcome`, done, answered, whichever way it came to it (sidecar.md 5.5: the answer's exchange with the harness complete, which for a reply is its write done; or the harness's word that the request is over). The keeper takes that outcome as it is and asks for nothing more. It says nothing of what the harness did with the answer; that is the agent's output | The harness refused the answer | The request was withdrawn or ended before the write |
| Stop | The mark | — | That turn ended interrupted, and this stop is the one named, or the only one made on it | An error reply to the interrupt | The turn was not running |
| Close | The mark | — | The harness's processes are gone | — | — |

Per harness:

| | Codex ([sidecar.md](sidecar.md) section 5.2) | Claude |
|---|---|---|
| The echo | `item/started` or `item/completed` of a `userMessage` whose `clientId` is the action id. The success reply to `turn/start` is not the echo: it can come before the item and carries no action id | N3 states it |
| Output | The first item of the model that starts after the echo, in the echo's turn: a message, reasoning, a tool call. Which item kinds count is the Codex adapter's list (sidecar.md 5.2) | N3 states it |
| A refused prompt | An error reply to `turn/start` | N3 |

**What ties a frame to a message is the harness's protocol, said by its adapter;
nothing else does** (B3: only evidence that names the delivery counts).

| | A harness that echoes during the turn (Codex; Claude Code, N3 states its item) | A harness that does not (an ACP agent, by its schema; none was run) |
|---|---|---|
| The echo | The item that carries the action id | None |
| The model's output that is this message's | The first item of the model that starts after the echo, in the echo's turn | **The reply to the call that wrote the prompt** (`session/prompt`), and nothing else: the protocol ties it to the prompt by the call's own id. A `session/update` carries no id of a prompt, so **no live update is evidence**, with one prompt outstanding or with several: the agent's own work may send one first |
| What that evidence says | The harness has the message | The same, for **any result** of the call, whatever its stop reason (`end_turn`, `cancelled`, `refusal`, `max_tokens`, `max_turn_requests`): the delivery is `effect`. What the turn then did is the turn's end, shown as that and never as the delivery's state |
| A refused prompt | An error reply to the write | An error reply to the call |
| The harness gone first | `unknown` | `unknown` |

**The cost of that, on a harness with no echo, stated for the user** (a question,
below): its message is shown "in progress" for the whole turn and "took effect" only
at the turn's end; and **one prompt is outstanding at a time**: its adapter writes no
prompt while a call of its own is unanswered (ACP's base protocol does not say what a
second prompt does while one runs), so a message read then is "not written",
`in_progress`, waits again (row 14a) and is handed when the agent is free. That holds
wherever a prompt is read with one outstanding: the narrow window of decision 116,
and a delivery given again in `owed`. Such a harness never has a message join a
running turn. The other choice, not taken here because it can be wrong: count a live
update as the message's while exactly one prompt is outstanding.

**What still has a state between `handed` and its end is a stop**: `taken`, when its
interrupt was written and its turn's end is still to say what became of it. A
message, an answer and a close have none. Whether a stop is done when its interrupt is
written has not been decided by the user, so a stop's two steps stand as they were.

### 5.1 What the sidecar reports, and the state it gives

| The sidecar reports ([sidecar.md](sidecar.md) section 3.3) | The delivery | Row |
|---|---|---|
| **A message** | | |
| `outcome`, done, prompted in turn n (the echo) | `effect`, turn n | 21 |
| `used` for that action, naming the turn it is in | `effect`, in that turn, when the message is still `handed`; nothing when the echo came first | 21 |
| `turn_ended` of turn n, however it ended | Nothing of a message: one that had its evidence is `effect` already, and one `handed` with neither is not moved by a turn's end (its `outcome` is still to come: "in doubt" when the harness goes) | — |
| `outcome`, not written: closed | `moot`, `agent_closed` | 16 |
| `outcome`, not written: harness gone | Back to `waiting`, for a later generation | 14a |
| **An answer** | | |
| `outcome`, done, answered | `effect` | 13 |
| `outcome`, not written: request ended; harness gone | `moot`, `request_ended` | 16 |
| `outcome`, not written: closed | `moot`, `agent_closed` | 16 |
| **A stop** | | |
| `outcome`, done, interrupted | `taken`: the interrupt was written; its turn's end decides | 11 |
| `turn_ended` of its turn, interrupted, `stopped_by` this stop | `effect` | 21 |
| `turn_ended` of its turn, finished or interrupted by another | `no_effect`, `ended_otherwise` | 22 |
| `turn_ended` of its turn, unknown | `unknown` | 23 |
| `turn_ended` of a turn whose stop is `handed` (not yet written) | Nothing: the end of the turn is no evidence about it | — |
| `outcome`, done, already ended (its turn was not running when it was read) | `moot`, the first reason of section 4.1 (`turn_ended`, or `agent_closed` when a close had arrived) | 16 |
| `outcome`, not written: closed | `moot`, `agent_closed` | 16 |
| `outcome`, not written: harness gone | `moot`, `turn_ended` | 16 |
| **A close** | | |
| `closed` | A fact of the generation: every close of it that has not ended, waiting or handed, is `effect`, in one pass, with nothing propagated. Every other delivery in progress was reported before it. A close ends by this alone: its own `outcome` is no evidence of done. Then the harness of the generation is gone, as below | 13, 6c |
| **The generation** | | |
| `stopped`, `closed`, or the generation known dead (section 5.2): the harness of this generation is gone, one entry | What waits of its answers and stops is `moot` (`request_ended`, `turn_ended`); its messages wait for the agent; its closes are decided by `closed` or the daemon | 9, 10 |
| **Any kind** | | |
| `outcome`, refused | `no_effect`, `refused` | 14 |
| `outcome`, not written: cannot read the request; in progress (another of its kind on its object); nothing to stop (a stop) | Back to `waiting`, for a later generation. An answer or a stop is `moot` when this generation ends (row 9) | 14a |
| `outcome`, in doubt (not a close) | `unknown` | 15 |
| A report a kind cannot have (a close "harness gone") | Nothing: a row is its from, kind, evidence and to, and no row takes that evidence from that state | — |
| A later `outcome`, done, prompted, or a later `used`, for a message that is `unknown`; a later `outcome`, done, answered, for an answer that is `unknown`; a later `turn_ended` interrupted by a stop that is `unknown` | `effect` | 25 |

**An end that is not known is unknown.** A `turn_ended` with `how` `unknown` (the harness
died or was closed while the turn ran) is evidence of nothing for a stop taken for that
turn: it ends `unknown` (row 23). A message is not moved by any end of a turn. `ended_otherwise` is only for a turn that finished, or that another stop's
interrupt ended. The harness's reply to an interrupt proves the write and nothing more,
whatever it says.

### 5.2 A generation known dead (row 17)

When the sidecar is dead no more evidence can come, so what it left decides (B3). From
its file ([sidecar.md](sidecar.md) section 4.2), in order:

1. The daemon applies the reports that the file holds and it never applied (the event
   rows above its position), as if the sidecar had sent them.
2. For what is still `handed` or `taken`, the file is read in one vocabulary, the reports'
   own (B3: evidence is evidence whoever reads it). The action row proves an outcome, and
   for a message its `used` too. Those reports are applied by **the
   same function as a live report**, in order, in the same unit: the turn a message's evidence names is
   kept (row 21), and what a report settles is settled (a recorded `answered`
   makes the request's other answers `moot`, `already_answered`, before step 3). Where they
   leave it in progress, or the file proves none, how far the record went decides (row 17):

| | The file shows | Ends | By |
|---|---|---|---|
| Any of the three | An outcome the action row proves, and for a message its `used` | As section 5.1 gives it, by its own row: the echo, or the `used` of its action, `effect`; answered, `effect`; refused, `no_effect`; not written, as 14a or 16 | B3 |
| Message | No mark, in a readable file | Back to `waiting` (row 14a): the agent's next generation takes it | B4: no attempt that may have reached the object was made |
| | The mark, no outcome | `unknown` | B2 |
| Answer | No mark, in a readable file | `moot`, `request_ended` | B2: nothing reached the request, and it ended with its generation |
| | The mark, no outcome | `unknown` | B2 |
| Stop | No mark, in a readable file | `moot`, `turn_ended` | B2: nothing reached the turn, and it ended with its generation |
| | The mark, or the interrupt written, and the turn's end not noted | `unknown` (decision 121) | B2: not knowable whether this stop cut the turn short |
| Message, answer, stop | The file or its directory cannot be read, or is gone | `unknown` | B2: not knowable |

3. The harness of the generation is gone with it: the one entry of section 5.1 (rows 9,
   10).

This is done before the agent starts again. What cannot be read is `unknown`; but a report
of step 1 whose entry waits for a stream (what it names is not in this copy yet) waits, and
so does the rest. Until the file is read to its end (steps 1 and 2 done, or the file found
unreadable) the generation is owed that read: a local row records it with the death
(`agent_unread`, [data.md](data.md) 6.3), the daemon's pass reads on from the position in
that file each time the rows change, and no new generation of the agent is claimed. It is no
cancellation: what waits for the agent goes on to its next generation. A close of the dead
generation is rows 18 and 18a and needs no file.

The wait stays (the manager's decision of 2026-12-03, told to the user; [README.md](README.md)
3.4): nothing ends it but the read. It is short in practice: a team is on one machine, and the
sender's row comes from the same machine as its message. A stream known lost for good is the
emergency takeover's (N6), which will say how such a file is settled.

## 6. The order

B6: **the smaller order number first; with equal order numbers, the smaller arrival
number first.**

| Close | Stop | Answer | Message, level 1 | Level 2 | Level 3 | Level 4 |
|---|---|---|---|---|---|---|
| 100 | 200 | 300 | 1000 | 2000 | 3000 | 4000 |

| A message sent by | Level | Decision |
|---|---|---|
| The user; the system | 1 | 105, 108 |
| A manager | 2 | 105 |
| A teamlead | 3 | 105 |
| A worker | 4 | 105 |

- The writing unit computes the number from what the sender is at that moment and stores
  it in the thing's own row. No request names one, and no code maps a kind to an order
  when handing: handing compares numbers.
- Which numbers, and the gaps between them, are this design's choice (decision 108 left
  it): a level or a kind added later takes a number between two and no stored row
  changes.
- The arrival number is taken on the keeper's side, from that side's counter, at arrival.
  It is never a clock and never an id.

## 7. Consequences

Nothing here is a rule. Each line is what the base rules give for a case.

| The case | What follows | By |
|---|---|---|
| A turn is running when a message arrives | It waits in the database. The situation says not free, so the message's condition is not met. When the turn ends the sidecar takes again | B5 |
| A higher level arrives while lower ones wait | It is handed before them, and never before the message being attempted | B6, B5 |
| A lower level waits while higher ones keep coming | It waits. Starvation is not handled (decision 109); the page shows each waiting message's place and how long it has waited | B6 |
| Twenty messages wait | Twenty turns, one after another | B5: one message is attempted at a time |
| A message was handed and neither of its two evidences has come | No other message is handed (as soon as either comes it is `effect`, and the next may be). No time limit ends it (decision 87 says the same). The agent's line says "held at an unconfirmed message", for how long, and how many wait behind it. The user's close ends it; a stop does not (the next row) | B3: time is not evidence |
| A stop is given for a turn whose message the harness has not answered yet | The stop waits: the situation states no turn that can be stopped, so its condition is not met, and it is not handed to be reported as done or as too late. When the harness names its turn the sidecar takes again, the stop is handed and the interrupt is written. **If the harness never answers, the stop keeps waiting and the message stays in progress**; the close ends both (the stop `moot`, `agent_closed`; the message `unknown`). The page shows how long the message has been unconfirmed; nothing is settled by that time (decision 87) | B5; decision 137 («sidecar接受停止 不应该是先扣下来 agent回复收到，sidercar执行停止吗») |
| A stop is given for a turn that holds only open requests | It waits, for the same reason: the harness has no turn to interrupt. When the requests settle the span ends and the stop is `moot`, `turn_ended` (row 9) | B5, B1 |
| The situation changed between the `take` and the `ask`; or a delivery committed `handed` reaches the sidecar only in a later `owed` | The sidecar makes the attempt it was given: it writes the message. Under Codex it joins the running turn. Where the adapter cannot write a prompt while one is outstanding (a harness with no echo, section 5), in the window and at an `owed` alike: "not written", `in_progress`, and it waits again (row 14a). Nothing else is said or built for this (decision 116, section 8) | B4: the attempt is recorded and is the only one |
| The same sidecar connects again | `owed` gives it what was handed to it and has not ended; it answers from its file and acts once. A repeated `take` gives nothing that was handed | B4 |
| The daemon of the agent's machine is down | Nothing is handed, a stop and a close included. Running turns go on and their evidence is in the sidecar's file | B3, B4: only the keeper records an attempt. The cost was accepted with decision 104 |
| The agent's running sidecar is older and did not state this kind of request or this shape of answer | The delivery waits and the page says why; other deliveries pass it, as they pass anything whose condition is not met. A message or a close is handed after the agent's restart. An answer or a stop is `moot` when that generation ends: its request or its turn ends with it | B5, B6, B1 |
| A request reaches a sidecar that cannot read it, though it stated it can | The sidecar reports "not written: cannot read", and the delivery waits for a later generation (row 14a); the page says why and shows the count. Nothing is held behind it. If the next generation is the same binary it happens once more per generation: the rounds are not bounded (section 4) | B4 |
| The agent's machine is away | Its deliveries keep the last state the page saw, and the page says the machine cannot be reached | B3 |
| The agent is not running (starting, crashed, lost) | What waits, waits: a message's object is the agent, not one generation of it | B1 |
| The harness dies | A waiting answer or stop is `moot` (row 9): the request and the turn ended with it. A waiting message stays (row 10) | B1 |
| A role has no holder; its holder is closed while the message waits | `unclaimed`; back to `unclaimed`. The next holder gets it (decision 112) | B1: the object is not fixed |
| A message to an agent that is closed | `moot`, `agent_closed` | B2 |
| A stop of a turn that has ended; an answer to a request that has ended | `moot` | B2 |
| The user stops a turn | The message of that turn is `effect` already, by its echo or its output, and stays so. An answer to that turn's requests that waits, or was handed and not written, is `moot`; one whose outcome is recorded keeps it; one marked and still without outcome gets it as any other does (sidecar.md 5.5). What waits is not touched: the harness is between turns and the sidecar takes the next delivery. If the user stops and writes nothing, the agent goes on with what waits; if the user wrote, that message is level 1 and comes next (decision 110) | B2, B5, B6 |
| A close arrives | The keeper knows from then that the object of every other delivery of that agent is gone (B1); the close's row is that record (no fence). Every other waiting delivery of the agent is `moot` in that unit (a role's message: `unclaimed`), and later arrivals for that agent are `moot`. The close itself waits: nothing of it was attempted | B1, B2 |
| A close is carried out while things are in progress | The sidecar reports each before `closed`: a message that had its echo or its output is `effect` and stays; written with neither, `unknown`; handed and not yet written, `moot`, `agent_closed`; an answer whose outcome is recorded keeps it (`done`, answered, stays `effect`: a close moves nothing that has ended); an answer marked and still without outcome, `unknown`, whatever the shape of its exchange; a stop that was written, `unknown` (its turn ends `unknown`, row 23); one not written, `moot` | B2 |
| A close and a stop arrive in one unit; a close arrives while a stop waits | The close's arrival makes the stop `moot`, `agent_closed`: its turn is gone for it (B1). Only the close is handed | B1, B6 |
| A close is written on another machine than the agent's | The close counts, and what waits ends, when it arrives on the agent's side | B3: the keeper acts on what it knows |
| A close of a generation that is already closed | `effect` (row 6c): at arrival, or when the close before it takes effect | B2: known true |
| A second close while one is being attempted; a second answer to one request; a second stop of one turn | It waits: another attempt of its kind on its object is in progress. When the first takes effect, the second close is known true (`effect`, row 6c), and the second answer and the second stop are no longer possible (`moot`: `already_answered`, `turn_ended`). When the first ends otherwise and the object is still there, the keeper sends `more` and the second is handed | B5, B2 |
| A close, and no sidecar lives | The daemon makes the attempt (section 9) | B5 |
| A close asked while the agent is starting (decision 86) | Nothing can touch the generation yet, so it waits. When the sidecar binds it is handed in that unit, first in `owed`, and the sidecar starts no harness | B5, B6 |
| A message was handed, and the sidecar's report or its file shows it was never written | It waits again, in its old place, and a later generation takes it. The row keeps that an attempt was recorded and not made, and how often; the page shows it. Nobody is told: nothing failed. It can be taken back again (row 8) | B4, B2 |
| A message was written, and whether the harness took it is not known | `unknown`. It is never given again by itself; its sender learns of it and may write again | B4, B7 |
| An answer or a stop was handed and never written | `moot`: the request or the turn went with the harness, so there is nothing to wait for | B1, B2 |
| The dead sidecar's file cannot be read | `unknown`. The agent is started all the same | B2 |
| An `unknown`, and the agent came back | It stays `unknown` unless evidence that names it is reported. Today only the sidecar it was handed to reports such evidence; nothing reads a later generation's history ([sidecar.md](sidecar.md) section 5.6) | B3 |
| The quota is used up (decision 89) | The situation says not free; messages wait. When the harness says the account may be used again the sidecar takes. The message whose turn hit the limit was echoed, so it is `effect` | B5, B2 |
| An agent is restarted and told so (decisions 90, 94) | The restart message is a system message of level 1 with the arrival number of the moment it is written. Level-1 messages that waited earlier are handed before it: the agent can act on one before it is told it was restarted | B6 |
| A question, a denied card and its 1 minute (decisions 91, 92, 100) | The click is an answer. At the limit the request ends and a waiting answer is `moot`, `request_ended`; one already written is not cut off | B1, B2 |
| The page machine is changed | A role's waiting messages go to the new manager; those for the old manager by name are `moot`; what the old one left in progress is `unknown` (row 17a) | B1, B2 |
| After an emergency a delivery's thing is gone from the project stream | Waiting: `moot`, `input_lost`. In progress: it ends by its evidence | B2, B3 |
| A request the agent itself makes (an approval, a question) | Not a delivery: it goes from the agent to the user and keeps its own row (`approval`). The user's answer to it is a delivery | B1 |

### 7.1 What does not follow from the base rules

**Nothing in the transition table or in section 5.** Three places did not follow when this
text was first written from the base rules; the user settled each as the base rules
give:

| The place | Now | Decision |
|---|---|---|
| A stop that was written while its turn ended another way | `no_effect` (B2) | 120 |
| A stop that was written and whose outcome cannot be known | `unknown` (B2) | 121 |
| A request the sidecar cannot carry out | Never handed to it: the sidecar states in `hello` what it can carry out (B5). The outcome "not written: not supported" is gone | 122 |

("At most one attempt" for an attempt provably not made was a fourth; decision 119
changed B4.)

Not derived, and said so in the rule itself: B3's "an end changes to known true only" is
a choice. An `unknown` that later evidence shows did not take effect stays `unknown`
(row 17a makes the case real: the old page machine's file may be read later).

Not derived either, and not rules of the mechanism: when a thing written in the project
stream arrives ([inputs.md](inputs.md) section 1.6); which numbers B6 uses; that the page
offers "take back" for a message only (decision 111); the order in which the reasons of
`moot` are tried.

## 8. A message and a running turn

**The record, corrected** (decision 116). "An @ never interrupts a running turn" stood in
this design as the user's decision 33. The user never said it. It came from the manager's
proposal of 2026-11-30 ("an @ decides who is prompted") and was hardened by the design
rounds. The user, when it was held against this text: «那就打断啊 当时为什么有这个rule？»;
«以后设计整个这个规则都不要。现在按照(一) 只针对刚才那个窄缝。做».

**Now.** "Between turns" is the condition in which a message's attempt means something
(B5). It is kept because one message then has one turn of its own and its evidence is
clean. It is not a principle. The condition is the one stated in the `take`; nothing
checks it again at the write (section 7).

**The evidence of a message that joined a running turn** is the ordinary evidence
(section 5), and only a harness that echoes during the turn takes a joined message:
its echo, the harness's item with the action id, in the turn that was
already running, makes it `effect`, which says that the harness has the message.
**It does not say that the model's output came from reading it**: the model's step
under way when the message joined may not have seen it, and the sidecar cannot tell
that from the frames it reads. The sidecar's file holds the turn's first row, the
echo and every output row in order, so a joined message can always be read from it.

**Later, not built now: the condition goes** (decision 116). Messages may then be written
into a running turn, anyone's.

| Would change | How |
|---|---|
| A message's condition (B5) | The one cell of section 2. Which waiting message may go into a running turn is then a question of the order number (a line), not of a new mechanism |
| The adapter's call | How a harness is given input during a turn. Codex joins a `turn/start` to the running turn; Claude is N3's to state |
| "No other message is being attempted" | To be decided then: several messages could be in one turn |

Would not change: the base rules; the evidence of a message; the nine states and the transition table; the two
numbers; arrival and storage; the frames; a stop, a close and an answer.

## 9. A close when no sidecar lives

**This is B5, not an exception.** A close's object is the agent at a generation, and
two things can touch it: the living harness through its sidecar, and what a dead
generation left, which only the daemon can reach. So:

| The generation | What can touch it | What happens |
|---|---|---|
| Its sidecar is bound | The sidecar | Handed at a `take`, or in the unit that binds (row 7). The sidecar closes |
| Known dead | The daemon | The daemon makes the attempt, in the same two steps as any other (B4): it commits `handed` (row 18, no `ask`), then ends what the generation left (the marker sweep, [runtime.md](runtime.md) section 12.2), and on the sweep's `Swept` writes `effect` (row 18a). A daemon that dies between the two finds the close `handed` for a generation known dead and starts the sweep again: the pass reads every close `handed` to a dead generation from the rows and starts its sweep once, **under that close's action id** (`Done.sweep` carries it); under it the sweep is one attempt ([sidecar.md](sidecar.md) 6.0, B4): one never begun is carried out, one cut short is ended with the outcome written beside its mark ("interrupted", nothing sent), one done is answered from its record; its end acts only through the close its action id names, while that close is still handed to the generation |
| Not bound and not known dead (`lost`, or `starting` before the first `hello`) | Nothing yet | The close waits. Nothing is ended on a guess. A launch that never connects: its deadline makes the generation known dead |
| Already closed | Nothing needs to | `effect` at arrival (row 6c) |

In all four the close's row records its arrival (row 6); that is not part of the attempt.

The other three kinds have no such row because nothing but a living harness holds their
object: with the harness gone, a request and a turn are gone (`moot`), and a message
waits for the agent's next generation.

Speed: between the user's press and the sidecar acting lie one `more`, one `take` and one
commit, on one machine. That is an estimate; [perf.md](perf.md) measures it. If it fails,
the smallest change is "`more` carries the stop or the close", with `handed` still
committed first.

## 10. Who learns that it did not get through

B7: **whoever sent it is told, by one system message; a message the system wrote has no
sender.** It is one act for the user and for an agent (decisions 117 and 125).

"Did not get through" is an end `no_effect`, `unknown` or `moot`. `taken_back` is not:
the sender did that.

**The act** (row 24): the side that writes the end posts, in the same unit, one system
message whose recipient is the sender. It says which thing, and how it ended. It is an
ordinary message with `record_kind` `delivery_failed` and the failed thing as its record.

| The failed thing | The notice is posted in |
|---|---|
| A message | That message's place: its channel and thread |
| An answer | The place of the approval or question card it answers: that card's channel and thread |
| A stop, a close | The channel where that agent is: its intent's channel (the project's channel for a manager), in no thread. A stop or a close a teamlead sent of a worker: the same channel, which is the teamlead's own |

**One rule: the place of the act** (the user's decision 127). The notice is posted where the
sender did it: at the place of the message the act was made at (a message itself; an answer,
the card of its request), and for an act made at no message, where its agent is. The
delivery keeps that message (`at`) from when the thing is made, so no kind is a case of its
own.

**Whole or not at all.** The notice is part of the event that ends the delivery, so the
event is applied whole or not at all. Before anything is written the whole place is
resolved, the root of its thread included, and the routing to the sender. A read of a
record another stream writes has three answers, and its type keeps them apart, so no caller
can mix them: **here** (and then yes or no), **not here**, or **here and wrong**. What this
copy of the stream does not hold yet (its message, its root, the intent's row, the sender's
row: a copy during a whole content, [data.md](data.md) section 5.4) is **not yet**: the
event writes nothing, the caller's unit is rolled back and its position does not move, and
it is tried again when that stream changes. Not here is never read as no: whether an agent
may read a message is `not_visible` only from rows that are here, and a blind worker whose
task is not here is not yet, never an ordinary worker. Something that is here but wrong (a
message the system may not read, a sender and a channel the routing refuses, a task an
agent's row names as its blind review that is not blind), or a storage error, is a fault,
never not yet. Rows that are here and contradict each other are here and wrong too: a
message whose project is not its intent's, a task marked blind that is not a review. The same holds for what is handed: `owed` and a `take` give a request
whole, its content read, or say not yet; never a shorter list. An answer is made with its
card, which its kind requires.

What follows, with no further rule:

| | |
|---|---|
| The sender is an agent | The notice is a message to it like any other: level 1, with a delivery of its own |
| The sender is the user | The notice @s the user, so it is an unread message that @s the user: it is under "needs you" as any such message is, and leaves when read (`chat_read`, [chat.md](chat.md) section 3.3, unchanged). A message to the user has no delivery, so this notice cannot fail |
| "Needs you" | Has no kind of its own for this. A system message says "know it"; "needs you" says "do something" (decision 125). The failed thing shows its state where it is; nothing is deleted |
| The notice itself does not get through (its agent is closed) | Nobody is told: the system wrote it. So there is no loop, and a closed sender ends the matter |
| The system wrote the failed message | Nobody is told. The message shows its state |
| An `unknown` later becomes `effect` | Nothing more is posted. The state shows it |
| A teamlead's stop or close of a worker did not get through | The teamlead is told by the same message, besides the command's answer |

Decision 115 is replaced by 117 and 118; 118's and 124's "under needs you" is now this:
the unread notice.

## 11. Resending is not done

Decision 113 («先不做重发了»). It sets aside decision 71. No transition, no button, no
command, no word in a guide. Whoever wants it sent writes again; that is an ordinary new
message, a new delivery.

A delivery that goes back to `waiting` (row 14a) is not a resend: nothing was sent.
Resending would be a second attempt after one that may have reached the object, and B4
has none.

What is already built for it stays in the code and is not offered, as with the merge
queue (decision 74): chat's `resend`, its `resendable` check, the port's `resent`, and the
column `message.resend_of`, which nothing sets.

## 12. Earlier decisions, on this mechanism

None is reopened, except the one whose record decision 116 corrects.

| Decision | On this mechanism |
|---|---|
| 33: "an @ never interrupts a running turn" | **Not the user's decision** (116). What stands is a message's condition in B5 (section 8) |
| 83, 85: the sidecar subscribes; one dispatch, one queue, one consumer | Kept. What the subscription carries: `more`, `owed` (what was handed to this generation) and `ask` (one delivery). The sidecar's own queue is gone (B3: one place) |
| 86: a close while starting | Section 9 |
| 87: events first | B3: time passing is not evidence. The launch deadline and the forced end of a close stay |
| 89: quota; 90, 94: the restart message; 91, 92, 100: a question and a denied card | Section 7 |
| 93, 96, 97: what a close ends | Unchanged. It is how the close's evidence "the processes are gone" is reached. What is left alive is in `agent.close_outcome` and on the page |
| 88, 95: a sidecar that does not answer; the user's sweep | Unchanged. A sweep is not a delivery: it names processes and the machine's daemon carries it out |
| 98, 99: raw frames | Unchanged; the file is also the evidence |
| 101: the page's three columns | Unchanged. The page shows the five words, a waiting message's place and wait, and an agent's hold |
| 71: resend once | Set aside by decision 113 (section 11) |
| 115: a failed message whose sender cannot be told | Replaced by 117 and 118 (section 10) |
