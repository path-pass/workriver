# next, revision 3.5: the permission inventory

**Status: FIXED NOW.** The main document is [README.md](README.md).

Every way in is one row: every command and route, every read, every sidecar notice, every
peer call, every reaction. **Every row is a test case**: the allowed principals succeed, in
the state named; every other principal is refused; the allowed principal is refused outside
its scope and outside the state.

## 1. The rules **[one-way]**

1. **Default deny, for everyone.** What is not a row here is refused: for agents, for the
   user, for sidecars, peers and workriver itself.
2. **Authenticate at the entry**: the token gives a principal
   ([runtime.md](runtime.md) section 4.1). Nothing later asks who the caller is.
3. **Resolve, then authorize, inside the operation's transaction** (a read: inside its read
   snapshot). The operation resolves the **canonical target** from the id it was given, then
   asks `authorize(principal, action, target)`, then checks the state, then writes.
4. **An id carries no right.** A task's id, an attachment's hash, a message's id, a parent's
   id, a route's alias decide nothing.
5. **Containing gives no right.** Containment is used only for the scope column.
6. **Authorization is not validation.** A refusal says which it was.
7. **A credential serves one purpose.** A sidecar's token is good for `/api/sidecar`, for its
   agent and generation, on its present connection. A peer's is good for `/api/peer`.
   Neither can call a route of sections 3 to 6.
8. **Reactions run as "workriver itself"** and may do only what section 7 lists, on the
   target named there.
9. **A command is an alias of its row.** `chat read` and reading a channel on the page are
   R14; `task show` and `task list` are R7 (R8 for a blind worker); `agent status` and
   `agent list` are R12; `agent read` is R13. The same target, the same state, the same
   columns returned. Spellings of a route are not listed.
10. **Signing in to the page is not a row.** It is the authentication layer: the user proves
    who they are on that machine and gets the page's session. It touches no domain object.
11. **A response is authorized part by part, never as a route** ([page.md](page.md) 21.2
    rule 1). A response is a base, read by one row, and named additions, each read by a row of
    its own. A caller who may not read the base is refused; one who may gets the base and
    exactly the additions its principal may read, and an addition it may not read is absent
    from the answer, never a refusal of the whole.

## 2. Principals and their bindings

| Principal | Bound to (read from the database at the call) | Scope word used below |
|---|---|---|
| `user` | The user's token or the page's session. **Writes of section 3 only on the page machine while its service runs** | — |
| `manager` | An `agent` row with `role = manager`, not closed, its generation the token's; its `project_id` | "its project" |
| `teamlead` | An `agent` row with `role = teamlead`, not closed, its generation the token's; its `intent_id`; the team is on this machine | "its intent" |
| `worker` | An `agent` row with `role = worker`, not closed, its generation the token's; its `intent_id` | "its intent"; "its task": a task whose `agent_id` it is |
| `blind worker` | An `agent` row with `role = worker` **and `blind_task_id` set**, not closed, its generation the token's. The column is written when the row is made (T6a) and never changes, so the row is a blind worker for its whole life, before its review is delivered and after; nothing about a task's state is read to bind it. **Replaces `worker` for every row**: a blind worker is allowed only where a row names it | "its blind task": the task `blind_task_id` names; "its thread": that task's thread |
| `sidecar` | The agent id and generation of its token, **on the connection that sent `hello` for them, until that generation's close is accounted for** | "its agent" |
| `peer` | The machine on the other end of the session, as `hello` said and the records confirm | "the page machine" / "machine B" |
| `workriver` | Reactions, on this machine | — |

`access::scope_of` builds a chat scope from the agent's row, for a caller or a recipient
([chat.md](chat.md) section 5). A blind worker's is the thread of the task its row names;
at each binding, `access` reads that task from `work` by `blind_task_id` for its intent and
`thread_root`. The task and thread are fixed for the worker's life.

"Page machine, serving" as a state: this machine's page service runs, and the newest `hub`
row it has applied is the highest it remembers and names itself.

## 3. Writes on the page machine (project stream)

All require the state "page machine, serving". Agents here are managers.

| # | Operation | Action · canonical target | Allowed | Scope | State required |
|---|---|---|---|---|---|
| W1 | `project add` | project.make · the new project | user | — | — |
| W2 | `project edit` (title, models, approvals) | project.edit · the project | user | — | not archived |
| W3 | `project repo add`, `project repo edit`, `project repo remove` | project.repository · the repository (its project) | user | — | add: the name is free in that project, **is not `.local` and does not end in `.worktrees`**; a remote URL, or a local path with its machine. **The name is not changed afterwards** (the places follow from it). edit of the source, and remove: no line in that repository is open, **as synced here** (a line made on a team's machine while the change was on its way is shown as a crossing, not refused after the fact) |
| W4 | `project machine --approvals` | project.machine_approvals · the project and the machine | user | — | the machine registered |
| W5 | `project archive` | project.archive · the project | user | — | open |
| W6 | `project start-again` | project.start_manager · the project | user | — | its manager is closed or stopped |
| W7 | `machine add`, `machine remove` | machine.register · the machine | user | — | — |
| W8 | `intent add` | intent.make · the new intent in a project | user; manager | its project | project open |
| W9 | `intent edit` (title, goal, brief, size) | intent.edit · the intent | user; manager | its project | draft or delegated |
| W10 | `intent edit --lead-harness/--lead-model` | intent.lead_model · the intent | user; manager | its project | draft |
| W11 | `intent rank` | intent.rank · the intent | user; manager | its project | draft or delegated |
| W12 | `intent delegate --machine` | intent.delegate · the intent and the machine | user; manager | the intent is in its project | draft; the machine registered and active. (Nothing about repositories is checked here: which ones an intent needs is not known yet; T2 refuses a line in a local-path repository of another machine) |
| W13 | `intent start-again` | intent.start_team · the intent | user; manager | its project | delegated; the team, as synced here, is neither `finished` nor `stopped`. user: the team is `failed`, or its teamlead is closed or stopped. **manager: the same, except when the close row of the teamlead's present generation (the user's first) is the user's, whatever the team's state**. A request that crosses a finish or a stop is recorded and starts nothing (X1) |
| W14 | `intent abandon` | intent.abandon · the intent | user; manager | its project | draft or delegated. A delegated one: a message in the intent's channel to the teamlead, in the same transaction |
| W15 | `intent supersede` | intent.supersede · the old intent and the new one | user; manager | its project | the old one draft or delegated; one transaction abandons it with W14's message and makes its successor with a new id and the same display number. Task numbers in the new intent begin at 1 |
| W16 | `intent split` | intent.make with `split_from` · the new intent, the source | user; manager | its project | the source delegated; the new intent gets a new display number |
| W17 | `intent done` | intent.done · the intent and its team as synced | user; manager | its project | delegated; README section 5.1's conditions |
| W18 | `todo add` (title, text, size), `todo edit`, `todo rank`, `todo archive`, `todo restore` | todo.write · the to-do | user; manager | its project | project open; edit, rank, archive: the to-do `open`; restore: the to-do `archived` (decision 135), back to `open` at the end of the order |
| W18a | `todo start` | todo.start · the to-do, and the new intent in its project | user; manager | its project | the to-do `open`; W8's state. **One transaction**: the intent as W8 makes it, with the to-do's title, text (as the goal) and size; the to-do `started`, naming it; the record card in the project channel (decision 134) |
| W19 | `merge queue` (**not in the command line in this version**) | merge.queue · the merge request as synced | user; manager | the request's intent is in its project | the request `requested`, not withdrawn here, no result here, no `merge` row yet. Writes the `merge` row with the next `queue_no` of the project stream, in the same transaction: the order of the queue is the order of these calls |
| W20 | `merge turn` (**not in the command line in this version**) | merge.turn · that request's `merge` row | user; manager | the same | `queued` or `returned`; the request not withdrawn here and with no result here. Writes a message in the intent's channel to the teamlead, in the same transaction. **Whether another request has the turn already, whether the user was asked: not checked** |
| W21 | `merge return` (**not in the command line in this version**) | merge.return · that request's `merge` row | user; manager | the same | `queued` or `turn`; no result here. With a note; a message to the teamlead |
| W22 | `chat post` (the user, from the page) | chat.post · the place; the one recipient | user | — | the place exists; an intent channel only when delegated; the recipient is in that channel |
| W23 | `chat post` (a manager) | chat.post · the place; the one recipient | manager | the project channel of its project, or an intent channel of its project | as W22. With no place given: only when the daemon knows the delivery that started this turn; else an explicit place is required |
| W24 | mark read | chat.mark_read · the place (channel and root) | user | — | the page machine given, number and machine, is the present one |
| W25 | take back | input.void · the input | user | — | written by the user. The side that keeps it decides: taken back while it is unclaimed, waiting or not arrived; "already handed" otherwise ([delivery.md](delivery.md) section 4.2). The page offers it for a waiting message only (the user's decision 111) |
| W26 | answer a gate | gate.answer · the gate task as synced | user | — | the gate shows `waiting` here |
| W27 | answer an approval | approval.answer · the approval as synced | user | — | it shows `pending` here |
| W28 | stop a turn | agent.order_stop · the agent, generation, turn | user | — | the agent row is here |
| W29 | close an agent | agent.order_close · the agent, generation | user | — | the agent row is here. Also while the agent is `starting`: the close waits as a delivery, is handed when the generation binds, first in what is owed, and the sidecar closes at once; if the launch fails the daemon carries it out (the user's decision 86; no refusal, and the page does not disable Close) |
| W30 | end leftover processes | process.order_sweep · the machine and the named processes | user | — | the list is not empty |
| W31 | *(resend: not offered. The user's decision 113 set resending aside; the number is kept so that no later row takes it. No route, no command, no button)* | — | nobody | — | — |
| W32 | attach a file to a post | attachment.add · the message being posted | user; manager | as W22, W23 | in the post's transaction |
| W33 | `harness detect` ("detect again") | harness.detect · a machine | user | — | the machine registered; carried out there by P9 |
| W34 | `harness check` (the behaviour test) | harness.check · a machine and a harness | user | — | that harness is installed there; carried out there by P10 |
| W35 | repair | sync.repair · a machine and a stream | user | — | the stream is not that machine's own; carried out by X21 |

**W19, W20 and W21 are rows and are authorized as written, but nothing in this version's
command line reaches them** (the user's decision of 2026-12-02): the command tree, its help
and the built-in guides do not contain `merge queue`, `merge turn` or `merge return`, so no
agent is told they exist. The routes, their rules and their tests stay. The page shows
neither the queue's order nor whether a merge had a turn (R9).

## 4. Local entries of the user, on any machine

These do not require a page service. They act on this machine only.

| # | Operation | Action · canonical target | Allowed | State required |
|---|---|---|---|---|
| L1 | `machine route` | route.set · this machine's route to a paired machine | user | the machine is known here |
| L2 | `workriver serve` | hub.serve · this machine and the page machine it remembers | user | one of the cases of [sync.md](sync.md) section 5.1 that serves: first; an ordinary restart; a switch from a stopped, reachable page machine |
| L3 | `workriver serve --emergency` | hub.emergency · the same | user | the page machine on record cannot be reached; the user confirmed the watermark and the two costs |
| L4 | `workriver serve --keep` | hub.keep · the same | user | **this machine has itself seen another machine holding its own number** |
| L5 | `harness detect`, `harness check` here | as W33, W34 · this machine | user | — |
| L6 | `workriver guide`, `workriver brief` | R23, R18 | as there | — |

## 5. Writes on a team's machine (that machine's stream)

All require: the caller's agent row is on this machine. "Team working" means
`team.state = working`, checked in the same transaction: **every operation that adds work,
agents or turns is fenced by it.**

| # | Operation | Action · canonical target | Allowed | Scope | State required |
|---|---|---|---|---|---|
| T1 | `team finish` | team.finish · the team | teamlead | its intent | working; README section 5.2's conditions |
| T2 | `line add`, `line edit` | line.write · the line, and the repository it names | teamlead | its intent; the repository is of that intent's project | team working; the repository `active`; **a local-path repository: only when this machine is its machine**. The repository of a line is not changed after it is made. **The branch, when written: not its base; `feat/`, `fix/`, `chore/` or `spike/` and a name** (README section 5.3; the refusal says how to name it) |
| T3 | `line close`, `line drop` | line.end · the line | teamlead | its intent | team working; the line open; close: a handoff text |
| T4 | `line reopen` | line.reopen · the line | teamlead | its intent | team working; the line closed |
| T5 | `task add`, `task edit` | task.write · the task | teamlead | its intent | team working. `task.blind` is set at `task add` and cannot be edited. A blind review is made with no agent: its worker is T6a's |
| T6 | `task assign TASK AGENT` | task.assign · the task and the agent | teamlead | both in its intent | team working; the agent not closed; the task `todo` or `doing`; **neither is blind: a blind review is refused here (T6a makes its worker), and so is an agent that is a blind worker (it has its one task)** |
| T6a | `task assign TASK --new NAME --harness H [--model M] [--dir D]` | task.assign_new · the blind review, and the new agent in its intent | teamlead | its intent | team working; **the task is a blind review** (any other task is refused: its agent is started by T14 and given the task by T6), `todo` or `doing`; **the harness is installed on this machine** (else refused with the list of what is); the name free, as for T14. The task has no `agent_id`: once assigned, it keeps that worker even if the worker is closed. **One unit**: the agent's row, `role = worker`, `starting`, `blind_task_id` this task; the task's `agent_id`; the reply "assigned to you" in the task's thread. The spawn is X25's and X11 settles it, as for every claim. To change reviewers, the teamlead drops the task, makes a new blind review with its own thread and runs T6a on that review |
| T7 | `task drop` | task.drop · the task | teamlead | its intent | team working; not delivered |
| T8 | `task start` | task.start · the task | worker: its task. blind worker: its blind task. **teamlead: any task of its intent that is its own or unassigned, never a blind review** | as said | team working; the task `todo` |
| T9 | `task deliver` | task.deliver · the task | worker: its task. blind worker: its blind task. **teamlead: a task of its intent whose `agent_id` it is** | as said | team working (a closed teamlead does not change that: its workers deliver what they hold); `doing`; a note; a review: its findings and the commit |
| T10 | `evidence add`, `note add` | task.annotate · the task | worker: its task. blind worker: its blind task, also after it delivered. teamlead: any task of its intent | as said | not dropped |
| T11 | `finding decide` | finding.decide · the finding | teamlead | the finding's task is in its intent | `open` |
| T12 | `merge request` | merge.request · the line | teamlead | its intent | team working; the line closed; **the line names a repository**; **its branch is not `spike/…`** (a spike is never merged) |
| T13 | `merge withdraw` | merge.withdraw · the merge request | teamlead | its intent | `requested`; no result |
| T13a | `merge done --sha --how`, `merge failed --note` | merge.result · the merge request | teamlead | its intent | team working; the request `requested`, with no result yet. Writes `merge_result` and a message in the intent's channel to the manager, in one transaction. **Whether it has the turn is not checked**: a result without a turn is recorded as such. **Whether it had the turn is recorded**: `merge_result.with_turn`, from the `merge` row as it is on this machine in that transaction; nothing changes it afterwards. The teamlead may have a worker do the merge; the teamlead records it |
| T14 | `agent start` | agent.start_worker · the new agent in its intent | teamlead | its intent | team working; **the harness is installed on this machine** (else refused with the list of what is); the name free. It assigns no task: that is T6. It makes no blind worker and has no option for one: that is T6a |
| T15 | `agent stop --generation --turn` | agent.stop · the agent, generation, turn | teamlead | a worker of its intent | — |
| T16 | `agent close --generation` | agent.close · the agent, generation | teamlead | a worker of its intent, including a blind worker | that generation; accepted while `starting`, as W29. A blind worker lives past delivery until closed by the teamlead, the user (W29) or a stopping team (X2) |
| T17 | `agent resume` | agent.resume · the agent | teamlead | a worker of its intent | **team working**; the agent `stopped` (known dead, never `lost`); no close arrived for it |
| T18 | `chat post` | chat.post · the place; the one recipient | teamlead; worker | its intent's channel and its threads | the recipient is the user, the manager, the teamlead or an agent of that intent. With no place given: as W23 |
| T19 | `chat post` | chat.post · the place; the one recipient | blind worker | **its thread only**, before its delivery and after | the recipient is the teamlead, or none |
| T20 | attach a file to a post | attachment.add · the message being posted | teamlead; worker; blind worker | as T18, T19 | in the post's transaction |

## 6. Reads

A read resolves its target in one read snapshot and returns only the columns named.

| # | Read | Target · what is returned | Allowed | Scope |
|---|---|---|---|---|
| R1 | The sidebar | Open projects; intents under way (drafts too) with state, machine, size, needs-you and unread counts | user | — |
| R2 | A project | Title, state, approvals, model settings | user; manager | its project |
| R2a | A project's repositories | Each one's name, source kind, source, its machine for a local path, state | user; manager; teamlead; worker | its project / the project of its intent (blind worker: refused) |
| R3 | Machines, harnesses and quota | Name, state, version, `machine_harness` rows | user; manager; teamlead; worker | — (blind worker: refused) |
| R4 | An intent | The `intent` row. A teamlead also: the row of the intent it supersedes or was split from | user; manager; teamlead; worker | its project / its intent |
| R5 | A team | The `team` row written by the intent's machine | user; manager; teamlead; worker | its project / its intent |
| R6 | Lines of an intent; one line | The `line` rows; the handoff message's id | user; manager; teamlead; worker | its project / its intent |
| R7 | Tasks of an intent; one task | Text, state, agent, models, the delivery note's text, evidence, findings, dependencies, thread root | user; manager; teamlead; worker | its project / its intent |
| R8 | Its blind task | That task's text, state and thread root; the findings and evidence it wrote itself. **Tasks it depends on, the task it reviews, the finding that caused it, and anything a card refers to: the id only** (the id is returned, never left out). A list returns that one task | blind worker | its blind task |
| R9 | A merge request, its place in the order, its result | `merge_request`, `merge`, `merge_result`, each with its repository, and what the request shows. A manager also: the queue of its whole project, across its repositories, by `queue_no`, then by request id if numbers are equal, the requests not queued after it. "Without a turn" is `merge_result.with_turn`. A request whose line is not here: "reviews not available" for that entry. **In this version the read returns these as recorded, and the page, the briefs and the command line show neither the order nor whether a result had a turn** (W19–W21 are not in the command line) | user; manager; teamlead; worker | its project / its intent |
| R10 | An approval's summary | The `approval` row and its answers' deliveries | user; manager; teamlead; worker; blind worker | manager: an agent of its project; teamlead: an agent of its intent; any agent: an approval it raised |
| R11 | An approval's full request | The request's text, fetched by P8 | user | — |
| R12 | An agent's state | The `agent` row | user; manager; teamlead; worker | its project / its intent |
| R13 | An agent's output | Pages of its output file, fetched by P8 when it is elsewhere | user; teamlead | teamlead: a worker of its intent |
| R14 | A channel or thread, one page; one message whole | [chat.md](chat.md) section 4, within the scope of its section 5 | user; manager; teamlead; worker; blind worker | chat.md section 5 |
| R15 | Unread counts, and which messages those are, in pages; each is then read by R14 | Per channel | user | — |
| R16 | An attachment: its row, its bytes | The row; the bytes, fetched by P7 when held elsewhere | whoever may read **its message** (R14) | The hash alone is refused; the same bytes under another message need that message's right |
| R17 | A code diff | For a line or a commit of it, **in that line's repository**, computed by P11 on the line's team's machine | user; teamlead; worker | its intent (blind worker: refused; **a manager: refused, it never touches code**) |
| R18 | `workriver brief` | The caller's own brief ([runtime.md](runtime.md) section 7). **It includes, and this row grants, exactly:** for a teamlead, the handoff message of the intent it supersedes or was split from (that one message, not that channel); for a worker, the delivery notes of the tasks its task comes after (those messages). A blind worker's: its task and its thread only | manager; teamlead; worker; blind worker | itself |
| R19 | Leftover processes | Per machine: process, start, the agent its marker names, kind | user; teamlead | teamlead: those whose marker names an agent of its intent |
| R20 | Machine load | Samples and alerts, fetched by P12 | user; manager | — |
| R21 | To-dos | The project's `open` `todo` rows in rank order, in pages; its `archived` rows, newest first, in pages, and their count (decision 135); one `todo` row in any state | user; manager | its project |
| R22 | The change stream | What changed, for the page | user | — (agents: refused) |
| R23 | `workriver guide` | The embedded guides | any authenticated principal | — |
| R24 | What became of an input | The input row and its delivery (a gate answer, a sweep: its receipt), as the five words; for a waiting message its place in the line and how long it has waited; for an agent, that it is held at an unconfirmed message and how many wait behind it | user | — |

An agent has no read of "its pending messages": it is prompted; it does not poll.

## 7. Sidecar notices, peer calls, reactions

### 7.1 Sidecar notices (`/api/sidecar`)

Every notice is authorized as `sidecar(agent, generation)` and is **dropped, with a log
line, unless all hold**: it came on the connection that sent `hello` for that agent and
generation, **and that connection is the one bound now** (a later `hello` for the same
agent and generation takes the binding); that generation is the agent's present one; its
close has not been accounted for. Both tokens end when the close is accounted for. **What each
notice may then change, and what it must match first (its turn, the row's state), is the
table of [runtime.md](runtime.md) section 12.3**: a notice of
an earlier turn, or a repeated one, does not move the row. Evidence
is accepted for a delivery only when it names that delivery's action id, or is the only action
issued for that exact target ([delivery.md](delivery.md) section 5). **A delivery's state is
written only by the side that keeps it, only by a row of delivery.md section 4, and a
sidecar's notice can move only a delivery handed to its own generation.** Each write is made by the
reaction named, in one transaction.

| # | Notice | Target | Written by |
|---|---|---|---|
| S1 | `hello` | Its agent | X18 binds the connection. Every running row takes the state and turn as S2 allows. A row `starting` stays so. X19 for the pending set. X8 hands a waiting close of that generation in the same unit. Publish `owed`: what was handed to this generation and has not ended, close first |
| S2 | `state`, `quota`, `compacted` | Its agent | X11 for a starting harness's first up report or launch failure; otherwise X18 for `agent.state`, `turn`, `quota_until`, `runs_model`; `machine_harness` quota; X9 for the message |
| S3 | `pending` added | A request of its agent | X19: opens an `approval` row. A request of a turn that was running when the team ended is opened too. X9 for the message to the user |
| S4 | `pending` settled | A request of its agent | X19: `approval.settled`; X7 for the answer it is evidence for |
| S5 | `take` | Its agent's waiting deliveries | X8: at most one, `waiting` to `handed`; then `ask` |
| S5 | `outcome` of an action (for a prompt its echo); `used` | An action of its agent | X7: the delivery of that action id, on the side that keeps it |
| S6 | `turn_ended` | A turn of its agent | X18: `agent.turn`; X7 for the stop it is evidence for and for the message it names (no output: `no_effect` or `unknown`; its `reply`), in that delivery's stream |
| S7 | `closed` | Its agent | X7: every close delivery of that generation takes effect. X18: `agent.closed`, `close_outcome`, once per generation (an earlier generation's outcome in the row does not count); **its tokens end**; X16 |
| S8 | `notice`, `head` | Its agent | X9: a message for a classifier's refusal; the page is told the output grew |

### 7.2 Peer calls (`/api/peer`, and the fetch channels)

Authorized as `peer(machine)`: the session is bound to the machine `hello` named, and the
records confirm that machine. "The page machine" means the machine the answerer remembers
as the highest.

| # | Call | Allowed | State required at the answerer | Effect |
|---|---|---|---|---|
| P0 | `ping` | either end of a session | — | An answer |
| P1 | `hello` | any paired machine | — | Versions, the page machine remembered, progress. **A higher page machine is remembered here, before anything else** (X20) |
| P2 | `pull` of the answerer's own stream | the page machine | versions equal | Increments or the whole content of that one stream |
| P3 | `push` of P | the page machine | versions equal; what it announces and what it applies agree | Applied by X15 |
| P4 | `push` of another machine's stream | the page machine | versions equal; **never the answerer's own stream** | Applied by X15 |
| P5 | `changed` | machine B, to the page machine | the stream named is B's own | The page machine pulls |
| P6 | Stopped-source status, final P, own stream | **a machine running `workriver serve`, to the page machine it has on record** | the answerer is that page machine **and its page service is stopped**; it reports one watermark for both streams | The rest of P (or P whole) and its own stream. Not a general right to pull P |
| P7 | Fetch an attachment's bytes | the page machine; a team's machine for one of its agents | the answerer is `held_by`; the attachment's message is in the place the request names | The bytes |
| P8 | Fetch an agent's output; an approval's full request | the page machine | that agent is on the answerer; the page machine authorized its reader by R13 / R11 | Pages of that agent's output; that request's text |
| P9 | Detect harnesses again | the page machine, for W33 | — | X13 on the answerer |
| P10 | Run the behaviour test | the page machine, for W34 | that harness is installed | X22 on the answerer |
| P11 | Run git for a diff | the page machine | the line is on the answerer and names a repository; the diff is run at that repository's place there; the page machine authorized its reader by R17 | The diff |
| P12 | Fetch machine load | the page machine, for R20 | — | Samples |

The page machine authorizes the reader (section 6) before it asks; the answerer authorizes
the peer and that the object is the one named, on this machine.

### 7.3 Reactions

Each runs as `workriver`, reads the present state, and is safe to run again
([code.md](code.md) section 2). "Gate" means project state is current
([inputs.md](inputs.md) section 1.6).

| # | Reaction | Target | State required | May write |
|---|---|---|---|---|
| X1 | Start a team | An intent delegated to this machine | **Gate**, also at the daemon's start. No team, or `start_try` above `team.tried`; **if the teamlead was closed by the user: `human_try` above its `closed_try`** (closed by the user: the close row of its present generation, the user's first, [runtime.md](runtime.md) section 12.4). **Never a `finished` or `stopped` team. While the teamlead's row is `starting`: only `team.tried` is taken up, no new claim. While a close of the teamlead is owed, or its row is `lost`: nothing, and `team.tried` is left**. A request that may not start the team is taken up: `tried` reaches it and nothing is claimed | `team`; the teamlead's `agent` row as `starting`. The spawn is X25's |
| X2 | Stop a team | A live team whose intent is abandoned, or not in P. **And a `stopped` team with an agent not `closed`** | The first: Gate. The second: none, also at the daemon's start | The first: `team.stopped`, nothing else. The second: nothing of `work`; each such agent is closed through `agents`. Run again: only those still not closed |
| X3 | Close a finished team's teamlead | A `finished` team's teamlead | Idle, **none of its requests pending, and no delivery waiting or in progress for it** (a close would make what waits for it `moot`: [delivery.md](delivery.md) section 7) (the card of a denial under `auto` is pending for at most its 1 minute, [sidecar.md](sidecar.md) section 5.5) | The agent closed |
| X4 | Order arrived messages | A message of another stream in a channel this machine orders | — | `chat_order` in this machine's ordering stream; keyed by the message's id |
| X5 | Let a thing arrive | A thing that names this side and has no row of this side: an input by `ord`; a message of a machine stream as it came | **Gate; settled; next in `ord`** for what was written in P. No gate for a machine-stream message. **Nothing about any agent's state is read** | A gate answer, a sweep: the receipt (`gate_receipt`, `order_receipt`), and for a gate the task and its message. Everything else: its `delivery` row (in P for a manager, in M otherwise) with its arrival number: `waiting`, `unclaimed`, `moot` or `taken_back` ([delivery.md](delivery.md) rows 3, 6, 6a, 6b). A close: its row is the record that it arrived; row 9 for what waits for that agent |
| X6 | Tell a sidecar | An agent whose sidecar is connected | After the unit: `owed` at each `hello` (what was handed to this generation and has not ended, close first); `more` after a delivery became `waiting` for it; `ask` after X8 committed `handed`. By the dispatch, a step of the daemon's one consumer; sent to that agent's connection and to no other ([runtime.md](runtime.md) section 12.1). A sweep is the machine's daemon's own | Nothing; sends to the sidecar and does not wait |
| X7 | Write what a report gives | A delivery `handed` or `taken` on this side, for the generation it was handed to: on its sidecar's `outcome`, `used`, `turn_ended` or `closed` notice; or, for a generation known dead, from the agent's file, **before the next generation is claimed** (a file that cannot be read: `unknown`, never a wait). For a dead generation's close, the daemon commits `handed` itself, carries it out, and the matching `Swept` event supplies the outcome (runtime.md §12.2; rows 18, 18a). **Also an `unknown`, to `effect` only, on a `used` (a message) or the answer's proof that names it; a late echo moves nothing** | — | That delivery, by [delivery.md](delivery.md) rows 11 to 25; for an answer, its request's settlement; for a close, the agent's row; **for a failed message of an agent or of the system, one system message to its writer in the same unit (row 24)** |
| X8 | Hand one delivery | The waiting delivery of an agent on this side with the smallest order number, then arrival number, that fits | **Only on that agent's sidecar's `take`, on the bound connection of its present generation** (and, for a waiting close, at the binding). Three things, as [delivery.md](delivery.md) B5 has them. No other attempt of its kind on its object is in progress, from the daemon's own rows: no other message of that agent `handed` or `taken`, no other answer to that request, stop of that turn or close of that generation `handed`. It fits what the `take` says: a close always; a stop whose turn is the `take`'s; an answer whose request is in its `open`; a message when it says `free`. The sidecar stated in `hello` that it can carry it out, and no attempt was recorded for this delivery in this generation. **The unit reads the thing's `void_at` first: taken back, it is `taken_back` and not handed.** **The daemon reads no agent state to hand a delivery and waits for none.** Scope, a close that arrived and the team were checked at arrival (X5) | `handed` and `handed_to`, committed before X6 sends `ask` |
| X9 | Post a message for a record | The record just written | In that record's transaction and stream, by the reaction or command that writes the record. Its order row, when another machine orders the channel, is X4 there | `message` (and its order row when the streams agree) |
| X10 | Recover an agent | A manager or teamlead whose process died: its row is `stopped`, never `lost` | **Everything handed to the dead generation is settled first (X7)**. The team working (a manager: its project open, page machine serving); **no close arrived for it**. Leave a teamlead whose last start failed (`team.fail_reason` set) to `intent start-again`. A manager whose launch failed waits for `project start-again` | The agent's row, a new generation |
| X11 | Complete or fail a launch | An agent row `starting` for a generation | Still `starting` for that generation. The first `hello` only binds and gets `owed`. A close in it is carried out before starting a harness. Otherwise the first report that the harness is up completes the launch no close reached with its session, model and version. A spawn failure, `state stopped` or the present child's exit before that report fails the launch. On success the agent takes the reported running state and turn. For a teamlead, change the team to `working` only if it is still `starting`. On failure the agent is `stopped`, and for a teamlead, **when the team is `starting`**, `team.failed` with the reason; **a `working` team stays `working`, with the reason in `team.fail_reason`** (shown as Stuck). **A `hello` for a generation with a close owed is bound and answered with what is owed, the close; one for a generation the row has left is refused** | The agent's row; the team's row |
| X12 | Start and stop managers | Each open project | Page machine, serving. A project's manager is started unless **a close of the user's of that manager stands in P (`waiting`, `handed` or `effect`) with its `closed_try` not below `project.start_try`** (the user closed it and has not started it again), read from the rows each time: a close taken back leaves nothing behind. After a failed launch it stays stopped with the reason until `project start-again` advances the try for that launch; a restart of the page service does not try again. A closed manager gets its new generation only once its close is accounted for ([runtime.md](runtime.md) section 12.4). Stopped when the service stops (a close of workriver's) or the project is archived | The manager's `agent` row |
| X13 | Detect harnesses | This machine | At the daemon's start; on P9 or L5; when a start failed for a missing harness | `machine_harness` |
| X14 | Send an idle reminder | An idle agent, per [runtime.md](runtime.md) section 6 | Not already sent for this idle period; still idle since then, no close arrived, its team not `stopped`, not waiting on the user: all in the writing unit | `reminder`; a message |
| X15 | Apply a packet or a whole content | A stream | [data.md](data.md) section 5; the sender allowed by P2–P4, P6; for P, [sync.md](sync.md) 5.2 rule 1 | That stream's rows, its packets, its progress |
| X16 | Mark requests gone | The approvals of an agent that closed or changed generation | — | `approval.settled`, `gone` |
| X17 | Make a gate wait | A gate `todo` whose predecessors are all delivered; a gate with a dropped predecessor | The intent delegated to this machine and its team `working`, checked in the transaction that writes | `task.state = waiting` and its message to the user; for a dropped predecessor nothing is written: the read shows "its predecessor was dropped" |
| X18 | Record a sidecar's notice | Its agent (S1, S2, S6, S7) | The conditions of 7.1 and the notice's row of [runtime.md](runtime.md) section 12.3, checked in the writing unit. **By the daemon's one consumer, each connection's notices in the order they arrived; nothing else writes what a sidecar says is so** | `agent`; `machine_harness` quota; the tokens' end |
| X19 | Open or settle an approval | A request of an agent on this machine (S3, S4), or the pending set in its hello (S1) | The conditions of 7.1 | `approval` |
| X20 | Remember a higher page machine, or a dispute | This machine's `meta` | A peer's `hello`, or an applied `hub` row, shows a higher number, or the same number with another machine | A higher number: `seen_hub_n`, `seen_hub_machine`, and `hub_dispute` cleared. **The same number with another machine: the remembered pair is left as it is and `hub_dispute` is set to that number**; it is cleared only by a higher number. **The page service stops if this machine was serving** |
| X21 | Carry out a repair | One machine's copy of one stream (W35) | The stream is not that machine's own | A whole content sent; on the receiver X15 |
| X22 | Record a behaviour test | This machine's harness (P10, L5) | — | `machine_harness`: `passed_version`, `check_result`, `check_summary`, `checked_at` |
| X23 | Carry out a teamlead's stop or close | The agent, generation (and turn) of T15, T16 | The same exact-target checks as X5. **The delivery row is written in the command's own unit (`origin` `local`, order number 200 or 100, its arrival number), a close's row being all that says it arrived, and the command answers from it at once** ([runtime.md](runtime.md) section 12.6); X6 sends `more` | A `delivery` of kind `stop` or `close` (a close's row is the record that it arrived); row 9 for what waits for a closed agent |
| X25 | Spawn a claimed launch | An agent row `starting` for a generation, on this machine | Its team, if any, is not `stopped` (X2 closes its agents), and no close of that generation arrived (its close row on the keeper's side), **checked with the row in the unit that issues the generation's tokens, the last before the spawn**. The consumer has spawned none for that generation in its life (no child held, exit kept or spawn under way). By the consumer, in its pass, so once per generation. A close or a team stop committed after that unit reaches the sidecar with its first `owed`, and it starts no harness. After a daemon restart the consumer observes first ([runtime.md](runtime.md) section 12.2) | The tokens; starts the sidecar child. X11 settles it |

## 8. Test cases beyond one per row

- **Substitution**: a worker reads R7 with a task id of another intent; R16 with a hash it
  knows from another message; R9 with a merge request of another intent; W25 for an input on
  a different target; T15 with a worker of another intent; P7, P8, P11 naming an object of
  another machine or project.
- **Wrong side**: a delivery or a receipt written by a machine the thing does not name is
  never read; a `delivery` in M for a manager is never read.
- **Old generation and old connection**: a token of generation G after G+1 began; a sidecar
  notice of G; a notice on a connection that did not send `hello` for that agent; a `pending`
  notice after that generation's close was accounted for; T16 naming G.
- **Taking, handing and late notices** ([runtime.md](runtime.md) section 12;
  [delivery.md](delivery.md) section 4): a `take` that says not free (no message handed;
  a stop, an answer and a close still are); a `take` on a connection that is not the
  bound one (dropped); a second message while one is `handed` or `taken` (not handed);
  a close that arrives while messages wait (all `moot` in that unit, a role's back to
  `unclaimed`; nothing handed after it); a close that arrives while a prompt is being
  written, and in the middle of a turn (at once; nothing written after it); a stop and a
  close asked while an earlier delivery has no outcome (the command answers at once);
  the daemon killed between `handed` and `ask` (given in the next `owed`; one write); a
  delivery given again in `owed` after a daemon restart while its confirmation is pending
  (one write and one outcome); a store fault applying an outcome (drop the binding,
  reconnect, settle); a delivery that arrives with no sidecar connected (`waiting`, shown
  "not delivered"; handed at the first `take`); a notice of generation G for a delivery
  handed to G+1 (refused); a generation claimed while something handed to the one before
  is unsettled (refused); an order number in a request (ignored: the writing unit
  computes it); a notice put in the channel by
  the connection's thread while another is applied (applied in order); a `hello` arriving
  while a lost connection is observed (the row is never left `lost` with a sidecar bound);
  a replaced connection's end and an old child's exit (neither changes the row);
  a first `hello` with no close arrived (still `starting` until the harness reports that it is up);
  a team stopped between X25's unit and the child's start (the sidecar starts no harness),
  and between a message's arrival and its `take` (`moot`, no prompt); the end of turn 1, and `idle` of turn 1, after turn 2 began (the row
  stays `working`, 2); a liveness check across a reconnect with a turn running (never
  `idle`); `not known` at the daemon's start (`lost`, no new generation); a message
  that arrived while unreachable, the harness then starting a turn by itself (the `take`
  says not free; no prompt until that turn ends, then one); a close that arrives while the present generation's close is not accounted for, then a
  start again (no second generation beside the first; the start not used up); the user's
  close after a close of workriver's (the user's governs: the manager is not started again); `closed` of generation
  2 with generation 1's outcome in the row (recorded); a teamlead's stop with the daemon
  killed after its unit (found again, one interrupt).
- **No fallback**: with an agent's token set and refused, the command line does not use the
  user's.
- **To-dos and branches**: `todo start` twice on one to-do (one intent; the second
  refused); a manager starting, or reading, a to-do of another project; a teamlead calling
  W18 or R21; `line add` with its base as its branch, with `main`, with `feat/` and no
  name (each refused with its sentence); `merge request` on a closed `spike/` line.
- **Blind**: every row of sections 5 and 6 as a blind worker, **once before its review is
  delivered and once after: the same answers**; T6 naming a blind review; T6 naming a blind
  worker for another task; T6a on a task that is not blind or a review already assigned (even to a closed worker); T6a with a harness that is not
  installed (refused with the list, no agent row, the task unassigned); T14 cannot make a
  blind worker; a blind worker reading or posting in the intent's channel or another task's
  thread; a blind worker resumed (T17) is still one.
- **The user is not everything**: the user calling T1–T20; the user writing section 3 on a
  machine that is not serving; the user reading R18; L4 on a machine that saw no dispute.
- **Services**: `workriver` writing a delivery or a receipt for a thing that names another
  side; X1 with the gate closed; X5 giving a row to a message written in P with the gate
  closed; a peer
  calling a route of sections 3 to 6; P4 naming the answerer's own stream; P6 while the
  answerer's page service runs.
