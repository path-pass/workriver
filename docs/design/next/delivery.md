# next: delivery — everything sent to an agent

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
| A thing | **delivery**: one thing sent to one agent | One row of `delivery` ([data.md](data.md) section 6.1) |
| Its four kinds | **message**, **answer**, **stop**, **close** | `delivery.kind` |
| The agent program | **harness** | — |
| The supervisor | **sidecar** | — |
| The service | The **data service**: the one keeper of every delivery ([services.md](services.md) S1). The **machine service** is what touches things on an agent's machine and carries the sidecar's frames; it decides nothing | — |
| The situation | The **situation**: the condition of the objects, as the sidecar states it when it asks | The `take` frame |
| "There is something" | The notice **`more`** | A frame, no content |
| The supervisor asks | The sidecar **takes**: the frame **`take`** | — |
| The service gives one | The data service **hands**: the frame **`ask`**, sent after `handed` is committed | — |
| The echo | The **echo**: the harness repeats the id given with an input it took | Evidence (section 5) |
| The order number | **order number** | `order_no` |
| The arrival number | The **written number**: the order deliveries were written in | `delivery.no` |
| The run of the supervisor | A **start** of the agent, by its number: one sidecar per start. A start has no rules of its own: a sidecar that died is replaced by a new start that resumes the session, a waiting message belongs to the agent, and everything else tied to one sidecar ends with it | The number in `agent.generation`, and in what names an object |
| Taking back | **Take back**. It is the void of [inputs.md](inputs.md) section 1.5 | `void_at` on the thing's own row |

**"Receipt" is not a word for these four kinds.** A receipt is left for a gate answer and
a sweep only ([inputs.md](inputs.md) section 1.2).

## 2. The base rules

| # | Base rule | From |
|---|---|---|
| **B1** | **A delivery asks that one fact become true about one object.** The four kinds are four facts (the table below) | Decision 106: one mechanism for the four |
| **B2** | **Its state is what is known about that fact**: nothing tried; an attempt recorded; known true; tried and known not true; tried and not knowable; no longer possible, with nothing having reached the object; withdrawn before any attempt | Decision 103: explicit state management, from one message's life |
| **B3** | **The data service stores the state. It changes the state only on evidence about that delivery, and what is known only grows.** An end changes in one way only, from "not knowable" to "known true"; that it does not also change to "known not true" is a choice (the confirmed page), not a consequence | Decision 103. Facts: a harness cannot be asked what it took; time passing shows nothing |
| **B4** | **An attempt is recorded before it is made, and a delivery has at most one attempt that may have reached the object.** When its sidecar reports that the recorded attempt was not made, what is known is again "nothing tried", and why decides what follows: "not now" (another is in progress) waits for the next `take`; "this start cannot" (its harness is gone) waits for the agent's next start, and nothing is handed meanwhile because such a sidecar does not say `free`. Known gap, accepted (decision 123): a loss of power can lose the mark that says "about to act", and then one message that was written is written a second time | Decisions 119, 123. Facts: any process can die at any moment, and a harness does not deduplicate (measured for Codex: the same write twice ran two turns). Decision 104 (`handed` is stored first, then given) |
| **B5** | **An attempt is made by whatever can touch the object, and only when no other attempt of that kind on that object is in progress, which the data service knows from its own rows, and the object is in a condition where the attempt means something, which whoever can touch it states. The data service reads nothing else** | Decisions 102 («为什么要看agent空闲？？»), 104 (the sidecar asks). Facts: only the sidecar sees its harness; what a dead start left, only its machine service can reach; evidence must name the delivery (B3), and two attempts of one kind on one object can leave evidence that names neither |
| **B6** | **Among the attempts that are possible now, the order is one stored number, then the written number, smaller first.** The number comes from the kind and from who sent it; nobody sets it and it never changes | Decisions 104, 105 («不由谁定，写死了»), 108 («优先级的存储全部设计成数字») |
| **B7** | **Whoever sent it is told when its fact did not become true, by one system message; a message the system wrote has no sender** | Decisions 114, 117 («谁发的告诉谁啊»), 118, 125 (the user is told as an agent is) |

**B1, the four facts.**

| | Message | Answer | Stop | Close |
|---|---|---|---|---|
| The fact | The harness has this input: it said so, or its model produced output after it | This answer's exchange with the harness is complete (for a reply: its write to that open request is done), or the harness said the request is over. Nothing of what the harness did with it ([sidecar.md](sidecar.md) 5.5) | The interrupt of that running turn was written, or the turn has ended | The agent, at that start, is closed: nothing of it runs |
| The object, named as it is stored | The agent. Or a role: then the object is whoever holds the role; it is fixed when the role's holder is claimed for it (row 3), and is not fixed again if that holder goes before an attempt is recorded | A request: `(agent, start, request)` | A turn, by its number: `(agent, start, turn)` | The agent at a start |
| The object is gone when | The agent is closed, or a close of its present start is written. For a role: when the role is, that is, its intent is abandoned, done or gone | The request has ended or was answered, its start's sidecar is gone, or a close of the agent's present start is written | The turn has ended, its start's sidecar is gone, or a close of the agent's present start is written | The agent has left that start |
| What can touch it | The living harness, through its sidecar | The same | The same | The living harness through its sidecar; what a dead start left, its machine service |
| The condition in which an attempt means something, as whoever can touch the object states it (B5) | `free`, as the sidecar states it (below). Today that is "between turns": **a condition, not a principle** (decision 116, section 8) | The request is open | That turn is running **and something of it can be interrupted now**: `turn`, as the sidecar states it (below; decision 137) | Always |
| "No other attempt of that kind on that object is in progress" (B5), from the data service's own rows | No other message of that agent is `handed` | No other answer to that request is `handed` | No other stop of that turn is `handed` | No other close of that start is `handed` |
| Order number (B6) | 1000, 2000, 3000, 4000 | 300 | 200 | 100 |
| The evidence | Any of three, each enough: the harness's echo; the model's first output after the message; the end of the call that wrote it | The sidecar's `outcome`, answered | Either of two, each enough: the interrupt's write is done, or the turn has ended | The processes are gone |

**B2, the eight states.** They are the page's eight, each one thing known:

| What is known | The page | `delivery.state` | Kinds | The page's word for the user |
|---|---|---|---|---|
| Nothing tried; the object is not fixed (a role with no holder) | 待认领 | `unclaimed` | message | not delivered |
| Nothing tried; the object is fixed | 排队 | `waiting` | all | not delivered |
| An attempt is recorded, and it may have reached the object | 已递出 | `handed` | all | in progress |
| Known true | 起效 | `effect` | all | took effect |
| Tried, and known not true: refused outright | 未起效 | `no_effect` | message, answer, stop | did not take effect |
| Tried, and not knowable: watching ended, or what it left cannot be read | 无法确认 | `unknown` | message, answer, stop | cannot be confirmed |
| Withdrawn before any attempt | 已收回 | `taken_back` | message | taken back |
| No longer possible: the object is gone, and nothing reached it | 落空 | `moot` | all | not delivered, with why |

Two wait, one is in progress, five are ends. The five words of the page are unchanged.

**B5, how an attempt comes about.** The sidecar is what can touch a living harness, so it
states the condition, and the data service answers:

1. The data service tells the sidecar `more`. No content. It does so when something comes to
   wait for that agent, and when an attempt ends while another of that kind on that
   object waits.
2. The sidecar takes: `take`, with the situation.
3. The data service commits `handed` (B4), then hands **one** delivery in `ask`: among those
   whose condition the situation meets, the first by B6.
4. The sidecar makes the attempt: it writes the prompt, writes the answer, interrupts, or
   closes.
5. The harness reacts. The sidecar notes it in its file, then reports. The data
   service writes the state (B3).

The sidecar takes when it has bound, when the situation changes (its harness comes up, a
turn begins or ends, a request opens or settles, the quota comes back), when it receives
`more`, and after each `ask`. **What waits is in the database and nowhere else**
(B3): the sidecar holds nothing that waits, and its file holds evidence, not state.

The situation, as `take` states it ([sidecar.md](sidecar.md) section 3.3):

| Field | Means |
|---|---|
| `free` | A message can be written now. The sidecar's own judgement, whole: the harness is up, nothing is under way (no harness turn, no open request that holds, no prompt written and without its end), the quota is not known to be used up, no close was read ([sidecar.md](sidecar.md) section 4.4) |
| `turn?` | **The turn a stop can be carried out on now**, as the sidecar counts turns: the running turn, once the harness has named its own turn of it, so that the sidecar has something to interrupt. Absent between turns, and while the running turn holds nothing a stop can end: a message written that the harness has not answered yet, or requests alone. Like `free`, the sidecar's own judgement, whole ([sidecar.md](sidecar.md) section 4.5; decision 137). A turn that runs and cannot be stopped yet is still a turn: `free` is false |
| `open` | The ids of the requests that are open |

## 3. The states

Section 2 has what each state means. This table adds what is not known in each, and who
may change it (B3).

| State | Not known | Who may change it |
|---|---|---|
| `unclaimed` | Who will receive it, when | The data service, when the role has a holder |
| `waiting` | When its turn comes. **Nothing was given to any sidecar** | The data service |
| `handed` | Whether the attempt was made, whether the harness took it | The data service, on that sidecar's report or on its end. A message goes back to `waiting` only on its sidecar's report that no attempt was made (row 14a) |
| `effect` | Nothing | Nobody |
| `no_effect` | Nothing about the fact | Nobody |
| `unknown` | Whether the harness has it | Only later evidence of done, to `effect` (row 25) |
| `taken_back` | Nothing | Nobody |
| `moot` | Nothing | Nobody |

## 4. The transitions

One table for the four kinds. An arrow that is not in it does not exist. **Every row is a
base rule applied to a kind and an event; the column "By" names it.** The row numbers are
the page's; 6c, 14a and 18a are rows the review of this text showed to happen.

The data service writes every row: a thing and its delivery are written in one unit, so
nothing arrives apart from being written. The sidecar notes in its file and reports.
Kinds: M message, A answer, St stop, C close.

| # | From | Event | Kinds | Written, in this order | To | By |
|---|---|---|---|---|---|---|
| 1 | — | Written for an agent | all | The thing's row and its delivery row, in one unit: its order number (section 6) and its written number. **A close**: its row **is** the record that a close of that start was asked; there is no fence beside it. The agent is closed from then: every other waiting delivery of that agent goes by row 9, its object is gone (B1). **The user's close** of a teamlead or a manager also uses up the start requests made before it ([inputs.md](inputs.md) section 2.4). Nothing of the close is attempted: it is `waiting` | `waiting` | B1, B6 |
| 2 | — | Written for a role | M | The message row and its delivery row, with their numbers | `unclaimed` | B1: the object is not fixed |
| 3 | `unclaimed` | The role has a holder: in the writing unit, or later when one is there | M | The agent | `waiting` | B1: the object is fixed |
| 4 | `unclaimed` | The sender takes it back | M | `taken_back` | `taken_back` | B2: withdrawn before any attempt |
| 5 | `unclaimed` | Any death; any machine cut off | M | Nothing. It waits. (The role itself ending: row 9) | unchanged | B3: no evidence |
| 6a | — | Written when its object is gone or was never there | all | The row, `moot` and the reason (section 4.1) | `moot` | B2: no longer possible |
| 6c | —, `waiting` | A close of a start that is already closed: written so, or the start is known closed while it waits (the sidecar's `closed`, or another close of it takes effect) | C | `effect`, from the recorded outcome. Nothing is attempted | `effect` | B2, B3: known true, by the data service's own rows |
| 7 | `waiting` | A `take` from the bound sidecar of the agent's present start, and this is the first by B6 among those that have no other attempt of their kind on their object in progress and whose condition the situation meets | all | 1. `handed`. 2. Only after the commit, `ask` with the content. 3. The sidecar makes the attempt | `handed` | B4, B5, B6 |
| 8 | `waiting` | The sender takes it back | M | `taken_back`. The answer says what really happened | `taken_back` | B2 |
| 9 | `waiting`, `unclaimed` | Its object is gone (B1): its agent is closed, **one event however it came about** (a close of its present start was written, row 1; its sidecar's own `closed`; the sweep's end, row 18a): reason `agent_closed`; a stop's turn ended; an answer's request ended or was answered; the sidecar of its start is gone (an answer, a stop); a role's intent is abandoned, done or gone. Or a role's holder was closed or replaced before an attempt was recorded | M A St | **In the unit that records the object's end**: `moot` and the reason. A role's message whose holder went goes back instead, with its numbers kept: its object is not fixed again, and a new holder takes it at once | `moot` / `unclaimed` | B2; B1 for the role |
| 10 | `waiting` | The sidecar of the agent's start is gone, or the data service, the machine service or the machine dies; and the object is not gone: a message, a close | M C | Nothing. It keeps its numbers: **a waiting message belongs to the agent** and is handed to its next start. (An answer or a stop: its object went with the sidecar, row 9. A close is about the processes, which may outlive the sidecar: the start's `closed` (row 13, 6c) or, with its sidecar dead, row 18) | unchanged | B3: no evidence; B1: the object is not gone |
| 12 | `handed` | The same sidecar connects again | all | Nothing. `owed` gives it the same deliveries; it answers from its file and never acts twice | unchanged | B4 |
| 13 | `handed` | The sidecar reports the kind's evidence of done: the processes are gone (C: the start's `closed`); the request ended with the answer written (A) | A C | `effect`. The same unit settles what it affects (section 7); the start's `closed` settles nothing of its own, since it ends every close of the start itself | `effect` | B3 |
| 14 | `handed` | The sidecar reports that the harness refused it outright | M A St | `no_effect`, `refused` | `no_effect` | B2: tried, known not true |
| 14a | `handed` | The sidecar reports that it made no attempt, and the object is not gone: its harness was gone (a message); another attempt of its kind on its object was in progress there (`in_progress`, any kind); the answer does not fit its request, or the request is of a kind the sidecar does not know (`cannot_read`); or the turn held nothing to interrupt when the stop was read (`nothing_to_stop`) | all | **A request of a kind its sidecar does not know**: `moot` at once, `cannot_read`: that sidecar would not read it again. **A message**: `waiting`, with its numbers, so it is in its old place. It is handed again when a `take`'s situation fits: after `in_progress`, to the same sidecar when it is free; after a harness that is gone, to the agent's next start, since that sidecar never says `free` again. **A close** (`in_progress`): `waiting` too, with its numbers: nothing was tried (B4), and it is handed again at the next `take`, which it always fits. **An answer or a stop**: `moot` at once, with the sidecar's reason: it is owed to one request or one turn of that sidecar, and nothing would hand it again | `waiting`; `moot` | B4: no attempt that may have reached the object was made. A message is owed to the agent; an answer and a stop to what one sidecar holds |
| 15 | `handed` | The sidecar reports that, after it acted, the harness died or was closed and the evidence never came | M A St | `unknown` | `unknown` | B2: not knowable |
| 16 | `handed` | The sidecar reports that the object went before it acted (for a message: it read a close first; for a stop: the turn had ended before the interrupt was written) | M A St | `moot` and the reason (a message: `agent_closed`) | `moot` | B2: no longer possible, nothing reached it |
| 17 | `handed` | The sidecar it was handed to is gone: known dead, or replaced by a new start (its machine service restarted, [services.md](services.md) 5.3) | M A St | `unknown`. Nothing is judged from the rows a dead start wrote in the agent's file: not what became of a thing handed to it, not which processes it left. The file is the agent's: rows not yet sent are sent, and the next start goes on writing it. `harness.json` and `launch.json` are records of processes and are read as before. Whether the attempt was made is not known, and nothing is concluded | `unknown` | B2: not knowable. B3: no more evidence can come |
| 18 | `waiting`, `handed` | The sidecar of this close's start is dead: no sidecar can touch what it left | C | **The data service makes the attempt through that machine's service**: `handed`, committed first; then the order to end what the start left (section 9), under the close's own action id. A close already handed to that sidecar stays `handed`: **a close `handed` for a start whose sidecar is dead is the sweep in progress** | `handed` | B5: the machine service is what can touch it. B4 |
| 18a | `handed` | The sidecar is dead (handed by row 18, or to a sidecar that died), and what it left is ended: the machine service's report of the sweep, under the action id of this close | C | `effect`; what is left alive in `agent.close_outcome`, in the same unit. The agent is closed (row 9) | `effect` | B3 |
| 19 | `handed` | The data service dies, or the machine is cut off | all | Nothing. The sidecar goes on noting; it reports when the connection is back | unchanged | B3 |
| 20 | `handed` | The sender of a message asks to take it back | M | Nothing. The answer gives the real state: already handed | unchanged | B4: a recorded attempt cannot be unmade |
| 21 | `handed` | **Any evidence, whichever comes first.** A message: the sidecar's `outcome`, done, prompted, given at the harness's echo of it or at the end of the call that wrote it; or the model's first output after it (`used`). A stop: the sidecar's `outcome`, done, interrupted, given when the interrupt's write is done or when the turn has ended | M St | `effect`. A message's turn is the one the evidence names, and is kept; evidence that comes after moves nothing. A stop: the same unit settles what it affects (section 7). **Nothing is concluded about why the turn ended** | `effect` | B3 |
| 24 | rows 6a, 9, 14, 14a, 15, 16, 17 | A delivery **the user or an agent sent** ends `no_effect`, `unknown` or `moot` | all | **In the unit that writes the end**: one system message to whoever sent it (section 10) | unchanged | B7 |
| 25 | `unknown` | Evidence of done that names it is reported later by the sidecar it was handed to: `outcome`, done, prompted, or `used` (a message); `outcome`, done, answered (an answer); `outcome`, done, interrupted (a stop) | M A St | `effect` | `effect` | B3: what is known only grows |

A death at any moment leaves a true or a cautious state, by B4 and B3: before row 7 (or
18) commits nothing was attempted, so `waiting` is true; after it commits the row says
`handed`, and what ends it is the sidecar's own report (a lost report is repeated from
its file when it connects again) or the sidecar's end, which is `unknown` (row 17).

**Nothing returns by time or by a retry.** A message goes back to `waiting` only on its
sidecar's report that no attempt was made. What was handed to a sidecar that is gone
is `unknown` and is never given again by itself: its sender is told and may write again.

### 4.1 Why a delivery is `moot`

The reasons (rows 6a, 9, 14a, 16) are names for B2's "no longer possible", by what the
rows show: most say that the object is gone (section 2's table), `not_visible` that the
fact can never be true of an object that is there; where several apply, the first in
this order is stored.

| Reason | The object | The page says |
|---|---|---|
| `agent_closed` | A message, an answer, a stop: a close of the agent's present start is written, or it is closed. (A second close is not `moot`: row 6c) | "not delivered: the agent is closed" |
| `no_target` | No such agent, request or turn | "not delivered: it is not there" |
| `agent_restarted` | A stop, a close or an answer: the agent has left the start it names | "not delivered: the agent restarted since; look at it as it is now" |
| `turn_ended` | A stop: the turn is not running any more | "not delivered: that turn has ended" |
| `request_ended` | An answer: the request has ended | "not delivered: the request has ended" |
| `already_answered` | An answer: the request ended with another answer written to it | "not delivered: answered by another answer" |
| `cannot_read`, `in_progress`, `nothing_to_stop` | An answer or a stop its sidecar reported as not attempted, or a request of a kind its sidecar does not know (row 14a): the sidecar's own reason, kept | "not delivered: the answer does not fit the request" (a request of a kind the sidecar does not know: "not delivered: the agent's machine cannot read this request"); "not delivered: another is in progress"; "not delivered: nothing to stop" |
| `intent_abandoned` | A message: the intent is abandoned or done, or the team is stopped, so its agents are closed or being closed and its roles are gone. Also for a message still `unclaimed` | "not delivered: the intent is abandoned" |
| `not_visible` | A message: the recipient may not read that place (a blind worker @-ed outside its review's thread), so the fact can never be true. An agent's scope never changes | "not delivered: it sees only its review's thread" |

**A role has a holder** when the agent with that role (the project's manager; the
intent's teamlead) has no close written for its present start. A holder
that only crashed is still the holder.

Why a delivery is `no_effect` (section 5): `refused`, and nothing else.

### 4.2 Take back

**Only a waiting message can be taken back** (the user's decision of 2026-12-06). An
answer, a stop and a close cannot, once sent: a close is a fact written once. The
request sets `void_at` on the message's own row ([inputs.md](inputs.md) section
1.5) and, in the same unit, decides: rows 4 and 8, or row 20's "already handed".

## 5. Evidence

B3. Evidence is defined per kind and per harness, **and only evidence that names the
delivery counts**: the action id it carries, or, where the harness names none, being the
only attempt made on that exact object. Another turn's end, time passing, or "not seen"
is never evidence.

| Kind | About to act | Done | Refused outright | Its object went first |
|---|---|---|---|---|
| Message | The sidecar's mark before the first byte | **Any of three, whichever comes first** (the user: «现在的两步保留 条件改成or»; «按照之前的or原则»). **The echo**: the harness's own frame that names this message. **The model's first output after the message.** **The end of the call that wrote it**: the harness's reply to that write, which the call's own id ties to this message, whatever the reply says of the turn (a result of any kind; an error is the refusal). Not a turn's end that names no call | An error reply to the write | A close was read first |
| Answer | The mark | The sidecar's `outcome`, done, answered, whichever way it came to it (sidecar.md 5.5: the answer's exchange with the harness complete, which for a reply is its write done; or the harness's word that the request is over). It says nothing of what the harness did with the answer; that is the agent's output | The harness refused the answer | The request was withdrawn or ended before the write |
| Stop | The mark | **Either of two, whichever comes first**: the interrupt has been written to the harness (its write is done, as the thread that writes the harness's input says: sidecar.md 14.1.3), or the turn has ended. Nothing is concluded about whether the turn ended because of this stop | An error reply to the interrupt | The turn was not running |
| Close | The mark | The harness's processes are gone | — | — |

**One rule for every harness, and every written message has an end on every harness.**
Which of the three a harness gives is its adapter's to say:

| | Codex ([sidecar.md](sidecar.md) section 5.2) | Claude | An ACP agent (by its schema; none was run) |
|---|---|---|---|
| The echo | `item/started` or `item/completed` of a `userMessage` whose `clientId` is the action id | N3 states it | None |
| The model's first output | The first item of the model after the write, in its turn: a message, reasoning, a tool call. Which item kinds count is the adapter's list | N3 states it | A message, a thought or a tool call's start; not a replay of history and not a session's housekeeping (its mode, its commands, its usage) |
| The end of the call that wrote it | The reply to `turn/start` | None: its input is no call | The reply to `session/prompt`, with any stop reason |
| A refused prompt | An error reply to `turn/start` | N3 | An error reply to `session/prompt` |

**A message given while a turn runs waits for that turn's end on a harness that does
not take a message in the middle of a turn.** That is a fact of the protocol, not a
rule of this mechanism (ACP's base protocol does not say that a second prompt joins
the first): its adapter writes no prompt while one is outstanding, so a message read
then is "not written", `in_progress`, waits again (row 14a) and is handed at the
`take` that says the agent is free. That holds wherever a prompt is read with one
outstanding: the narrow window of decision 116, and a delivery given again in `owed`.

**No kind has a state between `handed` and its end.**

### 5.1 What the sidecar reports, and the state it gives

| The sidecar reports ([sidecar.md](sidecar.md) section 3.3) | The delivery | Row |
|---|---|---|
| **A message** | | |
| `outcome`, done, prompted in turn n (the echo, or the end of the call that wrote it) | `effect`, turn n | 21 |
| `used` for that action, naming the turn it is in | `effect`, in that turn, when the message is still `handed`; else nothing | 21 |
| `turn_ended` of turn n, however it ended | Nothing of a message: it names no call. One that had its evidence is `effect` already | — |
| `outcome`, not written: closed | `moot`, `agent_closed` | 16 |
| `outcome`, not written: harness gone | Back to `waiting`, for the agent's next start | 14a |
| **An answer** | | |
| `outcome`, done, answered | `effect` | 13 |
| `outcome`, not written: request ended; harness gone | `moot`, `request_ended` | 16 |
| `outcome`, not written: closed | `moot`, `agent_closed` | 16 |
| **A stop** | | |
| `outcome`, done, interrupted (the interrupt's write is done, or its turn has ended) | `effect` | 21 |
| `turn_ended`, however the turn ended | Nothing of a stop either: the sidecar gives the stop's own `outcome` | — |
| `outcome`, done, already ended (its turn was not running when it was read) | `moot`, the first reason of section 4.1 (`turn_ended`, or `agent_closed` when a close was written) | 16 |
| `outcome`, not written: closed | `moot`, `agent_closed` | 16 |
| `outcome`, not written: harness gone | `moot`, `turn_ended` | 16 |
| **A close** | | |
| `closed` | A fact of the start: every close of it that has not ended, waiting or handed, is `effect`, in one pass, with nothing propagated. Every other delivery in progress was reported before it. A close ends by this alone: its own `outcome` is no evidence of done. Then the sidecar of the start is gone, as below | 13, 6c |
| **The start** | | |
| `stopped`, `closed`, or the sidecar known dead or replaced: one entry | What is `handed` there and not a close is `unknown` (row 17). What waits of its answers and stops is `moot` (`request_ended`, `turn_ended`); the agent's messages wait for its next start; its closes are decided by `closed` or by section 9 | 17, 9, 10 |
| **Any kind** | | |
| `outcome`, refused | `no_effect`, `refused` | 14 |
| `outcome`, not written: in progress (another of its kind on its object); the answer does not fit its request, or a request of a kind the sidecar does not know (`cannot_read`); nothing to stop (a stop) | A message or a close (`in_progress` only): back to `waiting`. An answer or a stop, and a request of a kind the sidecar does not know: `moot`, with that reason | 14a |
| `outcome`, in doubt (not a close) | `unknown` | 15 |
| A report a kind cannot have (a close "harness gone") | Nothing: a row is its from, kind, evidence and to, and no row takes that evidence from that state | — |
| A later `outcome`, done, prompted, or a later `used`, for a message that is `unknown`; a later `outcome`, done, answered, for an answer that is `unknown`; a later `outcome`, done, interrupted, for a stop that is `unknown` | `effect` | 25 |

**A turn's end moves no delivery by itself.** The sidecar gives each delivery its own
`outcome`, and a stop's is given at the interrupt's write or at its turn's end,
whichever comes first.

### 5.2 A sidecar that is gone (row 17)

**Nothing is judged from the rows a dead start wrote in the agent's file: not what became
of a thing handed to it, not which processes it left. The file is the agent's: rows not
yet sent are sent, and the next start goes on writing it. `harness.json` and
`launch.json` are records of processes and are read as before** ([services.md](services.md)
U16). When a sidecar is known dead, or is replaced by a new start, in the unit that records it:

| What was tied to it | Ends |
|---|---|
| The one message, answer or stop `handed` to it | `unknown`, and its sender is told (row 24) |
| An answer or a stop that waits | `moot`: its request or its turn went with the sidecar (row 9) |
| A message that waits | Nothing: it belongs to the agent, and its next start is handed it (row 10) |
| A close of that start | Rows 18 and 18a |

Nothing of the old sidecar is waited for. Whether the agent is started is decided by the
rules that start agents ([permissions.md](permissions.md) X1, X10, X12), and a worker ended
by its machine service's restart by the unit that records the deaths
([services.md](services.md) 5.3).

## 6. The order

B6: **the smaller order number first; with equal order numbers, the smaller written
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
- The written number is taken from one counter in the writing unit. It is never a clock.

## 7. Consequences

Nothing here is a rule. Each line is what the base rules give for a case.

| The case | What follows | By |
|---|---|---|
| A turn is running when a message is written | It waits in the database. The situation says not free, so the message's condition is not met. When the turn ends the sidecar takes again | B5 |
| A higher level is written while lower ones wait | It is handed before them, and never before the message being attempted | B6, B5 |
| A lower level waits while higher ones keep coming | It waits. Starvation is not handled (decision 109); the page shows each waiting message's place and how long it has waited | B6 |
| Twenty messages wait | Twenty turns, one after another | B5: one message is attempted at a time |
| A message was handed and none of its evidence has come | No other message is handed (as soon as any comes it is `effect`, and the next may be). No time limit ends it (decision 87 says the same). The agent's line says "held at an unconfirmed message", for how long, and how many wait behind it. It ends by itself on every harness that answers the write's call or echoes; the user's close ends it too | B3: time is not evidence |
| A stop is given for a turn whose message the harness has not answered yet | The stop waits while the situation states no turn that can be stopped: its condition is not met, and it is not handed to be reported as done or as too late. When the adapter can address a stop the sidecar takes again, the stop is handed and the interrupt is written. The page shows how long the message has been unconfirmed; nothing is settled by that time (decision 87) | B5; decision 137 («sidecar接受停止 不应该是先扣下来 agent回复收到，sidercar执行停止吗») |
| A stop is given for a turn that holds only open requests | It waits, for the same reason: the harness has no turn to interrupt. When the requests settle the span ends and the stop is `moot`, `turn_ended` (row 9) | B5, B1 |
| The situation changed between the `take` and the `ask`; or a delivery committed `handed` reaches the sidecar only in a later `owed` | The sidecar makes the attempt it was given: it writes the message. Under Codex it joins the running turn. Where the adapter writes no prompt while one is outstanding (a harness that takes none in the middle of a turn, section 5), in the window and at an `owed` alike: "not written", `in_progress`, and it waits again (row 14a). Nothing else is said or built for this (decision 116, section 8) | B4: the attempt is recorded and is the only one |
| The same sidecar connects again | `owed` gives it what was handed to it and has not ended; it answers from its file and acts once. A repeated `take` gives nothing that was handed | B4 |
| The data service is down, or the agent's machine is cut off from it | Nothing is handed, a stop and a close included. Running turns go on and their evidence is in the sidecar's file, reported when the connection is back | B3, B4: only the data service records an attempt. The cost was accepted with decision 104 |
| The agent's machine is cut off | Its deliveries keep their state: `waiting` stays `waiting`, `handed` stays `handed`, and the page says since when the machine cannot be reached | B3 |
| The agent is not running (starting, crashed, lost) | What waits, waits: a message's object is the agent, not one start of it | B1 |
| The harness dies | A waiting answer or stop is `moot` (row 9): the request and the turn ended with it. A waiting message stays (row 10). What was handed gets its sidecar's report (row 15) | B1 |
| A role has no holder; its holder is closed while the message waits | `unclaimed`; back to `unclaimed`. The next holder gets it (decision 112) | B1: the object is not fixed |
| A message to an agent that is closed | `moot`, `agent_closed` | B2 |
| A stop of a turn that has ended; an answer to a request that has ended | `moot` | B2 |
| The user stops a turn | The message of that turn is `effect` already, by its echo or its output, and stays so. An answer to that turn's requests that waits, or was handed and not written, is `moot`; one whose outcome is recorded keeps it; one marked and still without outcome gets it as any other does (sidecar.md 5.5). What waits is not touched: the harness is between turns and the sidecar takes the next delivery. If the user stops and writes nothing, the agent goes on with what waits; if the user wrote, that message is level 1 and comes next (decision 110) | B2, B5, B6 |
| A close is written | From then the object of every other delivery of that agent is gone (B1); the close's row is that record (no fence). Every other waiting delivery of the agent is `moot` in that unit (a role's message: `unclaimed`), and later ones for that agent are `moot`. The close itself waits: nothing of it was attempted | B1, B2 |
| A close is carried out while things are in progress | The sidecar reports each before `closed`: a message that had its evidence is `effect` and stays; written with none, `unknown`; handed and not yet written, `moot`, `agent_closed`; an answer whose outcome is recorded keeps it; an answer marked and still without outcome, `unknown`; a stop whose interrupt was written is `effect` already; one marked whose write was not done, `unknown`; one not written, `moot` | B2 |
| A close is written while a stop waits | The close makes the stop `moot`, `agent_closed`: its turn is gone for it (B1). Only the close is handed | B1, B6 |
| A close of a start that is already closed | `effect` (row 6c): when written, or when the close before it takes effect | B2: known true |
| A second close while one is being attempted; a second answer to one request; a second stop of one turn | It waits: another attempt of its kind on its object is in progress. When the first takes effect, the second close is known true (`effect`, row 6c), and the second answer and the second stop are no longer possible (`moot`: `already_answered`, `turn_ended`). When the first ends otherwise and the object is still there, the data service sends `more` and the second is handed | B5, B2 |
| A close, and no sidecar lives | The data service has the machine service end what was left (section 9) | B5 |
| A close asked while the agent is starting (decision 86) | Nothing can touch the start yet, so it waits. When the sidecar binds it is handed in that unit, first in `owed`, and the sidecar starts no harness | B5, B6 |
| A message was handed, and its sidecar reports that it was never written | It waits again, in its old place (row 14a). Nobody is told: nothing failed. It can be taken back again (row 8) | B4, B2 |
| A message was written, and whether the harness took it is not known | `unknown`. It is never given again by itself; its sender learns of it and may write again | B4, B7 |
| An answer or a stop was handed, and its sidecar reports that it was never written | `moot`, with the reason: there is nothing to wait for | B1, B2 |
| The sidecar died, or its machine service restarted, with a delivery `handed` | `unknown`, and its sender is told. Nothing is judged from the rows a dead start wrote in the agent's file: not what became of a thing handed to it, not which processes it left. The file is the agent's: rows not yet sent are sent, and the next start goes on writing it. `harness.json` and `launch.json` are records of processes and are read as before. Nothing of the dead sidecar is waited for. Whether the agent is started is X1, X10, X12's ([permissions.md](permissions.md)), and a worker's after its machine service's restart is claimed in the unit that records the deaths ([services.md](services.md) 5.3); what waits is handed to its next start | B2 |
| An `unknown`, and the agent came back | It stays `unknown`: only the sidecar it was handed to can report evidence that names it | B3 |
| The quota is used up (decision 89) | The situation says not free; messages wait. When the harness says the account may be used again the sidecar takes. The message whose turn hit the limit was echoed, so it is `effect` | B5, B2 |
| A turn failed for an expired sign-in ([services.md](services.md) U26) | Nothing of the situation changes: the agent is idle as usual and its sidecar says free. A waiting message is handed and tried as usual; while the sign-in stays expired its turn fails, it is shown delivered and stays in the session's history, and the agent sees it at a later successful turn. The fact is the agent's `sign_in_expired_at` ([runtime.md](runtime.md) section 6) | B5, B3 |
| An agent is restarted and told so (decisions 90, 94) | The restart message is a system message of level 1 with the written number of the moment it is written. Level-1 messages that waited earlier are handed before it: the agent can act on one before it is told it was restarted | B6 |
| A question, a denied card and its 1 minute (decisions 91, 92, 100) | The click is an answer. At the limit the request ends and a waiting answer is `moot`, `request_ended`; one already written is not cut off | B1, B2 |
| A request the agent itself makes (an approval, a question) | Not a delivery: it goes from the agent to the user and keeps its own row (`approval`). The user's answer to it is a delivery | B1 |

### 7.1 What does not follow from the base rules

**Nothing in the transition table or in section 5.**

Not derived, and said so in the rule itself: B3's "an end changes to known true only" is
a choice. An `unknown` that later evidence shows did not take effect stays `unknown`.

Not derived either, and not rules of the mechanism: which numbers B6 uses; that only a
message can be taken back; the order in which the reasons of `moot` are tried.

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
(section 5), and only a harness that takes a message in the middle of a turn has one:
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

Would not change: the base rules; the evidence of a message; the eight states and the transition table; the two
numbers; storage; the frames; a stop, a close and an answer.

## 9. A close when no sidecar lives

**This is B5, not an exception.** A close's object is the agent at a start, and
two things can touch it: the living harness through its sidecar, and what a dead
sidecar left, which only that machine's service can reach. So:

| The start | What can touch it | What happens |
|---|---|---|
| Its sidecar is bound | The sidecar | Handed at a `take`, or in the unit that binds (row 7). The sidecar closes |
| Its sidecar is known dead | The machine service | The data service makes the attempt in the same two steps as any other (B4): it commits `handed` (row 18), then orders the machine service to end what the start left (the marker sweep, [runtime.md](runtime.md) section 12.2), **under that close's action id**. The order is owed while the close is `handed`, given again at every connection and acted on once per id ([services.md](services.md) 6.2): one never begun is carried out, one cut short is ended with the outcome written beside its mark ("interrupted", nothing sent), one done is answered from the machine's record. Its report writes `effect` (row 18a) |
| Not bound and not known dead (`lost`, or `starting` before the first `hello`) | Nothing yet | The close waits. Nothing is ended on a guess. A launch that never connects: its deadline makes the sidecar known dead |
| Already closed | Nothing needs to | `effect` when written (row 6c) |

The other three kinds have no such row because nothing but a living harness holds their
object: with the harness gone, a request and a turn are gone (`moot`), and a message
waits for the agent's next start.

Speed: between the user's press and the sidecar acting lie one `more`, one `take` and one
commit, and the way between the data service and the agent's machine. That is an estimate; [perf.md](perf.md) measures it. If it fails,
the smallest change is "`more` carries the stop or the close", with `handed` still
committed first.

## 10. Who learns that it did not get through

B7: **whoever sent it is told, by one system message; a message the system wrote has no
sender.** It is one act for the user and for an agent (decisions 117 and 125).

"Did not get through" is an end `no_effect`, `unknown` or `moot`. `taken_back` is not:
the sender did that.

**The act** (row 24): the unit that writes the end posts one system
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

**Whole or not at all.** The notice is part of the unit that ends the delivery: both are
written, or neither.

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

## 11. Earlier decisions, on this mechanism

None is reopened, except the one whose record decision 116 corrects.

| Decision | On this mechanism |
|---|---|
| 33: "an @ never interrupts a running turn" | **Not the user's decision** (116). What stands is a message's condition in B5 (section 8) |
| 83, 85: the sidecar subscribes; one dispatch, one queue, one consumer | Kept. What the subscription carries: `more`, `owed` (what was handed to this sidecar) and `ask` (one delivery). The sidecar's own queue is gone (B3: one place) |
| 86: a close while starting | Section 9 |
| 87: events first | B3: time passing is not evidence. The launch deadline and the forced end of a close stay |
| 89: quota; 90, 94: the restart message; 91, 92, 100: a question and a denied card | Section 7 |
| 93: what a close ends | Unchanged. It is how the close's evidence "the processes are gone" is reached. What is left alive is in `agent.close_outcome` and on the page |
| 96, 97: the second marker; the sessions a dead start recorded | Set aside by [services.md](services.md) U16: nothing is judged from the rows a dead start wrote in the agent's file: not what became of a thing handed to it, not which processes it left. The file is the agent's: rows not yet sent are sent, and the next start goes on writing it. `harness.json` and `launch.json` are records of processes and are read as before. Leftovers are found by workriver's marker, or by the `harness.json` record |
| 88, 95: a sidecar that does not answer; the user's sweep | Unchanged. A sweep is not a delivery: it names processes and the machine's service carries it out |
| 98, 99: raw frames | Unchanged; the file is also the evidence |
| 101: the page's three columns | Unchanged. The page shows the five words, a waiting message's place and wait, and an agent's hold |
| 71, 113: resending | None ([services.md](services.md) U10): whoever wants a thing sent again writes again, an ordinary new message |
| 115: a failed message whose sender cannot be told | Replaced by 117 and 118 (section 10) |
