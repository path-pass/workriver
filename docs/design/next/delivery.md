# next: delivery — everything sent to an agent

How a thing sent to an agent (a message, an answer to an approval or a question, a stop, a
close, a take-back) gets to it, and how its sender learns what became of it. The main
document is [README.md](README.md). This file starts from the needs and the facts; a
mechanism is here only where a need is named for it. The user's decisions it rests on are
170 to 186 in [README.md](README.md) section 3.4, with his words.

## 1. The needs

| # | Need |
|---|---|
| **N1** | A thing sent to an agent arrives. It is not lost |
| **N2** | It is never done twice. The admitted exceptions, each the user's: a loss of power between a write and its record (decision 123); a lost file (175); a manager's machine changed and changed back (184); and R5's own, a message the harness said it did not run |
| **N3** | A message is not pushed into a running turn, but the one its agent asked for (section 5). The sentence after a compaction is put into one too, and is no message ([sidecar.md](sidecar.md) 5.4). Today's condition, not a principle of the user's (decision 116): lifting it later is one condition of "free" |
| **N4** | Its sender sees what became of it |
| **N5** | A stop, a close and an answer act while the agent is busy |

## 2. The facts

| # | Fact |
|---|---|
| **F1** | Each agent has one sidecar, a process of its own beside its harness (the user: so that an agent can later run in its own container). **Only the sidecar can touch the harness, and only it knows whether the harness can take a message now** |
| **F2** | A dead sidecar is a dead harness. What a harness started in sessions of its own can outlive both, and only the machine service can reach that |
| **F3** | One database, behind the data service. The chain is data service, machine service, sidecar. The machine service passes frames on, keeps no record of the product and decides nothing ([services.md](services.md) S2). The sidecar never connects to the data service |
| **F4** | Any process can die at any moment and any connection can break at any moment |
| **F5** | A harness does not deduplicate (measured for Codex: the same prompt written twice ran two turns) and cannot be asked what it took |
| **F6** | An agent has one file on its machine, named by the agent's id and locked by the one sidecar that runs. Every start of the agent opens that same file (the user: «文件名是id … 这样永远知道这个sidecar的所有代都是看一个文件») |
| **F7** | A sender is somewhere else: the user at the page, another agent on any machine. It can read only the database |

## 3. The rules

Eight rules. Each names the needs and facts that force it; sections 4 to 9 follow from
them and add none.

| # | Rule | Forced by |
|---|---|---|
| **R1** | **Two lists.** The database has one row per delivery from the moment it is written: not ended, or ended with its result. The agent's file has one entry per delivery its sidecar has received: to do, begun, or ended with its result | N4 and F7: the sender reads the database. N2 and F1: only a record beside the harness can say what was done to it |
| **R2** | **The data service sees to it that the file holds every delivery of its agent that is not ended.** It sends a delivery when it is written, if the agent's sidecar is connected, and it sends all of them at every `hello`. During the pause of [machines.md](machines.md) 7.3 these deliveries wait until it ends. It keeps no record of what it sent | N1, F4. Sending again is the whole repair for every loss on the way down |
| **R3** | **The sidecar knows a delivery by its id.** One it has no entry for becomes an entry, but one of a kind this build does not know makes none: it is stated ended `not_done`, `cannot_read`, each time it is given. One it has keeps its entry; from a repeat it takes only `void`. Either way it states the entry as it now is | N2: sending twice does nothing twice |
| **R4** | **Only the sidecar decides when, and which first.** An entry is carried out when the condition of its kind holds (section 5). Among those whose condition holds: the smaller order number first, then the smaller written number. Both numbers are the delivery's own, given when it is written. **Nothing else decides by them.** The data service sorts by the same two numbers in one read, an agent's deliveries that are not ended (`ORDER BY order_no, no`): it is the order of what a `give` lists and the place the page shows beside a waiting message (section 9). That read chooses nothing: no delivery is given, held back or begun because of its place in it | N3, N5, F1. The user: «这个优先级的判断逻辑只保留在sidecar这里» |
| **R5** | **"Begun" is durable in the file before the first byte goes to the harness, and a begun entry is begun again only when the harness itself said that it did not run it.** When the harness process it was written to is gone and its evidence did not come, it ends `unknown` | N2, F4, F5. Where "not lost" and "not twice" cannot both be kept, "not twice" is kept and the sender is told |
| **R6** | **The sidecar states its entries, and the data service records what is stated and judges nothing itself.** A row that is not ended takes what is stated; an ended row never changes. Every id stated came from a `give` of the data service. **Two cases are told apart**, by what the reader takes from the id's text: one of the three prefixes (`prompt:`, `order:`, `close:`) and, after it, a delivery's id (for `prompt:`, the text up to the first `/`). A text with no such prefix, or whose id does not parse, names no delivery at all: a fault of the build, which ends the connection, and the frame is not applied. Nothing more of the text is checked: what follows the `/` of a `prompt:` id (the recipient's word the writer puts there) is not read, and may be anything or missing. When the update finds nothing, the same unit reads that id. Another agent's row or an ended row stays as it is. A missing row is evidence of older data ([machines.md](machines.md) 7.3). The connection stays in all three cases. A lost statement is made again when R2 gives that delivery again. A copy that lacks the delivery cannot ask for it. **Nothing compares the two lists and nothing repairs one from the other**: the database only lags behind the file (decision 179), because one process writes the file at a time (F6), its statements arrive in order on one connection, and after a new connection every delivery that is not ended is given and stated again. **Three things write a delivery's state, and nothing else does.** (1) What its agent's sidecar states of the entry. (2) The unit that writes a message for a recipient that may not read its place writes the row already ended, `not_done`, `not_visible`: it never had an entry. (3) R8: the unit that accounts for a start ends every close of it that is not ended `effect`, whether the start was accounted for by its living sidecar's `closed` or by the machine service's report of a dead one, and with no `entry` for each such close; a close written of a start that is over is ended `effect` by the unit that writes it (section 4, R8) | N4, N1 |
| **R7** | **An entry belongs to the agent, not to one start of it.** A new start goes on with the to-do entries, and R5 holds for the begun ones. What names a turn or a request of a start that is over cannot be done any more | N1, N2, F6 |
| **R8** | **A close is carried out by whatever can touch the start: its sidecar, and once that is dead, the machine service**, whose report that it ended what that start left is what the data service records the close `effect` from. The unit that accounts for a start ends every close of it that is not ended `effect`, and a close written of a start that is over is ended `effect` by the unit that writes it: no close waits on a start that is over. Such a close takes no start request up, the user's neither: only a close of the present start does ([runtime.md](runtime.md) 12.4) | N5, F2. It is the one kind whose object outlives the sidecar |

And one rule that is the user's decision, not a consequence: **whoever sent a delivery that
ended `not_done` or `unknown` is told by one system message**, except for a stop whose
turn had already ended (section 9).

## 4. The two lists

**A delivery** is one thing sent to one agent. It always names an agent by its id. A role
(a project's manager, an intent's teamlead) is one agent for its whole life: replacing who
holds it is a new start of that agent that does not resume the session (the user: «换人
还是同一个id，只不过是不resume的代不行吗？»). The manager's row is made with its project and
the teamlead's with its intent (decision 176), so a message can be written to a role that
was never started: it waits.

| The database's row | Means | The page's word |
|---|---|---|
| `waiting` | Written; or stated to do | not delivered |
| `begun` | The sidecar stated that it began it | in progress |
| `effect` | Ended: what it asked is so | took effect |
| `not_done` and a reason | Ended: it was not done and will not be | not delivered: the reason; for `refused` and `no_output`, did not take effect |
| `unknown` | Ended: begun, and whether the harness took it cannot be known | cannot be confirmed |
| `taken_back` | Ended: its sender took it back before it was begun | taken back |

**Six states, seven words.** A state has one word but `not_done`, which has two by its
reason: "did not take effect" for `refused` and `no_output` (the harness had it and nothing
came of it), "not delivered" with the reason for every other (it never reached the harness).
The words, their look and what stands beside each are [page.md](page.md) section 9;
[inputs.md](inputs.md) 1.2 has the same seven beside a receipt's.

| The file's entry | Means |
|---|---|
| to do | Received, nothing written to the harness |
| begun | About to be written, or written and its evidence awaited |
| ended, with one of the four results above | Set once, never changed. Its content is cleared: the id and the result stay (decision 178) |

- **The file is the truth about what was done; the database is what the sender sees of
  it.** The two differ only while a statement is on its way or the machine is cut off.
- **Whether a waiting delivery has reached the file is recorded nowhere.** Both mean "its
  turn has not come", and nothing needs to tell them apart.
- **An ended entry keeps its id and its result and loses its content** (decision 178): the
  two are what answers a delivery that is sent again; a message's text is in the output's
  rows already.
- **The reasons of `not_done`**: `refused` (the harness answered the write with an error that is not "cannot be used now", section 5), `no_output` (a message's turn
  ended and the model had given no output),
  `turn_ended` (a stop), `request_ended` (an answer), `cannot_read` (this sidecar cannot
  carry it out as written: a kind it does not know, an answer its adapter cannot address
  to the harness's request; whether an answer fits the request's recorded form is checked
  when it is written, [inputs.md](inputs.md) 2.3), and `not_visible`, which only the
  writer gives (below).
- **Whoever writes a delivery may write it already ended.** Chat does so for a recipient
  that may not read the message's place (a blind worker @-ed outside its review's thread):
  `not_done`, `not_visible`. Nothing else is written ended.

## 5. What the sidecar does with an entry

| | Message | Answer | Stop | Close |
|---|---|---|---|---|
| Asks that | The harness has this input | This answer is given to that request | That turn is interrupted | That start is closed: nothing of it runs |
| Names | The agent | A start and a request of it | A start and a turn of it | A start |
| Order number | 1000 the user and the system, 2000 a manager, 3000 a teamlead, 4000 a worker | 300 | 200 | 100 |
| Begun when | The agent is **free**; one the agent asked for, in its running turn too (below) | The request is open | The turn runs and the harness has named it, so that there is something to interrupt | At once |
| Evidence: `effect` | The model's first output after it (decision 180); of one put into a running turn, the first after the harness's echo of it ([sidecar.md](sidecar.md) 5.3). Not the harness's echo of it, not the return of the call that wrote it, not the end of its turn | The answer's exchange with the harness is complete, or the harness said the request is over. Nothing of what the harness did with it | Once begun, the first of two: the interrupt's write is done, or the turn has ended. A turn has one interrupt: a stop of a turn whose interrupt is under way joins it (begun, no second write) and ends with it, by the same evidence; once that evidence came, a stop of the turn is `effect` at once. Nothing is concluded about why the turn ended | The harness and what a close ends are gone ([sidecar.md](sidecar.md) 6.1) |
| Cannot be done: `not_done` | `refused`: the harness answered the write with an error. `no_output`: the turn it started ended and the model had given no output. Neither when the error is "cannot be used now": then it is to do again (below) | `request_ended`: the request is not open (it ended, was answered, or is of a start that is over). `refused`: the harness answered the write with an error. `cannot_read`: the adapter cannot address the answer to the harness's request | The turn is not running: it ended before the stop was begun, or is of a start that is over | Never. A close of a start that is over is `effect`: what it asks is so |

- **Free** is the sidecar's own judgement, whole: the harness is up, and the data service has
  said that it recorded this start ([sidecar.md](sidecar.md) 3.4, `recorded`); no turn runs; no
  request the harness waits on is open; no message is begun and without its result; the
  harness is not known to be unusable now (below); no close is begun. This is N3, and "one message at a
  time" is part of it, not a rule beside it.
- **A message the agent asked for goes into its running turn** (the user, 2026-12-29): the
  user's answer to a question the agent asked and did not wait for ([chat.md](chat.md)
  section 7). The data service says of such a message in which start the agent asked
  (`asked_for`, [sidecar.md](sidecar.md) 3.4), by the card its draft names, at whichever opening.
  Only Codex's tool asks so: a question of `chat post --ask` has no start, and its answer waits for "free". One asked in an earlier start, whose work
  this is not, waits for "free", as does a message without that word. While a turn runs,
  the first of these is begun, past the others, which keep their place. All else "free"
  asks for holds here too: no request the harness waits on is open, no message is begun,
  the harness can be used, no close is begun. And no interrupt was written for the turn:
  what the user stopped gets nothing more. When the agent is free the two numbers alone
  give the order. A turn that ends before it read the message ends it `no_output`. When the
  quota runs out before the model's first output after the echo, the answer is to do again
  as any message, and is written once more when the harness can be used. The turn had
  output before, so it is not reverted (section 10): the agent's history then has the
  answer twice.
- **The sidecar looks at its entries whenever something happens to it**: a frame arrives,
  the harness says something, a timer comes due. It is the only writer of its file, so
  between two of these there is nothing to find; the one timer of its own is the minute
  below.
- **A stop, an answer and a close are not held behind anything** (N5): their conditions do
  not ask whether a turn runs.
- **When the harness process is gone** (it died, a close ended it, or a new start opens the
  file after its sidecar died), one function settles what was begun in that process: a
  begun message or answer without evidence ends `unknown` (R5); a begun stop ends
  `effect`, since its turn has ended; a begun close of a start that is over ends `effect`:
  what it asks is so. What is to do is the look's, at the end of that step as of every
  step, the last before an exit too: a to-do stop or answer of that process names what
  cannot be done any more and ends `not_done` (R7), a to-do close of a start that is over
  ends `effect`, and **a to-do message stays to do** (R7). A close of this start, to do or
  begun, ends `effect` with its `closed` row.
- **When the harness cannot be used now** (decision 177: one rule, not one per kind of
  error). A turn that fails with an error its adapter recognizes as "cannot be used now"
  (the quota is used up, the sign-in has expired, and the like: the adapter's list) was
  not run; the same holds when that error comes as the reply to the write itself. **The message that started it, if the model gave no output for it, is to do
  again** and not `no_output` (R5: the harness itself said that it did not run it), and the sidecar notes that the harness cannot
  be used, with the reason. While the note stands the agent is not free; a stop, an answer
  and a close act as always. **Besides its events the sidecar looks at its file once a
  minute. When a message is to do, it asks the harness, by the harness's own read where
  its adapter has one for that reason; where it has none, it tries with the first to-do
  message itself.** A read that says the harness can be used, or the model's first output
  in a try, ends the note. **While the note stands the sidecar asks or tries at two
  moments only: the minute, and the arrival of a message** (an entry made for an id the
  file did not have; a delivery repeated in a `give` is no arrival). After a try that
  failed nothing is written before the next minute.
  workriver writes nothing of its own making to the agent (decision 89). No reset time is
  kept and nothing is asked while no message is to do.
- **Evidence per harness** (which output is the model's first, which errors mean "cannot
  be used now", which read asks) is the adapter's to say ([sidecar.md](sidecar.md)
  section 5).

## 6. The frames

Between the data service and a sidecar, passed on by the machine service as they are.

| Frame | Direction | Carries | When |
|---|---|---|---|
| `give` | Down | Deliveries, each `{id, kind, what, order_no, no, void, begun}`. `what` is the content: a prompt's text; a stop's start and turn; an answer's start, request and answer; a close's start. `void`: the message was taken back. `begun`: the row's state is `begun` | After the commit that wrote or voided a delivery: that one. After every `hello`: all of the agent's that are not ended, in one frame, sent also when there are none (it is what binds the connection, [sidecar.md](sidecar.md) 2.3) |
| `entry` | Up | `{id, state, result?, reason?, generation?, turn?}`: one entry of the file as it is, after its commit; `result` and `reason` are an ended entry's, and an ended one names its `result` (sidecar.md 3.3). The start and the turn are those its evidence came in (R7: the entry is the agent's, so a later start may be the one that states it) | When an entry is made, begun, put back to do or ended; and for each delivery of a `give` |

- For a message from an agent the data service reads its role from its row. It
  asks chat for the whole prompt ([agents-cli.md](agents-cli.md) 5.2). Only its
  first line is the head. Neither routing nor a delivery's identity is read back
  from that text, even if the body begins with a second head.
- The machine service passes a `give` to the agent's sidecar if one is connected and drops
  it if none is. It answers nothing and keeps nothing: the next `hello` brings a `give`
  with everything (R2).
- **A delivery in a `give` that the file has no entry for, and that says `begun`**, was
  begun in a file that is gone. Its entry is made ended, `unknown` (R5).
- **A statement the data service receives twice, late, or from another start than the
  present one** is handled by R6 alone: a row that is not ended takes it, an ended row
  does not. That is enough because the file is the agent's and one process writes it at a
  time (F6): what is stated is the entry as it is, the statements of one connection arrive
  in order, and a new connection begins with every not-ended delivery stated again. An
  `entry` is taken from the connection bound to its agent, whatever start made the entry.
- The other frames of the connection (`hello`, the agent's state, `unusable` and `usable`,
  turns, requests, the output's position) are not delivery's and stay ([sidecar.md](sidecar.md) section 3).

## 7. The lives

**A message.** Written: `waiting`, and given if the sidecar is connected. The sidecar makes
the entry. When the agent is free and no entry of a smaller number can go, it marks the
entry begun, states it, writes the prompt. At the first evidence it ends the entry
`effect` with the turn and states it. The database: `waiting`, `begun`, `effect`. A turn
that ends with no output of the model ends the entry `not_done`, `no_output`; one that
fails "cannot be used now" before any output leaves it to do, and the database says
`waiting` again (section 5).

**An answer.** The user's click writes it. The sidecar writes it to the open request, also
in the middle of a turn. `effect` when the exchange is complete. If the request is not
open any more: `not_done`, `request_ended`.

**A stop.** Written for the turn the page shows. If the harness has named that turn, the
interrupt is written at once and the stop is `effect`. If a prompt was written and the
harness has not answered yet, the entry stays to do until the harness names its turn (the
user: «sidecar接受停止 不应该是先扣下来 agent回复收到，sidercar执行停止吗»). If the turn
ends first: `not_done`, `turn_ended`.

**A close.** With a living sidecar: the entry is begun at once, the sidecar writes nothing
more to the harness, ends it and what a close ends, settles what was tied to that process
(section 5), ends the close `effect`, reports the start closed and exits. With the sidecar
dead: the data service orders that machine's service to end what the start left, under the
close's id; its report ends the close `effect` (R8; [services.md](services.md) 6.2). A
sidecar that is neither connected nor known dead: the close waits, and nothing is ended on
a guess.

**A take-back** is not a delivery of its own. It sets the message's `void_at` ([chat.md](chat.md)), and the
message is given again, now void. The sidecar ends a to-do entry `taken_back`; an entry
begun or ended stays what it is. Either way it states the entry, and the page shows which
it was; there is no answer before that (decision 173). Only a message can be taken back.

## 8. Every failure

Each line is what the rules give. None is a rule.

| What happens | What follows | By |
|---|---|---|
| The sidecar dies before the entry is in its file | The row is `waiting`. The next start is given it | R2 |
| It dies with the entry to do | The next start goes on with it | R7 |
| It dies with the entry begun and no evidence | The next start ends it `unknown` and states it; the sender is told. It is never written again, though it may in truth never have been written | R5 |
| It dies after the result is in the file, before the statement arrived | The row is not ended, so the next `give` carries it, and the next start states the result | R2, R3, R6 |
| The harness dies and the sidecar lives | The sidecar settles what was tied to that process (section 5), reports the start stopped and exits. To-do messages wait for the next start | R5, R7 |
| The agent died and is never started again | Its rows stay as they are: `waiting`, or `begun`. Nobody ends them. The page shows the agent's state beside them (the user: «UI上显示Agent已经死了，但是有没结束的记录不就行了？»; decision 172) | R6 |
| The machine service restarts | Its sidecars end with it ([services.md](services.md) U15). Each new start opens its file: the lines above. The turns that ran are lost | R7 |
| The machine is cut off, or the data service restarts | The sidecar goes on with what its file has and records the results. In a start not yet recorded it begins no message until it is connected again (section 5, "Free"). Nothing new reaches it: no message, stop, close or take-back. When it is connected again the `give` brings everything not ended and the sidecar states each entry (decision 174) | R2, R6 |
| The connection between a sidecar and its machine service drops | The same, for one agent | R2 |
| The file is lost, or the agent's next start is on another machine | The new file gets every delivery that is not ended. One the database has as `begun` ends `unknown`. **Known gap, accepted** (decision 175): one the lost file had begun or ended whose statement never arrived is `waiting` in the database and is done again | R2, R5 |
| A manager's machine, or a teamlead's (W13), is changed and later changed back | **Known issue, accepted** (decision 184; no mechanism). On the first machine a message was to do in the file when the agent was closed, by the user, or by workriver when the message came after the close was written and before the sidecar exited; on the second it was given again, done and ended (or taken back). Back on the first, the old file still has it to do, the database no longer gives it, and the sidecar does it. Nothing is lost; that message is done twice. It takes two changes | R7 |
| Power is lost and the last commit of the file with it (the user's decision 123) | One message that was written can be written a second time. Not handled | — |
| The agent is closed, its sidecar living | Section 7. What was begun without evidence is `unknown`. **To-do messages stay to do** (decision 171): if the agent is started again they go on, and until then they wait with the agent's state beside them | R5, R7 |
| The agent is closed, its sidecar dead | The machine service ends what was left and the close is `effect`. A second close of that start ends `effect` in the same unit, which accounts for the start. Every other row stays as it is | R8, R6 |
| A close is written of a start that is over: an older start whose close is not accounted for (a close of a start whose close is accounted for is answered `already_closed`, and nothing is written) | It is `effect` in the unit that writes it: what it asks is so. It is given to no sidecar and no sweep is asked for it | R8 |
| A close is written while the agent is starting | It waits. The first `give` after `hello` carries it; it has the smallest number, so the sidecar closes and starts no harness. A launch that never connects is known dead at its deadline, and the line above holds | R4, R8 |
| A sidecar holds its lock and does not answer | Everything waits. Ending it is the user's sweep, as now | R6 |
| A role's holder is replaced | A close of the present start, then a start that does not resume, with the harness and the model it is given. The same agent, the same file: the lines for a close and for a new start | R7 |
| A take-back, and the message has not reached a sidecar | The row is `waiting` and void. The first sidecar that is given it ends it `taken_back` without doing it. **For an agent that is closed or was never started that is its next start: until then the page shows "take-back asked"**, and the message is not done meanwhile. Taking back is decision 171's own way out of a message left waiting for a closed agent, so this is seen often; it is the lag of R6, shown | R3 |
| A take-back, and the entry is to do | `taken_back` | R3 |
| A take-back, and the entry is begun or ended | Nothing changes. The page shows the message's own state and that the take-back came too late | R3, R5 |
| A take-back while the machine is cut off | It does not arrive. The sidecar may begin the message meanwhile; when the machine is back the entry says what happened | R2 |
| An order is written, and a pause of work ([machines.md](machines.md) 7.3) begins before it is given | **Known limit, accepted** (the manager, 2026-12-26; no mechanism). A sidecar that connects again during the pause is given nothing. A close, a stop and an answer arrive when the pause ends; until then the agent goes on, or stays blocked. A take-back may come too late: the sidecar may begin a message it already has, and the page says that the take-back came too late | R2, R3 |
| The quota is used up, or the harness's sign-in has expired: a turn fails "cannot be used now" | Section 5. The message that started the turn is to do again unless the model had answered it; every minute the sidecar asks or tries while a message is to do; when the harness can be used again the agent goes on with that same message, by itself | R4, R5 |
| The same, and no message is to do (the turn failed after the model had answered) | Decision 181, no second rule: nothing is asked and the agent does nothing until a message comes; that message is asked or tried at once. Until then the page shows the agent with "its harness cannot be used" and the reason, also after the cause is gone: the fact is its own sidecar's to end, and nothing of it is concluded from another agent (decision 182). A new start of the agent is a new harness that has failed at nothing: its `hello` does not state the fact, and the fact is gone ([runtime.md](runtime.md) section 6) | R4 |
| A higher level is written while lower ones wait | It goes first at the next moment the agent is free, never before the message that is begun. A lower level that keeps being passed over waits; starvation is not handled (decision 109) | R4 |
| A second stop of one turn; a second answer to one request; a second close | The second stop is `effect` at once when the first's interrupt was written; while its write is under way, the second joins it, begun, and ends with the first by the same evidence. The second answer is `not_done`, `request_ended`. The second close ends as the first does | Section 5 |
| The user stops a turn and writes nothing | The agent is free and goes on with the next to-do message (decision 110) | R4 |
| A statement arrives twice, late, or from an earlier start | Section 6: nothing | R6 |
| A sidecar of an earlier start appears | It is refused at `hello`, as now, and is given nothing ([sidecar.md](sidecar.md) 3.2) | — |

## 9. Who is told, and what the page shows

**Whoever sent a delivery that ended `not_done` or `unknown` is told by one system
message, written in the unit that records the end** (the user's decisions 114, 117, 125).
A stop that ends `not_done` with `turn_ended` tells nobody. There was nothing left to
stop. The delivery keeps its state and reason. Every other failed stop follows the
ordinary rule. `taken_back` tells nobody because the sender did that.

| | |
|---|---|
| Where it is posted | Where the sender did it (decision 127): a message's own place; an answer's card; for a stop or a close, the channel where that agent is |
| The sender is an agent | The notice is a message to it like any other, of the system's level |
| The sender is the user | The notice @s the user, so it is under "needs you" as any unread @ is, and leaves when read |
| The system wrote the failed message | Nobody is told; the message shows its state. But the user's answer to a gate put before a task, sent to the agent that waits for it: its teamlead is told, with the command that reads it ([task-panel.md](task-panel.md) 2.15) |
| A row that never ends because its agent is dead or closed | Nobody is told: nothing ended (of such an answer, the notice that the agent stopped or was closed says so). The row and the agent's state are on the page |

**A begin is told on too, by the same seam** (`Notices`), in the unit that records it: that of a
schedule's run covers the times that passed ([runtime.md](runtime.md) 6.1). So is a `begun` that a
`hello` states again. It writes no message.

**What the page shows** for a delivery is its row, in the words of section 4, and beside a
row that is not ended:

| Beside it | From |
|---|---|
| The agent's state when it is not running: starting, stopped, closed (a role never started is a closed agent with start number 0, which the page shows, [page.md](page.md) 5.3), its sidecar does not answer; or that its machine is cut off, in the order of [page.md](page.md) section 9 | The agent's row; its machine's |
| A waiting message's place among the agent's waiting messages, and how long it has waited | The rows' two numbers and the time written. It is the order the sidecar will take them in, by R4 |
| How long a delivery has been in progress; past 30 s for a message, the hint that the agent may be stuck (decision 149) | The time `begun` was recorded |
| That the agent's harness cannot be used now, why and since when | The agent's row ([runtime.md](runtime.md) section 6) |
| "Take back", on the user's own message while it is `waiting`; then "take-back asked" until the row ends | `void` |

## 10. To be measured before this is built

Each with what follows either way. None is relied on above.

| The measurement | If yes | If no |
|---|---|---|
| Does a turn of Codex that failed "cannot be used now" ([sidecar.md](sidecar.md) 8.2) leave its prompt in the session, so that a retry adds a copy? **Measured with Codex 0.174.0 against a local stand-in of the model: yes**, each failed try adds one | Codex's adapter removes the failed turn by `thread/revert` before the try ([sidecar.md](sidecar.md) section 10), and the model is given the message once. Where the adapter has a read, a message is written again only after the read said yes. **Where it has none, each minute's try is a failed turn and a statement of begun and one of to do**: about 480 failed turns and 960 statements over a night of eight hours. The user chose it (decision 177: one rule, no interval of its own for a reason with no read); the tries are records of the agent's file, and the page's output does not show them | — |
| Is the read of the quota itself limited at once a minute? | Its interval is lengthened to what the harness allows | One minute |
| Which reads does each harness have for the other errors (an expired sign-in)? **Codex: none** (measured: `account/read` gives an account whether or not the sign-in can be used, and the quota's read answers the quota only). Claude has no reliable read for either reason ([sidecar.md](sidecar.md) 5B.4) | That reason is asked by its read | That reason is tried with the waiting message: both harnesses' `sign_in` and Claude's `quota` |
| Which error of each harness says that the sign-in has expired? **Codex has it** (measured with 0.174.0 and an expired refresh token against a local stand-in of the sign-in service): `codexErrorInfo: "unauthorized"` with the words "Your access token could not be refreshed because your refresh token has expired. Please log out and sign in again.", at the `error` notification and at the turn's end. Claude before model output: a failed turn with `assistant.error` equal to `authentication_failed` and no key source in the handshake (5B.4) | The adapter lists it and the rule acts for it: Codex's `sign_in`, by the pair and by nothing less ([sidecar.md](sidecar.md) 8.2) | An expired sign-in is an ordinary failed turn on that harness: its message ends `no_output` or `refused`, the sender is told, and nothing is tried again by itself. On Codex: `unauthorized` with other words, or the words of a later version |
| How long after a prompt does the model's first output come, on each harness? | It decides the threshold of the "may be stuck" hint of decision 149, which stays 30 s until measured: if it comes later than that on a harness, the hint's threshold is raised for it | If it comes within 30 s everywhere, 30 s stays |

