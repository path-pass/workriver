# next: the permission inventory

**Status: FIXED NOW.** The main document is [README.md](README.md).

Every way in is one row: every command and route, every read, every sidecar notice, every
call of a machine, every order to one, every reaction. **Every row is a test case**: the
allowed principals succeed, in the state named; every other principal is refused; the
allowed principal is refused outside its scope and outside the state.

Every row is authorized and written by the data service ([services.md](services.md) S1),
but R25, which the caller's own machine service answers from its command table.

## 1. The rules **[one-way]**

1. **Default deny, for everyone.** What is not a row here is refused: for agents, for the
   user, for sidecars and machines.
2. **Authenticate at the entry**: the page's session, a token or a machine's id gives a
   principal (section 2; [runtime.md](runtime.md) section 4.1; [services.md](services.md)
   section 4). Nothing later asks who the caller is.
3. **Resolve, then authorize, inside the operation's transaction** (a read: inside its read
   snapshot). The operation resolves the **canonical target** from the id it was given, then
   asks `authorize(principal, action, target)`, then checks the state, then writes.
4. **An id carries no right.** A task's id, an attachment's hash, a message's id, a parent's
   id, a route's alias decide nothing.
5. **Containing gives no right.** Containment is used only for the scope column.
6. **Authorization is not validation.** A refusal says which it was.
7. **A credential serves one purpose.** A sidecar's token is good for the frames of section
   7.1, for its agent and start, on its present connection. A machine's id is good for the
   calls of section 7.2. Neither can call a route of sections 3 to 6.
8. **A reaction calls its own module's write**; it is not authorized at run time. Section
   7.3 describes what each does, on what target, each row with its test.
9. **A command is an alias of its row.** `chat read` and reading a channel on the page are
   R14; `task show` and `task list` are R7 (R8 for a blind worker); `agent status` and
   `agent list` are R12; `agent read` is R13. The same target, the same state, the same
   columns returned. Spellings of a route are not listed.
10. **Signing in to the page is not a row.** It is the authentication layer: the user signs
    in with the account's password and gets the page's session ([services.md](services.md)
    4.2). It touches no domain object.
11. **A response is authorized part by part, never as a route** ([page.md](page.md) 21.2
    rule 1). A response is a base, read by one row, and named additions, each read by a row of
    its own. A caller who may not read the base is refused; one who may gets the base and
    exactly the additions its principal may read, and an addition it may not read is absent
    from the answer, never a refusal of the whole.

## 2. Principals and their bindings

| Principal | Bound to (read from the database at the call) | Scope word used below |
|---|---|---|
| `user` | A session of the page, got with the account's password ([services.md](services.md) 4.2). The command line carries nothing of the user's | — |
| `manager` | An `agent` row with `role = manager`, not closed, its start the token's; its `project_id` | "its project" |
| `teamlead` | An `agent` row with `role = teamlead`, not closed, its start the token's; its `intent_id` | "its intent" |
| `worker` | An `agent` row with `role = worker`, not closed, its start the token's; its `intent_id` | "its intent"; "its task": a task whose `agent_id` it is |
| `blind worker` | An `agent` row with `role = worker` **and `blind_task_id` set**, not closed, its start the token's. The column is written when the row is made (T6a) and never changes, so the row is a blind worker for its whole life, before its review is delivered and after; nothing about a task's state is read to bind it. **Replaces `worker` for every row**: a blind worker is allowed only where a row names it | "its blind task": the task `blind_task_id` names; "its thread": that task's thread |
| `sidecar` | The agent id and start of its token, **on the connection that sent `hello` for them, until that start's close is accounted for** | "its agent" |
| `machine` | A joined machine, `active`, by the id its WebSocket's opening request names ([services.md](services.md) 4.1, 5.1). The id is not a secret | "its agents": agents whose row names that machine |

**An agent's token binds a request made now.** A start's tokens are ended by a later start
of that agent, and by the close of that start when it is accounted for.

**A kept command's apply is a binding of its own** ([services.md](services.md) section 7).
A command that is a row of its machine's command table is authorized as the agent that row
names, as that agent is at the apply (its role, its scope, the states of the row it
calls), whatever became of the token it was given with and whichever start of that agent is
present then. The machine's word for the row is taken ([services.md](services.md) U9). A
command of an agent closed since is refused as any command of a closed agent is.

`access::scope_of` builds a chat scope from the agent's row, for a caller or a recipient
([chat.md](chat.md) section 5). A blind worker's is the thread of the task its row names;
at each binding, `access` reads that task from `work` by `blind_task_id` for its intent and
`thread_root`. The task and thread are fixed for the worker's life.

## 3. Writes of the user and of managers

Agents here are managers.

| # | Operation | Action · canonical target | Allowed | Scope | State required |
|---|---|---|---|---|---|
| W1 | `project add` | project.make · the new project | user | — | — |
| W2 | `project edit` (title, models, machine) | project.edit · the project | user | — | not archived. **The machine: only while the project's manager is closed or stopped**, and the new machine registered and `active`, as W12 asks ([services.md](services.md) 6.5). The same unit empties the manager's `session`; its `machine_id` follows the project's at its next claim ([data.md](data.md) section 2) |
| W3 | `project repo add`, `project repo edit`, `project repo remove` | project.repository · the repository (its project) | user | — | add: the name is free in that project, **is not `.local` and does not end in `.worktrees`**; a remote URL, or a local path with its machine. **The name is not changed afterwards** (the places follow from it). edit of the source, and remove: no line in that repository is open |
| W5 | `project archive` | project.archive · the project | user | — | open |
| W6 | `project start-again` | project.start_manager · the project | user | — | its manager is closed or stopped. **Refused when the project's machine is `removed`**, with the reason, the way out (W2: another machine for the project) and that work not pushed stays on the removed machine ([services.md](services.md) 6.5) |
| W7 | `machine add` | machine.register · the new machine | user | — | The page shows the new machine's id, which the user writes into that machine's configuration file, with the always-on machine's ssh address: that is the join, and no command ([services.md](services.md) section 10) |
| W7a | `machine remove` | machine.remove · the machine | user | — | `active`; **not offered for the always-on machine's own row** ([services.md](services.md) section 10). **One unit** ([services.md](services.md) 6.5): the machine `removed`, and its connection, if any, ended; each of its agents not closed is closed, "its machine was removed"; what waits for such an agent is `moot`, and a message for a role goes back to `unclaimed`; what was `handed` there is `unknown`, and its sender is told; an intent delegated there with no team and a project whose manager runs there are ended as a failed start. Nothing is given to a `removed` machine afterwards, of any kind. A machine joined again is a new machine |
| W8 | `intent add` | intent.make · the new intent in a project | user; manager | its project | project open |
| W9 | `intent edit` (title, goal, brief, size) | intent.edit · the intent | user; manager | its project | draft or delegated |
| W10 | `intent edit --lead-harness/--lead-model` | intent.lead_model · the intent | user; manager | its project | draft |
| W11 | `intent rank` | intent.rank · the intent | user; manager | its project | draft or delegated |
| W12 | `intent delegate --machine` | intent.delegate · the intent and the machine | user; manager | the intent is in its project | draft; the machine registered and active. (Nothing about repositories is checked here: which ones an intent needs is not known yet; T2 refuses a line in a local-path repository of another machine) |
| W13 | `intent start-again` | intent.start_team · the intent | user; manager | its project | delegated; the team is neither `finished` nor `stopped`. user: the team is `failed`, or its teamlead is closed or stopped. **manager: the same, except when the close row of the teamlead's present start (the user's first) is the user's, whatever the team's state**. A request that crosses a finish or a stop is recorded and starts nothing (X1). **Refused when the intent's machine is `removed`**, with the reason, the way out (W15 `intent supersede`, then W12 for the successor) and that work not pushed stays on the removed machine ([services.md](services.md) 6.5) |
| W14 | `intent abandon` | intent.abandon · the intent | user; manager | its project | draft or delegated. A delegated one: a message in the intent's channel to the teamlead, in the same transaction |
| W15 | `intent supersede` | intent.supersede · the old intent and the new one | user; manager | its project | the old one draft or delegated; one transaction abandons it with W14's message and makes its successor with a new id and the same display number. Task numbers in the new intent begin at 1 |
| W16 | `intent split` | intent.make with `split_from` · the new intent, the source | user; manager | its project | the source delegated; the new intent gets a new display number |
| W17 | `intent done` | intent.done · the intent and its team | user; manager | its project | delegated; README section 5.1's conditions |
| W18 | `todo add` (title, text, size), `todo edit`, `todo rank`, `todo archive`, `todo restore` | todo.write · the to-do | user; manager | its project | project open; edit, rank, archive: the to-do `open`; restore: the to-do `archived` (decision 135), back to `open` at the end of the order |
| W18a | `todo start` | todo.start · the to-do, and the new intent in its project | user; manager | its project | the to-do `open`; W8's state. **One transaction**: the intent as W8 makes it, with the to-do's title, text (as the goal) and size; the to-do `started`, naming it; the record card in the project channel (decision 134) |
| W22 | `chat post` (the user, from the page) | chat.post · the place; the one recipient | user | — | the place exists; an intent channel only when delegated; the recipient is in that channel |
| W23 | `chat post` (a manager) | chat.post · the place; the one recipient | manager | the project channel of its project, or an intent channel of its project | as W22. The place is named: a post with none is refused |
| W24 | mark read | chat.mark_read · the place (channel and root) | user | — | — |
| W25 | take back | input.void · the message | user | — | a message written by the user. The same unit decides: taken back while it is unclaimed or waiting; "already handed" otherwise ([delivery.md](delivery.md) section 4.2). The page offers it for a waiting message only (the user's decision 111) |
| W26 | answer a gate | gate.answer · the gate task | user | — | the gate is `waiting` |
| W27 | answer an approval | approval.answer · the approval | user | — | it is `pending` |
| W28 | stop a turn | agent.order_stop · the agent, start, turn | user | — | — (what the writing unit does: [inputs.md](inputs.md) section 2.4) |
| W29 | close an agent | agent.order_close · the agent, start | user | — | Also while the agent is `starting`: the close waits as a delivery, is handed when the start binds, first in what is owed, and the sidecar closes at once; if the launch fails the machine service carries it out ([delivery.md](delivery.md) section 9; the user's decision 86; no refusal, and the page does not disable Close) |
| W30 | end leftover processes | process.order_sweep · the machine and the named processes | user | — | the list is not empty; carried out by O4 |
| W32 | attach a file to a post | attachment.add · the message being posted | user; manager | as W22, W23 | in the post's transaction |
| W33 | `harness detect` ("detect again") | harness.detect · a machine | user | — | the machine registered; carried out by O5 |
| W34 | `harness check` (the behaviour test) | harness.check · a machine and a harness | user | — | that harness is installed there; carried out by O5 |

## 4. The one local command

What only the user may do is done on the page. One command is run on a machine:

| # | Operation | Action · canonical target | Allowed | State required |
|---|---|---|---|---|
| A1 | `workriver account password` | account.password · the account | any process of that account on the always-on machine ([services.md](services.md) 4.2, U9) | asked of the data service on its own listener on `127.0.0.1`; **that route is on that listener only, never on the page's**. It opens no file itself. It makes the account, or sets its password; every session ends |

## 5. Writes of a team

"Team working" means `team.state = working`, checked in the same transaction: **every
operation that adds work, agents or turns is fenced by it.**

| # | Operation | Action · canonical target | Allowed | Scope | State required |
|---|---|---|---|---|---|
| T1 | `team finish` | team.finish · the team | teamlead | its intent | working; README section 5.2's conditions |
| T2 | `line add`, `line edit` | line.write · the line, and the repository it names | teamlead | its intent; the repository is of that intent's project | team working; the repository `active`; **a local-path repository: only when the intent's machine is its machine**. The repository of a line is not changed after it is made. **The branch, when written: not its base; `feat/`, `fix/`, `chore/` or `spike/` and a name** (README section 5.3; the refusal says how to name it) |
| T3 | `line close`, `line drop` | line.end · the line | teamlead | its intent | team working; the line open; close: a handoff text |
| T4 | `line reopen` | line.reopen · the line | teamlead | its intent | team working; the line closed |
| T5 | `task add`, `task edit` | task.write · the task | teamlead | its intent | team working. `task.blind` is set at `task add` and cannot be edited. A blind review is made with no agent: its worker is T6a's |
| T6 | `task assign TASK AGENT` | task.assign · the task and the agent | teamlead | both in its intent | team working; the agent not closed; the task `todo` or `doing`; **neither is blind: a blind review is refused here (T6a makes its worker), and so is an agent that is a blind worker (it has its one task)** |
| T6a | `task assign TASK --new NAME --harness H [--model M] [--dir D]` | task.assign_new · the blind review, and the new agent in its intent | teamlead | its intent | team working; **the task is a blind review** (any other task is refused: its agent is started by T14 and given the task by T6), `todo` or `doing`; **the harness is installed on the intent's machine** (else refused with the list of what is); the name free, as for T14. The task has no `agent_id`: once assigned, it keeps that worker even if the worker is closed. **One unit**: the agent's row, `role = worker`, `starting`, `blind_task_id` this task; the task's `agent_id`; the reply "assigned to you" in the task's thread. The spawn is X25's and X11 settles it, as for every claim. To change reviewers, the teamlead drops the task, makes a new blind review with its own thread and runs T6a on that review |
| T7 | `task drop` | task.drop · the task | teamlead | its intent | team working; not delivered |
| T8 | `task start` | task.start · the task | worker: its task. blind worker: its blind task. **teamlead: any task of its intent that is its own or unassigned, never a blind review** | as said | team working; the task `todo` |
| T9 | `task deliver` | task.deliver · the task | worker: its task. blind worker: its blind task. **teamlead: a task of its intent whose `agent_id` it is** | as said | team working (a closed teamlead does not change that: its workers deliver what they hold); `doing`; a note; a review: its findings and the commit |
| T10 | `evidence add`, `note add` | task.annotate · the task | worker: its task. blind worker: its blind task, also after it delivered. teamlead: any task of its intent | as said | not dropped |
| T11 | `finding decide` | finding.decide · the finding | teamlead | the finding's task is in its intent | `open` |
| T12 | `merge request` | merge.request · the line | teamlead | its intent | team working; the line closed; **the line names a repository**; **its branch is not `spike/…`** (a spike is never merged) |
| T13 | `merge withdraw` | merge.withdraw · the merge request | teamlead | its intent | `requested`; no result |
| T13a | `merge done --sha --how`, `merge failed --note` | merge.result · the merge request | teamlead | its intent | team working; the request `requested`, with no result yet. Writes `merge_result` and a message in the intent's channel to the manager, in one transaction. The teamlead may have a worker do the merge; the teamlead records it |
| T14 | `agent start` | agent.start_worker · the new agent in its intent | teamlead | its intent | team working; **the harness is installed on the intent's machine** (else refused with the list of what is); the name free. It assigns no task: that is T6. It makes no blind worker and has no option for one: that is T6a |
| T15 | `agent stop --generation --turn` | agent.stop · the agent, start, turn | teamlead | a worker of its intent | — |
| T16 | `agent close --generation` | agent.close · the agent, start | teamlead | a worker of its intent, including a blind worker | that start; accepted while `starting`, as W29. A blind worker lives past delivery until closed by the teamlead, the user (W29) or a stopping team (X2) |
| T17 | `agent resume` | agent.resume · the agent | teamlead | a worker of its intent | **team working**; the agent `stopped` (known dead, never `lost`); no close written for it |
| T18 | `chat post` | chat.post · the place; the one recipient | teamlead; worker | its intent's channel and its threads | the recipient is the user, the manager, the teamlead or an agent of that intent. The place is named, as W23 |
| T19 | `chat post` | chat.post · the place; the one recipient | blind worker | **its thread only**, before its delivery and after | the recipient is the teamlead, or none |
| T20 | attach a file to a post | attachment.add · the message being posted | teamlead; worker; blind worker | as T18, T19 | in the post's transaction |

## 6. Reads

A read resolves its target in one read snapshot and returns only the columns named.

| # | Read | Target · what is returned | Allowed | Scope |
|---|---|---|---|---|
| R1 | The sidebar | Open projects; intents under way (drafts too) with state, machine, size, needs-you and unread counts | user | — |
| R2 | A project | Title, state, model settings | user; manager | its project |
| R2a | A project's repositories | Each one's name, source kind, source, its machine for a local path, state | user; manager; teamlead; worker | its project / the project of its intent (blind worker: refused) |
| R3 | Machines, harnesses and quota | Name, state, version, `machine_harness` rows | user; manager; teamlead; worker | — (blind worker: refused) |
| R4 | An intent | The `intent` row. A teamlead also: the row of the intent it supersedes or was split from | user; manager; teamlead; worker | its project / its intent |
| R5 | A team | The `team` row | user; manager; teamlead; worker | its project / its intent |
| R6 | Lines of an intent; one line | The `line` rows; the handoff message's id | user; manager; teamlead; worker | its project / its intent |
| R7 | Tasks of an intent; one task | Text, state, agent, models, the delivery note's text, evidence, findings, dependencies, thread root | user; manager; teamlead; worker | its project / its intent |
| R8 | Its blind task | That task's text, state and thread root; the findings and evidence it wrote itself. **Tasks it depends on, the task it reviews, the finding that caused it, and anything a card refers to: the id only** (the id is returned, never left out). A list returns that one task | blind worker | its blind task |
| R9 | A merge request and its result | `merge_request`, `merge_result`, each with its repository, and what the request shows | user; manager; teamlead; worker | its project / its intent |
| R10 | An approval's summary | The `approval` row and its answers' deliveries | user; manager; teamlead; worker; blind worker | manager: an agent of its project; teamlead: an agent of its intent; any agent: an approval it raised |
| R11 | An approval's full request | The request's text, from the agent's output at the data service ([services.md](services.md) 6.4); "not arrived yet" until its row has come (8.1) | user | — |
| R12 | An agent's state | The `agent` row | user; manager; teamlead; worker | its project / its intent |
| R13 | An agent's output | Pages of its output at the data service, after the position the reader has (its file and `seq`, [services.md](services.md) 8.1). A row's `raw` is answered by the agent's machine (O6), while it can be reached | user; teamlead | teamlead: a worker of its intent |
| R14 | A channel or thread, one page; one message whole | [chat.md](chat.md) section 4, within the scope of its section 5 | user; manager; teamlead; worker; blind worker | chat.md section 5 |
| R15 | Unread counts, and which messages those are, in pages; each is then read by R14 | Per channel | user | — |
| R16 | An attachment: its row, its bytes | The row; the bytes, kept at the data service ([services.md](services.md) 6.4) | whoever may read **its message** (R14) | The hash alone is refused; the same bytes under another message need that message's right |
| R17 | A code diff | For a line or a commit of it, **in that line's repository**, computed by the machine that holds the checkout (O6) | user; teamlead; worker | its intent (blind worker: refused; **a manager: refused, it never touches code**) |
| R18 | `workriver brief` | The caller's own brief ([runtime.md](runtime.md) section 7). **It includes, and this row grants, exactly:** for a teamlead, the handoff message of the intent it supersedes or was split from (that one message, not that channel); for a worker, the delivery notes of the tasks its task comes after (those messages). A blind worker's: its task and its thread only | manager; teamlead; worker; blind worker | itself |
| R19 | Leftover processes | Per machine: process, start, the agent its marker names, kind; answered by that machine (O6) | user; teamlead | teamlead: those whose marker names an agent of its intent |
| R20 | Machine load | Samples and alerts, answered by that machine (O6) | user; manager | — |
| R21 | To-dos | The project's `open` `todo` rows in rank order; its `archived` rows, newest first, and their count (decision 135); each list whole ([services.md](services.md) U8); one `todo` row in any state | user; manager | its project |
| R22 | Change notices | The kind of what changed, for the page ([services.md](services.md) 4.3) | user | — (agents: refused) |
| R23 | `workriver guide` | The embedded guides | any authenticated principal | — |
| R24 | What became of an input | The input row and its delivery (a gate answer, a sweep: its receipt), as the five words; for a waiting message its place in the line and how long it has waited; for an agent, that it is held at an unconfirmed message and how many wait behind it | user | — |
| R25 | `workriver kept` | The caller's own kept commands: the rows of its machine's command table of the agent whose token it is asked with, each with its outcome; answered by that machine service ([services.md](services.md) section 7) | manager; teamlead; worker; blind worker | itself |

An agent has no read of "its pending messages": it is prompted; it does not poll.

A read that a machine answers (O6) fails with "the machine is cut off" while it is
([services.md](services.md) 6.3).

## 7. Sidecar notices, machines, reactions

### 7.1 Sidecar notices

A sidecar's frames reach the data service through its machine service, up that machine's
WebSocket, in the order they happened there ([services.md](services.md) 4.1). Every notice
is authorized as `sidecar(agent, start)` and is **dropped, with a log line, unless all
hold**: it came on the connection that sent `hello` for that agent and start, **and that
connection is the one bound now** (a later `hello` for the same agent and start takes the
binding); that start is the agent's present one; its close has not been accounted for.
Both tokens end when the close is accounted for. **What each notice may then change, and
what it must match first (its turn, the row's state), is the table of
[runtime.md](runtime.md) section 12.3**: a notice of an earlier turn, or a repeated one,
does not move the row. Evidence is accepted for a delivery only when it names that
delivery's action id, or is the only action issued for that exact target
([delivery.md](delivery.md) section 5). **A delivery's state is written only by the data
service, only by a row of delivery.md section 4, and a sidecar's notice can move only a
delivery handed to its own start.** Each write is made by the reaction named, in one
transaction.

| # | Notice | Target | Written by |
|---|---|---|---|
| S1 | `hello` | Its agent | X18 binds the connection. Every running row takes the state and turn as S2 allows. A row `starting` stays so. X19 for the pending set. X8 hands a waiting close of that start in the same unit. Publish `owed`: what was handed to this start and has not ended, close first |
| S2 | `state`, `quota`, `compacted` | Its agent | X11 for a starting harness's first up report or launch failure; otherwise X18 for `agent.state`, `turn`, `quota_until`, `runs_model`; `machine_harness` quota; X9 for the message |
| S3 | `pending` added | A request of its agent | X19: opens an `approval` row. A request of a turn that was running when the team ended is opened too. X9 for the message to the user |
| S4 | `pending` settled | A request of its agent | X19: `approval.settled`; X7 for the answer it is evidence for |
| S5 | `take` | Its agent's waiting deliveries | X8: at most one, `waiting` to `handed`; then `ask` |
| S5a | `outcome` of an action (for a prompt its echo); `used` | An action of its agent | X7: the delivery of that action id |
| S6 | `turn_ended` | A turn of its agent | X18: `agent.turn`; `sign_in_expired_at`, set by an end with `why: sign_in_expired` and emptied by an end with `how: finished` and no `why`, on every agent of that machine and harness, closed ones too; an end with `why: failed` does neither ([runtime.md](runtime.md) section 6); nothing of a delivery |
| S7 | `closed` | Its agent | X7: every close delivery of that start takes effect. X18: `agent.closed`, `close_outcome`, once per start (an earlier start's outcome in the row does not count); **its tokens end**; X16 |
| S8 | `notice`, `head` | Its agent | X9: a message for a classifier's refusal; the page is told the output grew |

### 7.2 A machine ([services.md](services.md) 4.1)

Authorized as `machine(id)`. What a machine passes on is authorized by what it carries: a
sidecar's frame by the sidecar's token (7.1), an agent's command by the agent's token or,
kept, by its row (section 2). The machine's id makes neither. A `removed` machine is given
nothing and nothing of it is taken ([services.md](services.md) 6.5).

**When its WebSocket is lost** (30 s with no heartbeat, or a new one opened), the sidecar
bindings it carried are gone and an agent whose sidecar had one is `lost`; no other row
changes ([services.md](services.md) 5.3, 6.3).

What a machine sends:

| # | Call | Allowed | State required | Effect |
|---|---|---|---|---|
| M0 | The heartbeat: the WebSocket's own ping and pong | either end | — | None |
| M1 | Open the WebSocket: the machine's id; the identity of this start of its machine service; the starts of before whose sidecar it could not end | the machine | `active` | It is the machine's bound connection; one bound before is ended in the same unit, with everything an end does. **Another identity than the one last handled for that machine**: one unit records the new identity and the death of each start of that machine that had a sidecar (its row bound, `lost` or `starting`), but those the request names, by the one function that records every death ([runtime.md](runtime.md) 12.4); **in that unit, the new start of each worker among those deaths that X10's conditions allow is claimed**. Then O3 for each agent of the machine not shown closed, and every order owed ([services.md](services.md) 5.3) |
| M2 | A sidecar's frame, passed on | the machine | — | Section 7.1, as the sidecar's token says |
| M3 | That a sidecar's connection to the machine service ended | the machine | — | X18, by [runtime.md](runtime.md) 12.3: the binding is gone. The row is found by agent and start; one for a start the row has left changes nothing |
| M4 | A start looked at: running, ended or not known; while it launches, the time left | the machine | — | X18 and X11, by runtime.md 12.3. The row is found by agent and start; one for a start the row has left changes nothing |
| M5 | The harnesses found | the machine | — | X13 |
| M6 | An agent's command | the machine | — | The row of sections 3 to 6 that it is, as that agent. Kept (with the command table's identity and its `seq`): applied once, in `seq` order, in a unit that also moves the position and writes the outcome beside it; asked again for the command at the position, that outcome. A kept command refused: its agent is told by one notice ([services.md](services.md) section 7) |
| M7 | A page of output | the machine | — | Kept by agent and file, appended in one transaction that moves the output's position ([services.md](services.md) 8.1) |
| M8 | What came of an order | the machine | — | By the order's row below, found by the order's id |
| M9 | The answer to a read | the machine | — | The reader's answer (O6), found by the read's id |

What a machine is given (S4). An order is owed from the commit of the unit that makes it,
is given on that machine's bound connection only, again at every connection while it is
owed, and is acted on there once per id ([services.md](services.md) 6.2):

| # | Order | Owed from | Its id | What comes back |
|---|---|---|---|---|
| O1 | Start a sidecar for an agent | The agent's row `starting` at a start number, with the tokens issued in that unit (X25) | The agent and the start number: started at most once | That it was spawned or could not be (X11). Then M4 and the sidecar's `hello` |
| O2 | End a sidecar | A launch past its deadline ([runtime.md](runtime.md) 12.2) | The start's | That it ended; or that it cannot be done now |
| O2a | End what a dead start left: the sweep of its marker | A close `handed` to a start whose sidecar is dead ([delivery.md](delivery.md) rows 18, 18a, section 9) | The close's action id | `Swept`: per process ended, alive, not verifiable; the close's outcome is recorded from it (X7) |
| O3 | Look at a start | At a connection's opening: an agent not closed whose start has no binding | None | M4. It is not this order's answer: the machine service sends the same by itself when something changes |
| O4 | A sweep of leftover processes | W30 | The order's | Per process: ended, alive, not verifiable (`order_receipt`) |
| O5 | Detect harnesses; the behaviour test | W33, W34 | None | What was found (X13, X22) |
| O6 | A read: a line's diff (R17), at that repository's place there; a row's `raw` (R13); the machine's processes and leftovers (R19); its load (R20) | The request, its reader authorized by that row first | A request id | M9, or that it failed |

### 7.3 Reactions

Each calls its own module's write, reads the present state, and is safe to run again
([code.md](code.md) section 2).

| # | Reaction | Target | State required | May write |
|---|---|---|---|---|
| X1 | Start a team | A delegated intent, on the machine it was delegated to | Also at the data service's start. No team, or `start_try` above `team.tried`; **if the teamlead was closed by the user, the request is the user's** (W13; closed by the user: the close row of its present start, the user's first, [runtime.md](runtime.md) section 12.4). **Never a `finished` or `stopped` team. While the teamlead's row is `starting`: only `team.tried` is taken up, no new claim. While a close of the teamlead is owed, or its row is `lost`: nothing, and `team.tried` is left**. A request that may not start the team is taken up: `tried` reaches it and nothing is claimed | `team`; the teamlead's `agent` row as `starting`. The spawn is X25's |
| X2 | Stop a team | A live team whose intent is abandoned. **And a `stopped` team with an agent not `closed`** | The second also at the data service's start | The first: `team.stopped`, nothing else. The second: nothing of `work`; each such agent is closed through `agents`. Run again: only those still not closed |
| X3 | Close a finished team's teamlead | A `finished` team's teamlead | Idle, **none of its requests pending, and no delivery waiting or in progress for it** (a close would make what waits for it `moot`: [delivery.md](delivery.md) section 7) (the card of a denial under `auto` is pending for at most its 1 minute, [sidecar.md](sidecar.md) section 5.5) | The agent closed |
| X5 | Write what is sent to an agent | A message, an answer, a stop or a close, in the unit that writes it | **Nothing about any agent's state is read** | Its `delivery` row with its written number: `waiting`, `unclaimed`, `moot` or `taken_back` ([delivery.md](delivery.md) rows 1 to 4, 6a, 6c). A close: its row is the record that it was asked; row 9 for what waits for that agent. A gate answer and a sweep have a receipt instead (`gate_receipt`, `order_receipt`), a gate also its task and its message |
| X6 | Tell a sidecar | An agent whose sidecar is connected | After the unit: `owed` at each `hello` (what was handed to this sidecar and has not ended, close first); `more` after a delivery became `waiting` for it; `ask` after X8 committed `handed`. By the dispatch, a step of the data service's one consumer; sent to that agent's connection and to no other ([runtime.md](runtime.md) section 12.1). A sweep is the machine service's own | Nothing; sends to the sidecar and does not wait |
| X7 | Write what a report gives | A delivery `handed` to a sidecar: on that sidecar's `outcome`, `used` or `closed` notice; or, when that sidecar is gone (known dead, or replaced by a new start), `unknown`. Nothing is judged from the rows a dead start wrote in the agent's file: not what became of a thing handed to it, not which processes it left. The file is the agent's: rows not yet sent are sent, and the next start goes on writing it. `harness.json` and `launch.json` are records of processes and are read as before. For a dead sidecar's close, the data service commits `handed` itself, the machine service ends what was left, and its report supplies the outcome (runtime.md §12.2; rows 18, 18a). **Also an `unknown`, to `effect` only, on evidence of done that names it, reported later by the sidecar it was handed to (row 25)** | — | That delivery, by [delivery.md](delivery.md) rows 12 to 25; for an answer, its request's settlement; for a close, the agent's row; **for a delivery the user or an agent sent that did not get through, one system message to its sender in the same unit (row 24)** |
| X8 | Hand one delivery | The waiting delivery of an agent with the smallest order number, then written number, that fits | **Only on that agent's sidecar's `take`, on the bound connection of its present start** (and, for a waiting close, at the binding). Three things, as [delivery.md](delivery.md) B5 has them. No other attempt of its kind on its object is in progress, from the data service's own rows: no other message of that agent `handed`, no other answer to that request, stop of that turn or close of that start `handed`. It fits what the `take` says: a close always; a stop whose turn is the `take`'s; an answer whose request is in its `open`; a message when it says `free`.  **The unit reads the thing's `void_at` first: taken back, it is `taken_back` and not handed.** **The data service reads no agent state to hand a delivery and waits for none.** Scope, a close of the agent and the team were checked when it was written (X5) | `handed`, committed before X6 sends `ask` |
| X9 | Post a message for a record | The record just written | In that record's transaction, by the reaction or command that writes the record | `message` |
| X10 | Recover an agent | A manager or teamlead whose process died: its row is `stopped`, never `lost`. **A worker ended by its machine service's restart is not this row's**: its new start is claimed in the unit that records the deaths (M1), for each such worker this row's conditions allow ([services.md](services.md) 5.3) | The team working (a manager: its project open); **no close of it was written**. What was handed to the dead sidecar is `unknown` already (X7) and holds nothing up. Leave a teamlead whose last start failed (`team.fail_reason` set) to `intent start-again`. A manager whose launch failed waits for `project start-again` | The agent's row, a new start |
| X11 | Complete or fail a launch | An agent row `starting` for a start | Still `starting` for that start. The first `hello` only binds and gets `owed`. A close in it is carried out before starting a harness. Otherwise the first report that the harness is up completes the launch no close reached with its session, model and version. A spawn failure, `state stopped` or the present child's exit before that report fails the launch. On success the agent takes the reported running state and turn. For a teamlead, change the team to `working` only if it is still `starting`. On failure the agent is `stopped`, and for a teamlead, **when the team is `starting`**, `team.failed` with the reason; **a `working` team stays `working`, with the reason in `team.fail_reason`** (shown as Stuck). **A `hello` for a start with a close owed is bound and answered with what is owed, the close; one for a start the row has left is refused** | The agent's row; the team's row |
| X12 | Start and stop managers | Each open project, on the machine its `machine` field names ([services.md](services.md) U23) | A project's manager is started when **no start of it was ever claimed, or `project.start_try` is above its row's `launch_try`** (the request last taken up: at a claim, and when the user's close is written). One whose process died is X10's. A closed manager gets its new start only once its close is accounted for ([runtime.md](runtime.md) section 12.4). Closed when the project is archived (a close of workriver's) | The manager's `agent` row |
| X13 | Record the harnesses found | A machine | Its machine service's report (M5), by itself or for O5 | `machine_harness` |
| X14 | Send an idle reminder | An idle agent, per [runtime.md](runtime.md) section 6 | Not already sent for this idle period; still idle since then, no `sign_in_expired_at`, no close written, its team not `stopped`, not waiting on the user: all in the writing unit | `reminder`; a message |
| X16 | Mark requests gone | The approvals of an agent that closed or changed start | — | `approval.settled`, `gone` |
| X17 | Make a gate wait | A gate `todo` whose predecessors are all delivered; a gate with a dropped predecessor | The intent delegated and its team `working`, checked in the transaction that writes | `task.state = waiting` and its message to the user; for a dropped predecessor nothing is written: the read shows "its predecessor was dropped" |
| X18 | Record a sidecar's notice | Its agent (S1, S2, S6, S7; M3, M4) | The conditions of 7.1 and the notice's row of [runtime.md](runtime.md) section 12.3, checked in the writing unit. **By the data service's one consumer, each connection's notices in the order they came; nothing else writes what a sidecar says is so** | `agent`; `machine_harness` quota; the tokens' end |
| X19 | Open or settle an approval | A request of an agent (S3, S4), or the pending set in its hello (S1) | The conditions of 7.1 | `approval` |
| X22 | Record a behaviour test | A machine's harness (O5) | — | `machine_harness`: `passed_version`, `check_result`, `check_summary`, `checked_at` |
| X23 | Carry out a teamlead's stop or close | The agent, start (and turn) of T15, T16 | The same exact-target checks as X5. **The delivery row is written in the command's own unit (`origin` `local`, order number 200 or 100, its written number), a close's row being all that says it was asked, and the command answers from it at once: in its own unit, without waiting for any delivery** ([runtime.md](runtime.md) section 12.6). While its machine is cut off the command is kept like any other ([services.md](services.md) section 7); X6 sends `more` | A `delivery` of kind `stop` or `close` (a close's row is the record that it was asked); row 9 for what waits for a closed agent |
| X25 | Order a claimed launch | An agent row `starting` for a start | Its team, if any, is not `stopped` (X2 closes its agents), and no close of that start was written (its close row), **checked with the row in the unit that issues the start's tokens, the last before the order**. O1 is owed from that unit, and the machine starts at most one sidecar per agent and start number. A close or a team stop committed after that unit reaches the sidecar with its first `owed`, and it starts no harness | The tokens; O1. X11 settles it |

## 8. Test cases beyond one per row

- **Substitution**: a worker reads R7 with a task id of another intent; R16 with a hash it
  knows from another message; R9 with a merge request of another intent; W25 for an input on
  a different target; T15 with a worker of another intent.
- **Old start and old connection**: a token of start G after G+1 began; a command kept
  under G and applied after G+1 began (applied, as its agent is then); a command kept by an
  agent closed since (refused); a sidecar notice of G; a notice on a connection that did not
  send `hello` for that agent; a `pending` notice after that start's close was accounted
  for; T16 naming G.
- **Taking, handing and late notices** ([runtime.md](runtime.md) section 12;
  [delivery.md](delivery.md) section 4): a `take` that says not free (no message handed;
  a stop, an answer and a close still are); a `take` on a connection that is not the
  bound one (dropped); a second message while one is `handed` (not handed);
  a close written while messages wait (all `moot` in that unit, a role's back to
  `unclaimed`; nothing handed after it); a close written while a prompt is being
  written, and in the middle of a turn (at once; nothing written after it); a stop and a
  close asked while an earlier delivery has no outcome (the command answers at once);
  the data service killed between `handed` and `ask` (the same sidecar; given in the next
  `owed`; one write); a delivery given again in `owed` after the data service restarted
  while its confirmation is pending (one write and one outcome); the machine service
  killed between `handed` and `ask` (every sidecar of before ended by KILL; the delivery
  `unknown`, its sender told; each agent that may be started is started once; kept
  commands applied); a store fault applying an outcome (drop the binding, reconnect,
  settle); a delivery written with no sidecar connected (`waiting`, shown "not delivered";
  handed at the first `take`); a notice of start G for a delivery handed to G+1 (refused);
  an order number in a request (ignored: the writing unit computes it); a notice put in
  the channel by the connection's thread while another is applied (applied in order); a
  `hello` arriving while a lost connection is observed (the row is never left `lost` with
  a sidecar bound); a replaced connection's end and an old child's exit (neither changes
  the row); a first `hello` with no close written (still `starting` until the harness
  reports that it is up); a team stopped between X25's unit and the child's start (the
  sidecar starts no harness), and between a message's writing and its `take` (`moot`, no
  prompt); the end of turn 1, and `idle` of turn 1, after turn 2 began (the row stays
  `working`, 2); a liveness check across a reconnect with a turn running (never `idle`);
  `not known` in a look at a connection's opening (`lost`, no new start); a message
  written while unreachable, the harness then starting a turn by itself (the `take` says
  not free; no prompt until that turn ends, then one); a close written while the present
  start's close is not accounted for, then a start again (no second start beside the
  first; the start not used up); the user's close after a close of workriver's (the
  user's governs: the manager is not started again); `closed` of start 2 with start 1's
  outcome in the row (recorded); a teamlead's stop with the data service killed after its
  unit (found again, one interrupt).
- **The command line is never the user**: a command with no agent's token, or with one
  refused, acts as nobody.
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
- **The user is not everything**: the user calling T1–T20; the user reading R18.
- **Machines**: a machine calling a route of sections 3 to 6 as itself; a call of a
  `removed` machine; an order owed to a machine that is then removed (never given); a
  second WebSocket of one machine (the first ended, its bindings gone); M1 with the same
  identity (nothing restarted) and with another (the deaths recorded, but those named, and
  each worker X10's conditions allow claimed in that unit); an
  order given again after a reconnect (acted on once); `project start-again` and `intent
  start-again` for a removed machine (refused, with the way out); W2 changing the machine
  while the manager runs (refused).
