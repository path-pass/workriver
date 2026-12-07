# next: what the new delivery.md changes elsewhere

[delivery.md](delivery.md) was written anew. Nothing below is applied yet: the other files
still describe the mechanism it replaces. This file is the list of what to change, the
earlier decisions of the user that the new text sets aside or changes (only the user can
change them), and what it does to the work in progress. It is removed when the last line
of it is applied. Until then a pointer in another file to a row or a section of
delivery.md by its number points into the text of before.

## 1. The counts

Counted from the two texts: the delivery.md of before, and the new one with the present
sidecar.md and data.md. A row of a table is a line that begins with `|`, without the
header.

| | Before | After | Counted from |
|---|---|---|---|
| Base rules | 7 (B1 to B7) | 8 (R1 to R8), and the rule of who is told | The rules tables |
| States of a delivery in the database | 8 | 6 | Before: section 2, B2. After: section 4 |
| States of the sidecar's record of one | 3 (`accepted`, `possibly_issued`, `done`) | 3 (to do, begun, ended) | sidecar.md 4.2; section 4 |
| Rows of the transition table | 25 | None: a row moves forward on a statement (R6) | Before: section 4 |
| Rows of "what the sidecar reports, and the state it gives" | 20 | None (R6: the statement is the state) | Before: section 5.1, without its 6 group lines |
| Reasons a delivery was not done | 12 codes | 5 codes | Before: section 4.1 and `refused`. After: section 4 |
| Frames of delivery, down | 3 (`owed`, `more`, `ask`) | 1 (`give`) | sidecar.md 3.4; section 6 |
| Frames of delivery, up | 3 (`take`, `outcome`, `used`) | 1 (`entry`) | sidecar.md 3.3; section 6 |
| All frames of the connection, up and down | 14 and 5 | 12 and 3 | The same two tables |
| Fields the sidecar states about its situation for the data service to choose by | 3 (`free`, `turn`, `open`) | 0 | sidecar.md 3.3, `take` |
| Places where a waiting thing is | 1 (the database) | 2 (the database, the agent's file), with one rule between them (R2) | — |
| Indexes of `delivery` | 4 | 2 (an agent's rows that are not ended; an agent's waiting messages in order, for the page) | data.md 6.1 |
| Rows of the table of cases | 34 | 27 | Before: section 7. After: section 8 |
| Things said to be not derived from the rules | 4 (section 7.1) | 3: the numbers of the order; that only a message can be taken back; who is told | — |
| Lines of delivery.md | 488 | 225 | `wc -l` |

**What rose, and what it buys.** One more place where a waiting thing is. It buys: no
round trip before a stop or a close acts; no fact of one process asked of another (the
hole of the quota schedule came from that); an agent that goes on with what it was given
while its machine is cut off; and the 25 rows, which existed to keep two processes agreed
on "who has it now".

## 2. Per file

### sidecar.md

| Section | Change |
|---|---|
| 1, 2.3 | "It holds no queue" and the first `take` go. After `hello` the sidecar reads the `give` |
| 3.2 | A request of a kind the sidecar does not know: `not_done`, `cannot_read`, stated as any entry. "A refused sidecar … sends no `take` and reads no `ask`" becomes "is given nothing" |
| 3.3 | `take`, `outcome`, `used` go; `entry` comes. `hello.quota` stays. `turn_ended` stays and still names no delivery. The spelling table of `how` goes with `outcome`; an entry's result and reason are spelled as delivery.md section 4 has them |
| 3.4 | `owed`, `more`, `ask` go; `give` comes. "A request is admitted … of this start" goes: an entry is the agent's. The request's outer part becomes the delivery's `{id, kind, what, order_no, no, void, begun}`; a stop, an answer and a close name their start inside `what` |
| 3.5 | Unchanged for notices and the output. "An outcome given again from the record … `again`" goes: an `entry` has no `seq`, is not checked against the position and does not move it. "The sidecar sends only rows of its own start" stays for the notices |
| 4.1 | The `action` table becomes the entries: key `id` alone, not `(id, generation)`; columns for the two numbers, `void`, the state, the result, the reason, the turn. A new format number; as before, no file is migrated. "An attempt and its record are of one sidecar … nothing is judged from the rows a dead start wrote" is replaced by delivery.md R7: the next start reads the entries. What it reads of a dead start is the entries only; the events, `harness.json` and `launch.json` are as before. The machine service's own `action` table is not touched |
| 4.2 | "The file holds evidence, not the state" is replaced by delivery.md section 4: the file is the truth about what was done. The five steps become: entry to do; begun, durable before the first byte; the write; the result with its evidence, in one transaction; the statement. The table "its record says / it answers" becomes R3 |
| 4.4 | Written again from delivery.md section 5: the sidecar holds its to-do entries and decides. The list "it sends `take` when" goes. The paragraph on a prompt written when not free (decision 116's window) goes: the one loop that judges "free" is the one that writes. Every "not written" outcome goes: `harness_gone` and `in_progress` for a message (it stays to do), `closed` (a to-do message stays to do across a close), `nothing_to_stop` (a stop stays to do until it can be done or its turn ends). The table of a stop that is read becomes delivery.md section 5's column. "In doubt" is `unknown`, and nothing comes after it |
| 4.5 | "A stop is handed only when it can be carried out" becomes "is begun only when": `take.turn` goes, the fact behind it stays. The rest (spans, states, a request that holds nothing, the time limit) is unchanged |
| 5.2, 5.3, 5.5 | The mapping keeps its evidence. Where they say `outcome`, `used`, "handed", "row 14a", "row 25": the entry's result. 5.5's table of an answer loses its "not written" rows but `request_ended` and `cannot_read` |
| 6.1 | A close settles what was tied to the harness process (delivery.md section 5) and leaves to-do messages. It no longer reports "not written: closed" for them |
| 8.2 | "Its `take` carries `free: false`" becomes "it is not free". The table of when the quota is read loses the row "when `more` arrives" and the condition "only while something waits": at the harness's time, when the harness says its limits changed, every 30 minutes while no time is known. `Adapter::waits` goes. The sentence "an agent that waits with nothing to deliver and no time known is not read at all" goes: such an agent now leaves the state by itself, as decision 89 says |
| 9 | "What was handed … is `unknown`" at a death becomes: the next start states it. The rest is unchanged |
| 10, 10.2 | The seam loses `waits`. Nothing else of the adapter's interface changes: write a prompt, interrupt, write an answer, close, the facts |
| 12, 13, 15 | Section 15 (what changed after decisions 102 to 115) describes the mechanism that goes, and goes with it. 15.5's "the sidecar does not order" is reversed |
| 14 | The acceptance cases that name `take`, `owed`, `ask`, `more`, `again` are written again from delivery.md sections 7 and 8 when the slice is planned |

### services.md

| Section | Change |
|---|---|
| U3, S5, 6.3 | "Nothing takes effect locally" stays for an agent's commands. For deliveries: what the file already has goes on while the machine is cut off, and its results are stated when it is back. 6.3's row "a delivery's state" says so; "a waiting message can still be taken back" becomes "a take-back does not arrive until the machine is back" |
| U15 | The connection and how it is made stay. Four of its frames go and two come (section 1). The user's «现在的方式先不改» was said of this connection; his sketch of 2026-12-07 changes what travels on it |
| U16, section 2 ("what U15 and U16 remove") | "Nothing is judged from the rows a dead start wrote … not what became of a thing handed to it" changes: the next start reads the entries of its agent's file and states what a dead start left. What stays of U16: the data service and the machine service read nothing of that file for a delivery; which processes a dead start left is still found by the marker alone; "generation" has no rules of its own. The two sentences become: a sidecar that died is replaced by a new start, and an old one that appears is refused; an entry belongs to the agent |
| S2 | Stays, and is now exact for deliveries too: the machine service passes a `give` on or drops it |
| S4 | Stays. It is delivery.md R2 said of the machine service; a sidecar is now given work the same way, "less one step: it does not ask" |
| 4.1 | In the list of what goes up the WebSocket, `take` goes |
| 5.3 | "What was `handed` to the sidecar ends `unknown`" in the unit that records a death goes: that unit writes nothing of a delivery. "Sidecars connect again and are given `owed`" becomes `give` |
| 6.1 | Replaced by a pointer to delivery.md |
| 6.2 | The order "end what a dead start left" is owed from a close that is not ended whose start's sidecar is known dead (not "a close `handed`") |
| 6.5 | A removed machine: its agents are closed; nothing is written of their deliveries, which stay as they are with the agent's state beside them. A role's agent started on another machine gets them by delivery.md section 8's line for a lost file |
| 9 | "A delivery `handed` at that moment ends `unknown`" becomes "an entry begun and without evidence ends `unknown` when the next start opens the file" |

### runtime.md

| Section | Change |
|---|---|
| 2, 3 | The protocol's direction and what a sidecar owns: it owns its entries; the frames of section 1 |
| 6 | Quota: as sidecar.md 8.2 |
| 7 | Recovery: unchanged but for "what was handed is `unknown` already" (X10) |
| 12.1 | Items 1 to 3 are written again: the data service gives after the commit and at every `hello`, and applies statements; the sidecar decides. Item 4 (one dispatch, one queue, one consumer) stays: the dispatch sends `give`, the consumer applies `entry` |
| 12.3 | Rows S5 (`take`, `outcome`, `used`) become one row: `entry`, forward only. S1 publishes `give`. S7 no longer ends the close deliveries: the close's own `entry` does |
| 12.4 | "One function records every death": it writes nothing of a delivery. A close of a start whose sidecar is known dead is carried out by the machine service, as now. A role's holder replaced is a close and a start that does not resume |
| 12.5 | "When a prompt may be written" is the sidecar's `free`; the data service has no part in it |
| 12.6, 12.7 | Where they name `handed`, `owed`, the return to `waiting` |
| 12.8 | The seam `agents` sees: `take` and `ask` go from it; the stand-in's tests are written again from delivery.md sections 7 and 8 |

### data.md

| Section | Change |
|---|---|
| 6.1 `delivery` | `state`: six values. `reason`: the five codes. `agent_id` is never empty, and `recipient`, `project_id`, `intent_id` are no longer needed to find a role's unclaimed messages. `begun_at` beside the state (the page's "in progress for"). The indexes: section 1. The sentence "by the rows of delivery.md section 4 and no other way" becomes "by the sidecar's statements, forward only" |
| 6.1 `agent` | A role's agent is one row for the role's life: its row is made before anything can be written to the role, and replacing its holder is a new start that does not resume, with `harness`, `model` and `session` set at that start. "A close … is handed when that start binds" becomes "is given" |
| 6.1 `agent_position` | Unchanged |
| 6.3 | "An agent's file, its events and its action record" names the entries |

### chat.md

| Section | Change |
|---|---|
| 2, 3.2 | A message's delivery is given to the recipient's sidecar when it is written; the sidecar writes it when the agent is free. A role's recipient is resolved to the role's agent when the message is written, always. The table of what the page shows takes delivery.md section 9: no "nobody holds the role", no "in progress" from `handed` |
| 3 | "Handing, per agent" is decided in the sidecar by the same two numbers |
| 4 | The interface loses what serves `unclaimed` and the claim of a role's messages |
| 7 | The notice of a failure: unchanged, for `not_done` and `unknown` |

### inputs.md

| Section | Change |
|---|---|
| 1.2 | The five words stay. Their column of delivery states takes the six |
| 1.3, 1.4 | "What is done, and by whom", "after a failure": from delivery.md sections 5 and 8 |
| 1.5 | A take-back sets `void_at` and the message is given again. The unit that sets it decides nothing; the entry's statement says which it was. The page shows "take-back asked" until then |
| 1.6 | Stays: writing waits for no agent and no machine |
| 2.3, 2.4 | An answer, a stop, a close: from delivery.md section 7. A stop's `moot` from `ended_turn` goes; the sidecar says `turn_ended` |
| 4 | The case table is delivery.md section 8; the cells that name `handed`, `owed`, `unclaimed`, row numbers are written again or become a pointer |

### page.md

| Section | Change |
|---|---|
| 5.3 | An agent's line: "held at an unconfirmed message" reads the `begun` row's time. A not-ended delivery of an agent that is not running shows the agent's state |
| 7.1, 7.2 | "Take back" while `waiting`; "take-back asked" until the row ends. Nothing new under "needs you" |
| 9 | The table of words: delivery.md section 4. The table of reasons: five codes; `agent_closed`, `no_target`, `agent_restarted`, `already_answered`, `intent_abandoned`, `in_progress`, `nothing_to_stop` go |
| 14.1, 21.2 to 21.4 | Where a read or a slice names the eight states |

### permissions.md

| Section | Change |
|---|---|
| 3, W25 | Take back: sets `void_at`; no decision in the unit |
| 7.1 | S1 publishes `give`. S5 and S5a become one row: `entry`, which moves a delivery of its agent forward. S7 no longer ends the closes. "A sidecar's notice can move only a delivery handed to its own start" becomes "a delivery of its own agent" |
| 7.3 | X6: `give`, after the commit and at each `hello`. X7: applies an `entry`; its part for a sidecar that is gone goes. X8 (hand one delivery) goes. X10: no "what was handed is `unknown` already" |
| 8 | The test cases that name the rows |

### code.md

| Section | Change |
|---|---|
| 2 | The reactions that hand (X8) and that settle a dead start's deliveries go |
| 4.3 | The module `delivery`: the table by combination goes; what is left is writing a row, giving, applying a statement, telling the sender |

### README.md

| Section | Change |
|---|---|
| 2 | Glossary: `handed`, `take`, `more`, `unclaimed`, the situation go; entry, `give`, to do, begun come |
| 3.3 | One-way doors 15 (eight values, one transition table), 16 (the sidecar takes, `handed` is committed first), 33 (`no_effect`, `moot`, `unknown` and its promotion), 40 (what waits is in the database and nowhere else) are written again from delivery.md R1 to R7. 18 loses "a close is a fence from when it is written". 19 loses "or when the role gets a holder". 39 stays, with "compared in the sidecar" |
| 3.4 | The rows of the decisions in section 3 below |
| 9.1 | The acceptance items of delivery (the transition rows, `take` and `ask`, `unclaimed`, the crash points, take back) are written again from delivery.md sections 7 and 8 |

## 3. Earlier decisions of the user that this sets aside or changes

Only the user can change these. Each line has his earlier words or the record of them,
what the new text does, and his words of 2026-12-07 it rests on, where there are any.

| Decision | It said | Now | Rests on |
|---|---|---|---|
| 104 | «一条一条…»: what waits is in the database only; the sidecar asks for the next; the data service stores `handed` first and then gives it | **Set aside.** Deliveries are given when written; the sidecar holds its to-do entries. One message at a time stays, as the sidecar's "free" | «感觉还是删掉的sidecar自己的缓存导致有问题»; of `more` and the asking: «留是因为你一直绕在现在的设计里» |
| 105 | «…就是sidecar要消息 主进程按优先度，时间排序投递» | **Changed in who compares.** The four levels and the order are kept; the sidecar compares, not the data service | «文件里的event本身有优先级，这个优先级的判断逻辑只保留在sidecar这里» |
| 83, 84 | The queue is the sidecar's; it subscribes | **Restored** | The sketch |
| 112 | A role's message goes back to `unclaimed` and the next holder gets it; a message to a named agent that is closed ends "not delivered: the agent is closed" | **Changed.** The next holder gets it because it is the same agent. A message to a closed agent does not end: it stays to do, and the agent's state is beside it | «换人 还是同一个id，只不过是不resume的代不行吗？»; «UI上显示Agent已经死了，但是有没结束的记录不就行了？» |
| 116 | In the narrow window between asking and giving, the sidecar writes the message into the running turn | **No longer arises**: there is no window. Its "later" (messages into a running turn) is untouched and would be one condition of the sidecar | — |
| 119, 126 | A delivery whose attempt provably was not made goes back to `waiting`; the returns are not bounded | **No longer arises**: an entry not begun is still to do |  — |
| 2026-12-06, «可以» (an answer or a stop reported as not attempted ends `moot` at once) | — | **No longer arises**: the sidecar holds it until it can be done or cannot | — |
| 2026-12-06, on a dead sidecar; services.md U16 | The read of a dead sidecar's file is removed; the one message being handed at the death ends `unknown` and its sender is told | **Changed.** The data service still reads nothing. The next start of the agent reads the entries of its own file and says what was begun; that is when the sender is told. With no next start the row stays "in progress" beside a dead agent | «文件名是id … 这样永远知道这个sidecar的所有代都是看一个文件？» |
| 2026-12-06, 111 (take back) | Only a waiting message; the same unit answers "taken back" or "already handed" | **Changed in when the answer comes**: from the sidecar's statement, not in the unit | «撤回就是一个新消息 … 把之前的event ID设置成无效» |
| U3 / services.md S5 | A machine that is cut off: nothing new arrives; nothing takes effect locally | **Changed for deliveries already given**: they go on | The sketch: the sidecar works from its own queue |
| U15 | «现在的方式先不改» (how a sidecar and its machine service talk) | **The frames change**; the connection does not | The sketch |
| 89 | An agent leaves `waiting_quota` by itself | **Kept, and now true in one more case**: an agent with nothing waiting and no time known is read every 30 minutes too | — |

**Kept as they are**: 86 (a close while starting), 87 (events first), 90 and 94 (the
restart message), 100 (the denied card's minute), 106 (one mechanism for the four kinds),
108 (the order as one stored number), 109 (starvation), 110 (after a stop), 113 (no
resending), 114, 117, 125 and 127 (who is told, and where), 123 (the loss of power), 137
(a stop waits until it can be carried out: now in the sidecar, as he first said it), 149
(the hint at 30 s), the either-evidence rule for a message and for a stop, the take-back
of a message only, U26 (an expired sign-in).

## 4. The work in progress

### services.md 11.3

| Piece | Effect |
|---|---|
| 4 (b) notices say the kind only; (c) the page machine goes | None. Neither touches a delivery's states or the frames |
| 4 (d) the store without streams | Goes on as planned. It writes a message's delivery row in the unit of its post, which the new text keeps. What it need not carry over with care: the code of rows that go (the claim of a role, the return to `waiting`) |
| 4 (e) what one unit allows | Its take-back part ("decided in its unit") and its role part ("a role's claim in the unit that names its holder") are replaced by this design. The rest stays: one message at a `pos`, "not here yet" gone |
| 4 (f) a death and the `unknown` of what was handed in one unit | Replaced: a death writes nothing of a delivery. What is left of (f) is deleting the walk |
| **The new piece** | After (d), in place of (e)'s two parts and (f), and before step 5: the delivery module at the data service (write, give, apply a statement, tell the sender), the sidecar's entries and its deciding, the frames. Step 5 puts these frames under `/api/v1/`, after which their shape is hard to change, so it comes first |
| 4 (g) all SQL into the store package | Unchanged. The entries' SQL stays in the sidecar's package (U6) |
| 5 to 9 | Step 5 carries two frames of delivery, not six. Nothing else changes |

Already merged and touched by the new piece: step 3's delivery module with its table by
combination and that table's tests, and the consumer's handling of `take`, `outcome`,
`used` and of a dead start's deliveries. Most of the table and its tests go; the rest is
written again and is smaller. Not measured line by line.

### The Codex adapter (branch `feat/n2-4-adapter`)

- The adapter's interface is what the new design uses unchanged: write a prompt,
  interrupt, write an answer, close, and the facts it gives (the echo, the first output,
  the call's end, a turn named, a request opened and settled, the quota).
- **Its open review point goes away**: the rule "read the quota every 30 minutes while
  something waits" needed a fact of the database (`more`, the core's `waiting`). The
  schedule no longer has that input (sidecar.md 8.2 above): in `quota.rs` the `waiting`
  argument and `Adapter::waits` go.
- The branch can be merged on the present core with that one change, before the new piece.
  The core under it (`core/mod.rs`: the action record, `take`, the outcomes) is what the
  new piece rewrites; the adapter is not.
