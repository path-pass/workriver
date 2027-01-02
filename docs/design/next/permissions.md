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
   calls of section 7.2. Neither can call a route of sections 3 to 6. A sidecar's token is
   read once, when its connection opens; each frame after that is judged by the agent's row
   (its start, its close: 7.1), and the token is not read again. Under X25, the same order
   carries the same two tokens. Neither is issued again
   for that start. A connection of a start the row has left, or closed, is judged by
   the row.
8. **A reaction calls its own module's write**; it is not authorized at run time. Section
   7.3 describes what each does, on what target, each row with its test.
9. **A command is an alias of its row.** `chat read` and reading a channel on the page are
   R14; `task show` and `task list` are R7 (R8 for a blind worker); `agent show` and
   `agent list` are R12; `agent read` is R13. The same target, the same state, the same
   columns returned. Spellings of a route are not listed.
10. **Signing in to the page is not a row.** It is the authentication layer: the user signs
    in with the account's password and gets the page's session ([services.md](services.md)
    4.2). It touches no domain object. **The user, 2026-12-12 («a»): this is built before
    the cutover; the standing token, the one-time codes and their exchange are removed**
    (section 1.1).
11. **A response is authorized part by part, never as a route** ([page.md](page.md) 21.2
    rule 1). A response is a base, read by one row, and named additions, each read by a row of
    its own. A caller who may not read the base is refused; one who may gets the base and
    exactly the additions its principal may read, and an addition it may not read is absent
    from the answer, never a refusal of the whole.

### 1.1 What the rules guard, and the user's decisions of 2026-12-12 and 2026-12-13

Each is the user's, with its date; the user's words are in «». Where another file holds
the detail, it is named.

- **The boundary (2026-12-12, «a，那个是harness该做的»).** workriver keeps an agent from
  acting as the user **through workriver's own ways: its API and its command line**. Every
  row of this file is a test case. **The exception (manager):** A1 is open to any process of the account on the always-on machine, an agent's included, and to every joined machine through its link (U9). Workriver does not separate them.
  workriver does **not** defend against
  an agent of the user's own account that reads or writes workriver's files directly: the
  database, an agent's file, a token where a process of the account can read it.
  Isolating an agent from the account it runs under is the harness's work (its sandbox),
  not workriver's. So nothing is built against it, and a finding that needs a process of
  the account to read or write those files is outside these rules. What that leaves, as
  facts: the tokens of an agent and of its sidecar are in their processes' environments,
  which the account can read; a process that holds a sidecar's token can send a later
  `hello` and take the binding (7.1), and then state an entry `effect`, state `closed`, or
  move the position, with nothing having reached the harness.
  Anything that reaches the page's port can keep sign-in busy, but the password
  command is never queued behind it, and stopping the flood is up to the machine
  owner.
- **A Claude agent goes on reading the settings and hooks of the folder it works in**
  (2026-12-12, «a»), as it does today. workriver fixes no settings sources for it
  ([sidecar.md](sidecar.md) 5B.5, item 12).
- **A system message is a fixed sentence and carries no text an agent wrote**
  (2026-12-13, «a»). The message for an approval says only that one waits; the command
  asked for is drawn by the page from the approval's row, which the message names
  ([chat.md](chat.md) section 7). It holds for every system message: what a harness or a
  sidecar said (a reason, a start error, a request's summary) stays in its row and is not
  put into a sentence signed by workriver. Two exceptions, each after a fixed attribution:
  the user's own note (to a gate, a task or a finding), and the text of a schedule's run as
  stored, which the user wrote, or was shown whole and accepted.
- **A role that is closed is not written the system's "an agent stopped" notices of
  that time** (2026-12-12, «a»): none is written to a manager or a teamlead while it is
  closed, by one check where the system writes that notice. The decision names those
  notices only; the others about an agent (closed, started again, quota, could not start)
  are written and wait as built, and whether they follow is open, not the user's word
  ([chat.md](chat.md) section 7). At its
  next start its brief lists each of its agents with its present state. Messages of the
  user and of agents still wait for it ([delivery.md](delivery.md) section 8, decision
  171). Its test: a teamlead closed while thirty workers stop gets none of those notices,
  and its brief shows all thirty stopped ([chat.md](chat.md) section 7).
- **Sign-in by the account's password, with stored sessions, is built before the cutover**
  (2026-12-12, «a»): rule 10 and section 2's `user` as written. The standing token and its
  file, the one-time codes and their exchange are removed in the same change, so that
  there is one way in ([services.md](services.md) 4.2).
- **The left column's twelve words for an intent's state are all built before the
  cutover** (2026-12-12, «a»), computed by the data service ([README.md](README.md)
  section 5.2).
- **The day of the cutover** (2026-12-12): the old system is wound down first («a»), and
  the new one uses the same data directory, after the user moved the old system's files
  away by hand («b，旧文件手动放到其他backup的地方»). **Several machines (N5) are built
  before the cutover** («一起做完»). All three: [services.md](services.md) section 11.4.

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

**What holds "the connection that sent `hello`"** is the data service's one table of
bindings (7.1): a frame is applied only when its connection is the one bound to its agent
now. The check at the entry reads the token and the agent's row and knows nothing of the
connection; no flag of a connection stands for it.

**An agent's token binds a request made now.** A start's tokens end when its launch
fails (X11), when its close is accounted for, when a later start is claimed or when
the machine service starts again and names this start as one it could not end (M1).

**The machine's agent entry (L3).** Besides the sidecar upgrade
(`GET /api/sidecar`), the machine's listener admits in both builds only
the reads below and the 46 writes listed here. The shared check requires a single loopback
`Host`, one bearer and a request target without an authority. Reads take
no body and writes take no query. The machine identifies the sender by
the current child's agent token in memory. A sidecar token or a page session
grants no agent request.

**A read through the machine.** The machine answers `GET /api/kept`
and `GET /api/kept/{seq}` itself ([R25](#6-reads)). For other reads
the machine checks
the bearer and local host and passes the token on one connection to
`/api/v1/read` on the data service's socket. The data service
requires an agent credential and uses the same handlers and permissions
as at the ordinary entry, including the blind worker's scope. The shared
GET routes are one task, one intent, its tasks, a project's intents or
to-dos, one to-do, agents, one agent, its output, chat, message beginnings
and one whole message, and the caller's brief (R18). No page session works at this entry.

**A kept command's apply is a binding of its own (L3)** ([services.md](services.md) section 7).
M1 binds the table without exchanging command numbers. M6 checks the
number and mark and reports a mismatch without repairing it
([machines.md](machines.md) 3.3). A command in that table is authorized as the agent its row
names, as that agent is at the apply (its role, its scope, the states of the row it
calls), whatever became of the token it was given with and whichever start of that agent is
present then. The machine's word for the row is taken ([services.md](services.md) U9). A
command of an agent closed since is refused as any command of a closed agent is.

Only the machine socket can supply this binding. The server checks the
agent's machine before dispatch, in the write and before giving an earlier
answer. The handler receives the command in a request extension made by
the server. No ordinary header or parameter can supply it. M6 cannot bind
the user. It shares 46 POST routes with the ordinary listener. Each uses
the scope and state checks of its row in sections 3 and 5.
The ordinary listener still takes an agent's token on these routes,
unkept and outside the machine's order; the agent's command line never
uses it (agents-cli.md 4).

| Writes through M6 | Who may write | Rows |
|---|---|---|
| Intent add, edit, lead model, rank, delegate, start again, abandon, supersede, split, done | Project manager | W8–W17 |
| To-do add, edit, rank, archive, restore, start | Project manager | W18, W18a |
| Suggest a change of the project's rules | Project manager | W2c |
| Suggest a schedule | Project manager | W43 |
| Finish the team and hand off | Teamlead | T1 |
| Line add, edit, close, reopen | Teamlead | T2–T4 |
| End a line, with a reason | Teamlead; the user | T3, W41 |
| Task add, edit, assign, assign a new blind reviewer | Teamlead | T5, T6, T6a |
| Put a gate before a task | Teamlead; the worker on that task | T5a |
| Drop a task, with a reason | Teamlead; the user; a gate put before a task, also the worker that put it | T7, W38, T7a |
| Add to what a task asks, or to a finding | As T10 allows; the user | T10, W39 |
| Link a commit to a task, or take the link back | Teamlead; the worker on that task; the user | T21, W40 |
| Task start, deliver, add evidence, add a note | Teamlead, worker or blind worker, each on the tasks its row allows | T8–T10 |
| Decide a finding | Teamlead; the user, also one already decided | T11, W36 |
| Have findings that were put off done together, or drop them | The user | W37 |
| Request a merge, withdraw it, report success or failure | Teamlead | T12, T13, T13a |
| Start a worker, stop a turn, close, resume | Teamlead | T14–T17 |
| Post a message with or without files | Manager in its project, teamlead or worker in its intent, blind worker in its task thread | W23, W32, T18–T20 |
| Ask the user, settle what it asked | Manager, teamlead or worker, never a blind one | W23a, W23b, T18a, T18b |

The shared stop and close handlers take T15 and T16 for an agent.
W28 and W29 need the user. User-only routes, including mark read and
take back, are absent from M6.

`access::scope_of` builds a chat scope from the agent's row, for a caller or a recipient
([chat.md](chat.md) section 5). A blind worker's is the thread of the task its row names;
at each binding, `access` reads that task from `work` by `blind_task_id` for its intent and
`thread_root`. The task and thread are fixed for the worker's life.

## 3. Writes of the user and of managers

Agents here are managers.

| # | Operation | Action · canonical target | Allowed | Scope | State required |
|---|---|---|---|---|---|
| W1 | `project add` | project.make · the new project | user | — | —. The same unit makes its manager's agent row, `closed` with start number 0 ([data.md](data.md) 6.1) |
| W2 | `project edit` (title, models, `merge_yes`: whether a merge needs the user's yes) | project.edit · the project | user | — | not archived |
| W2a | Move the project's manager | agent.machine · the project's manager | user | — | Open project, manager stopped with no close owed or closed through, different active machine connected with the manager's configured harness. In one write, set its destination, clear its session, end its credentials and record the boundary ([data.md](data.md) section 2). No start is requested or claimed. |
| W2b | Save one of the project's three texts of rules (page alone) | rules.save · the project | user | — | project open; `on`, the version the user started from, is the one in force of that text, else `projects.rules_changed` with the version that is. At most 16 KiB as JSON (`projects.rules_too_long`), after the one normal form ([data.md](data.md) 6.1). The same text as in force writes nothing, tells nobody and leaves an open suggestion open. Who is told: [chat.md](chat.md) section 7 |
| W2c | `rules propose`: a suggestion of a whole new text, and why | rules.propose · the project | manager | its project | project open; `after`, the newest number of that text the manager knows of, suggestions included, is the highest there is, 0 with no row, else `projects.rules_changed` with the highest. Bound and form as W2b's; refused when the text is the one in force (`projects.rules_same`). An open suggestion for the same text no longer stands. Kept while the machine is cut off as any command: its `after` refuses it when a newer text came first |
| W2d | Accept or decline a suggestion (page alone) | rules.answer · the suggestion | user | — | project open; the suggestion is open, else `projects.rules_answered` or `projects.rules_outdated`. The answer names the suggestion and no text: a suggestion's text never changes, so what comes in force is what that one held |
| W3 | `project repo add`, `project repo edit`, `project repo remove` | project.repository · the repository (its project) | user | — | add: the name is free in that project, **is not `.local` and does not end in `.worktrees`**; a remote URL, or a local path with its machine. **The name is not changed afterwards** (the places follow from it). edit of the source, and remove: no line in that repository is open |
| W5 | `project archive` | project.archive · the project | user | — | open |
| W6 | `project start-again` | project.start_manager · the project | user | — | its manager is closed or stopped. **Refused when the manager's machine is `removed`**, with the reason, the way out (W2a: another machine for the manager) and that work not pushed stays on the removed machine ([services.md](services.md) 6.5) |
| W7 | `machine add` | machine.register · the new machine | user | — | The user copies the command that joins the new machine over ssh from the page ([services.md](services.md) section 10). It holds the machine's id and the data service's socket path, and no credential: the user's own ssh lets the machine in. An id registered once, removed or not, is refused (`projects.machine_registered`): a machine joined again is a new machine ([services.md](services.md) 6.5) |
| W7a | `machine remove`. **As built it is authorized as W7's `machine.register`, the user alone: the table has no action of its own for it, and no right differs** | machine.remove · the machine | user | — | `active`; **not the always-on machine's own row**: not offered, and refused by the service (`projects.machine_here`, [services.md](services.md) section 10). **One unit** ([services.md](services.md) 6.5), and its connection, if any, ended after it: the machine `removed`; each of its agents not closed is closed, "its machine was removed"; nothing is written of their deliveries; each start intended there and not made is ended as a failed start. Nothing is given to a `removed` machine afterwards, of any kind. A machine joined again is a new machine. |
| W8 | `intent add` | intent.make · the new intent in a project | user; manager | its project | project open. The same unit makes its teamlead's agent row, `closed` with start number 0 ([data.md](data.md) 6.1); so does every row that makes an intent (W15, W16, W18a) |
| W9 | `intent edit` (title, goal, brief, size); on the page, who decides its findings | intent.edit · the intent | user; manager | its project | draft or delegated. `findings` is the user's alone: from an agent the whole edit is refused. While the intent is under way, a change of who decides the findings, or of the title, the goal or the brief, is told the teamlead, in one message an edit ([agents-cli.md](agents-cli.md) 5.2) |
| W10 | `intent lead --harness H [--model M]` | intent.lead_model · the intent | user; manager | its project | draft; **or wherever W13 could start the team again or reopen it, by W13's own conditions in the same write** (a done intent too, on a removed machine also when it can be reopened on another): the teamlead closed or stopped, no start of it under way or asked for, no close of it owed. As for W13, the project is open for a finished team's, and the manager may not on a teamlead the user closed whose team has not finished. **A running teamlead's is thus the user's to change**: only the user closes it (W29; T16 is a teamlead's), and the refusal says so. The manager sets a draft's, a stopped teamlead's and a finished team's. It starts nothing. The next start (W13, X10) takes both as they are then: the same harness goes on with its session, under the model named, or with none named under the model the session last used; another harness begins a new session ([data.md](data.md) 6.1), and one not registered on the machine fails as any start with one does |
| W11 | `intent rank` | intent.rank · the intent | user; manager | its project | draft or delegated |
| W12 | `intent delegate --machine` | intent.delegate · the intent and the machine | user; manager | the intent is in its project | draft; the machine registered and active. W12 checks the live connection (user decision, 2026-12-22) and registration of the final teamlead harness, including a change in this request, inside the write. A later disconnect leaves the work on the chosen machine. (Nothing about repositories is checked here: which ones an intent needs is not known yet; T2 refuses a line in a local-path repository of another machine) |
| W13 | `intent start-again [--reopen [--machine M]]` | intent.start_team · the intent | user; manager | its project | **Without `--reopen`**: delegated; the team is neither `finished` nor `stopped`. user: the team is `failed`, or its teamlead is closed or stopped. **manager: the same, except when the close row of the teamlead's present start (the user's first) is the user's, whatever the team's state**. A request that crosses a finish or a stop is recorded and starts nothing (X1). **Refused when the intent's machine is `removed`**, with the reason, the way out (W15 `intent supersede`, then W12 for the successor) and that work not pushed stays on the removed machine ([services.md](services.md) 6.5). **With `--reopen`** (README section 5.2): delegated or done; the team `finished`; the project open; user and manager alike, whoever closed the teamlead. The intent's machine not `removed`, or another one with `--machine`: active, connected, with the teamlead's harness, and the teamlead closed or stopped with no close owed. In one write the intent is `delegated`, the team `working`, `start_try` raised and the teamlead told; with another machine also the teamlead moved as W2a moves a manager, and the intent's ended lines left behind ([data.md](data.md) sections 2 and 6.1) |
| W14 | `intent abandon` | intent.abandon · the intent | user; manager | its project | draft or delegated. A delegated one: a message in the intent's channel to the teamlead, in the same transaction |
| W15 | `intent supersede` | intent.supersede · the old intent and the new one | user; manager | its project | the old one draft or delegated; one transaction abandons it with W14's message and makes its successor with a new id and the same display number. Task numbers in the new intent begin at 1 |
| W16 | `intent split` | intent.make with `split_from` · the new intent, the source | user; manager | its project | the source delegated; the new intent gets a new display number |
| W17 | `intent done` | intent.done · the intent and its team | user; manager | its project | delegated; README section 5.1's conditions. Without a note, the one it has stays |
| W18 | `todo add` (title, text, size), `todo edit`, `todo rank`, `todo archive`, `todo restore` | todo.write · the to-do | user; manager | its project | project open; edit, rank, archive: the to-do `open`; restore: the to-do `archived` (decision 135), back to `open` at the end of the order |
| W18a | `todo start` | todo.start · the to-do, and the new intent in its project | user; manager | its project | the to-do `open`; W8's state. **One transaction**: the intent as W8 makes it, with the to-do's title, text (as the goal) and size; the to-do `started`, naming it; the record card in the project channel (decision 134) |
| W22 | `chat post` (the user, from the page) | chat.post · the place; the one recipient | user | — | the place exists; an intent channel only when delegated; the recipient is in that channel. With a draft that names a question's card ([chat.md](chat.md) section 7): that question is open at the opening the draft names, it may wait, and the place, the thread and the recipient are its own; the same words again are the answer that stands |
| W23 | `chat post` (a manager) | chat.post · the place; the one recipient | manager | the project channel of its project, or an intent channel of its project | as W22. The place is named: a post with none is refused. To the user: not in the thread where a gate it made or a question it asked by `--ask` waits, unless the user wrote there after its card |
| W23a | `chat post --ask` (a manager) | question.ask · the place | manager | as W23 | no thread and no recipient named; the intent under way; a title and each option one line of 1 to 200 characters, and 2 to 8 different options or none; no `--ask` question of this agent with the same title waits, and fewer than 8 wait |
| W23b | `chat settle` (a manager) | question.settle · the question | manager | its own `--ask` questions | open, and it may wait; settled already is the same again. It says nothing of an answer, starts nothing and gives no right |
| W24 | mark read | chat.mark_read · the place (channel and root) | user | — | — |
| W25 | take back | input.void · the message | user | — | a message written by the user. The unit sets `void_at` and decides nothing: the message is given again, and its entry's statement says whether it was taken back or had begun ([delivery.md](delivery.md) section 7; decision 173). The page offers it for a waiting message only (the user's decision 111) |
| W26 | answer a gate | gate.answer · the gate task | user | — | the gate is `waiting`. The route asks who may first, before it reads the body or stores a file's bytes; the write asks again |
| W27 | answer an approval | approval.answer · the approval | user | — | — (the unit does not look at the request's state: [inputs.md](inputs.md) section 2.3) |
| W28 | stop a turn | agent.order_stop · the agent, start, turn | user | — | — (what the writing unit does: [inputs.md](inputs.md) section 2.4) |
| W29 | close an agent | agent.order_close · the agent, start | user | — | Also while the agent is `starting`: the close waits as a delivery, is given when the start binds, and the sidecar closes at once; if the launch fails the machine service carries it out ([delivery.md](delivery.md) R8; the user's decision 86; no refusal, and the page does not disable Close) |
| W30 | end leftover processes | process.order_sweep · the machine and the named processes | user | — | every entry names this machine and the list is not empty; carried out by O4 |
| W32 | `chat post --attach` (a manager) or the page | attachment.add · the message being posted; with a gate's answer (W26), the gate's thread | user; manager | as W22, W23; W26 | in the post's, or the answer's, transaction |
| W33 | "add harness" (replaces `harness detect`, "detect again": the user's design of 2026-12-13, [runtime.md](runtime.md) section 9) | harness.detect · a machine | user | — | the machine registered and connected. O5 checks the selection and checks it again at confirmation. Only the user may do either |
| W33a | Remove a harness | harness.remove · one machine and harness | user | — | In the write, check the session, the active machine and the registered path. The machine may be offline. Clear only that path |
| W34 | `harness check` (the behaviour test) | harness.check · a machine and a harness | user | — | that harness is installed there; carried out by O5 |
| W36 | the page's decision on a finding | finding.decide · the finding | user | — | `open`, or decided and not yet scheduled, done or dropped: to another decision, or `revise` again with another note; to revise it needs a note. The teamlead is told while the intent is under way |
| W37 | the page: findings put off, done together (`POST /api/findings/together`) or dropped (`POST /api/findings/drop`) | finding.put_off · the findings, their intent | user | — | together: at least one, all `deferred`, of one intent that is `delegated` with a team that has not ended; one message to its teamlead in the intent's channel. Dropped: `deferred` or `scheduled`, with a reason. The reason is kept with each finding: times their number, as JSON, at most 1 MiB (`work.reason_too_large`). All or none; the same sent again changes nothing, and the answer says that nothing was sent (`sent`). Of the page's own service: no machine passes them on |
| W38 | the page: a task dropped (`POST /api/tasks/{id}/drop`, T7's route) | task.drop · the task | user | — | the intent `delegated`, its team `working`; not delivered, answered or dropped; with a reason, else refused. The same again changes and tells nothing. The task's agent and the teamlead are told |
| W39 | the page: an addition to what a task asks (`POST /api/tasks/{id}/notes`) or to a finding (`POST /api/findings/{id}/notes`), T10's routes | task.note · the task, a finding's: the one that found it | user | — | to a task: the intent `delegated`; not delivered, answered or dropped. To a finding: whatever became of it and of its intent. Files W32 |
| W40 | the page: a commit linked to a task by hand (`POST /api/tasks/{id}/commits`, T21's route), or its link taken back (`POST /api/commits/unlink`, with the task) | task.commit · the task | user | — | as T21, whatever became of the intent |
| W41 | the page: a line ended (`POST /api/lines/{id}/drop`, T3's route) | line.drop · the line | user | — | the team `working`; the line open; with a reason, else refused. The same again changes and tells nothing. The teamlead is told. The branch is not merged and the line's tasks stay |
| W42 | Make, change, pause, resume, run now or delete one of the project's schedules (page alone) | schedule.write · the project | user | — | project open; to an existing one: it is `active` or `paused`. The instruction in the rules' one normal form, not blank, at most 8 KiB; the rule in one of its two shapes, its zone known and its next time computable ([data.md](data.md) 6.1). A change names the instruction, the rule or both: what it does not name stays as the schedule has it in that write. A new rule and a resume count from now; a new text alone keeps the next time; a paused schedule has none. Run now, of an `active` one alone, names the last run the page showed, or none: refused when there is a newer one (`projects.schedule_ran`) or when that one has not ended (`projects.schedule_running`); then the schedule is due now, unless it was due before. So two presses on the same last run start one. A change, a pause and a deletion ask back a run that has not ended. What is so already changes nothing |
| W43 | `schedule propose`: a schedule the manager suggests, and why | schedule.propose · the project | manager | its project | project open; W42's checks of the instruction and the rule, but at most 2 KiB (`projects.schedule_too_long` names the most). `--replaces` names a suggestion of this project that waits, else `projects.schedule_not_waiting`; that one no longer stands, in the same write. Then no more than five wait, this one counted, else `projects.schedules_waiting`. Nothing is in force by it. Kept while the machine is cut off as any command: a late one takes no suggestion away but the one it names, and that only while it waits |
| W44 | Accept or decline a suggested schedule (page alone) | schedule.answer · the suggestion | user | — | project open; the suggestion waits, else `projects.schedule_answered` or `projects.schedule_outdated`. Accepted, it is `active` and its time counts from now, as W42's. The answer names the suggestion and no text or rule: a suggestion's never change, so what comes in force is what the user was shown. The manager alone is told, a closed one too ([chat.md](chat.md) section 7) |
| W45 | Set up, change, pause, resume, run now or delete the backup (page alone) | job.write · none: it is in no project | user | — | Set up: none is, else `jobs.set_up`. The folder is looked at as in W46 and refused for the same reasons, then `workriver-backup/` is made ready in it, if it is not; the time of the day and its zone as W42's daily rule; at least one copy stays (`jobs.copies`). To one there is: it is not deleted (`jobs.deleted`). A change names the folder, the time or the number of copies: what it does not name stays, and only a folder it names is looked at. A new time and a resume count from now. Run now, of an `active` one alone (`jobs.paused`), names the newest run the page showed, or none: refused when there is a newer one (`jobs.ran`) or when that one has not ended (`jobs.running`). A change, a pause and a deletion end a run that has not begun as `withdrawn`; one that runs goes on ([runtime.md](runtime.md) 6.2) |
| W46 | Look at a folder, for a backup (page alone) | job.try_folder · none | user | — | Nothing is changed in it. An absolute path to a folder that is there and can be read, neither in the data directory nor around it. If `workriver-backup/` is in it, that one is this account's alone, by the rule of the data directory, and this machine's by its `about.json`. Else a code of its own: `jobs.folder_path`, `_absent`, `_unread`, `_data`, `_not_private`, `_foreign` |

## 4. The one local command

What only the user may do is done on the page. One command is run on a machine:

| # | Operation | Action · canonical target | Allowed | State required |
|---|---|---|---|---|
| A1 | `workriver account password` | account.password · the account | any process of that account on the always-on machine ([services.md](services.md) 4.2, U9) | asked of the data service through its socket file (C3); **that route is on that listener only, never on the page's**. It opens no file itself. It makes the account, or sets its password; every session ends |

## 5. Writes of a team

"Team working" means `team.state = working`, checked in the same transaction: **every
operation that adds work, agents or turns is fenced by it.**

| # | Operation | Action · canonical target | Allowed | Scope | State required |
|---|---|---|---|---|---|
| T1 | `team finish` | team.finish · the team | teamlead | its intent | working; README section 5.2's conditions |
| T2 | `line add`, `line edit` | line.write · the line, and the repository it names | teamlead | its intent; the repository is of that intent's project | team working; the repository `active`; **a local-path repository: only when the intent's machine is its machine**. A line names its repository, its branch and its base; in a project with no `active` repository the refusal of one that names none says to ask the user to add one. The repository of a line is not changed after it is made. **The branch, when written: not its base; `feat/`, `fix/`, `chore/` or `spike/` and a name; both it and the base, when written: no white space, no control character, at most 255 bytes** (README section 5.3; the refusal says how to name it). **Not the branch or the base of a line that has a merge gate that is not dropped**: they stay as the user was shown them |
| T3 | `line close`, `line drop` | line.end, line.drop · the line | teamlead | its intent | team working; the line open; close: a handoff text; drop: a reason |
| T4 | `line reopen` | line.reopen · the line | teamlead | its intent | team working; the line closed; a repository that is a local path, on the team's machine |
| T5 | `task add`, `task edit` | task.write · the task | teamlead | its intent | team working; on a line of the intent, whatever the kind. `task.blind` is set at `task add` and cannot be edited; a review, `tests`, `design` or `research` may be blind. A gate says its kind; a review without one is a code review. `--input` and `--revises` name outputs, `--reviews` a task or an output: each of its intent, looked up by its id alone; at most 100 different ones to work from and to change; to change: one version of a document, never an answer or what the task reviews, and nothing for a gate. **A merge gate names the commit it asks about (40 or 64 lowercase hex digits), which no other task does**, and it never changes; not on a spike's or a dropped line; not while another merge gate for that line and commit has no answer or the user's yes; nor while a merge request for the two is outstanding, neither withdrawn nor with a result (`work` asks `merges` in the transaction that writes). Edited while it is `todo`. A blind task is made with no agent: its worker is T6a's |
| T5a | `task add --kind gate --blocks TASK` | task.block · the task it is put before | teamlead; worker | teamlead: its intent. worker: its task | team working; that task `todo` or `doing`, of the same intent and no gate, whose line it is on; no order, line, input, revision, review or cause. A decide gate may offer options as in T5. **Never a merge gate**, so a worker makes none. A blind worker is refused: it tells its teamlead. The other of the two is told ([task-panel.md](task-panel.md) 2.15) |
| T6 | `task assign TASK AGENT` | task.assign · the task and the agent | teamlead | both in its intent | team working; the agent not closed; the task `todo` or `doing`; **neither is blind: a blind task is refused here (T6a makes its worker), and so is an agent that is a blind worker (it has its one task)** |
| T6a | `task assign TASK --new NAME --harness H [--model M] [--dir D]` | task.assign_new · the blind task, and the new agent in its intent | teamlead | its intent | team working; **the task is blind** (any other task is refused: its agent is started by T14 and given the task by T6), `todo` or `doing`; **the harness is registered on the intent's machine** (else refused with the list of what is); the name as for T14. The task has no `agent_id`: once assigned, it keeps that worker even if the worker is closed. **One unit**: the agent's row, `role = worker`, `starting`, `blind_task_id` this task; the task's `agent_id`; the reply "assigned to you" in the task's thread. The spawn is X25's and X11 settles it, as for every claim. To change reviewers, the teamlead drops the task, makes a new blind task with its own thread and runs T6a on it |
| T7 | `task drop TASK --reason WHY` | task.drop · the task | teamlead | its intent | team working; not delivered; with a reason. The task's agent is told, not stopped |
| T7a | `task drop TASK --reason WHY` | task.drop · a gate put before a task (T5a) | worker | the gates it put itself | as T7. The teamlead is told |
| T8 | `task start` | task.start · the task | worker: its task. blind worker: its blind task. **teamlead: any task of its intent that is its own or unassigned, never a blind task** | as said | team working; the task `todo` |
| T9 | `task deliver` | task.deliver · the task | worker: its task. blind worker: its blind task. **teamlead: a task of its intent whose `agent_id` it is** | as said | team working (a closed teamlead does not change that: its workers deliver what they hold); `doing`; 1 to 100 texts, each a new document or the one next version of an output the task was given to change; a review: its findings and the full id of the reviewed commit (40 or 64 lowercase hex digits), which one of an output never names; `tests`: their findings, and the commit if they name it; no other kind has either |
| T10 | `task evidence`, `task note`, `finding note` (an addition to a finding, whatever was decided of it: asked on the task that found it) | task.annotate (evidence), task.note (the others) · the task | worker: its task. blind worker: its blind task, also after it delivered. teamlead: any task of its intent | as said | not dropped; **a task's note or evidence not on a merge gate that is answered**: what the user was shown is not added to, and the refusal sends it to the task it belongs to |
| T11 | `finding decide` | finding.decide · the finding | teamlead | the finding's task is in its intent | `open`, and the intent's findings are the teamlead's to decide (`intent.findings`, the user's alone to set); it needs its reason |
| T12 | `merge request` | merge.request · the line | teamlead | its intent | team working; the line closed; **its branch is not `spike/…`** (a spike is never merged), and it is the branch the request names. The candidate is a full commit id (40 or 64 lowercase hex digits). **The last merge gate for this line and commit that is not dropped has the user's yes; without such a gate, the project needs none (`merge_yes`, W2).** All of it read in the transaction that writes the request |
| T13 | `merge withdraw` | merge.withdraw · the merge request | teamlead | its intent | `requested`; no result |
| T13a | `merge done --sha --how`, `merge failed REQUEST TEXT` | merge.result · the merge request | teamlead | its intent | team working; the request `requested`, with no result yet. For `merge done`, the resulting commit is a full id (40 or 64 lowercase hex digits). Writes `merge_result` and a message in the intent's channel to the manager, in one transaction. The teamlead may have a worker do the merge; the teamlead records it |
| T14 | `agent start` | agent.start_worker · the new agent in its intent | teamlead | its intent | team working; **the harness is registered on the intent's machine** (else refused with the list of what is); the name one line of 1 to 40 characters with something to read in it, its words with a single space between them, with nothing that `clean` takes out of a message, not workriver, user, you, human, manager or teamlead in any case nor the page's words for them in Chinese and Japanese (the page says it in sentences of its own), and free. A worker named before this rule keeps its name. It assigns no task: that is T6. It makes no blind worker and has no option for one: that is T6a |
| T15 | `agent stop --generation --turn` | agent.stop · the agent, start, turn | teamlead | a worker of its intent | — |
| T16 | `agent close --generation` | agent.close · the agent, start | teamlead | a worker of its intent, including a blind worker | that start; accepted while `starting`, as W29. A blind worker lives past delivery until closed by the teamlead, the user (W29) or a stopping team (X2) |
| T17 | `agent resume` | agent.resume · the agent | teamlead | a worker of its intent | **team working**; the agent `stopped` (known dead, never `lost`); no close written for it |
| T18 | `chat post` | chat.post · the place; the one recipient | teamlead; worker | its intent's channel and its threads | the recipient is the user, the manager, the teamlead or an agent of that intent. The place is named, as W23, and the same is refused to the user |
| T18a | `chat post --ask` | question.ask · the place | teamlead; worker | as T18 | as W23a |
| T18b | `chat settle` | question.settle · the question | teamlead; worker | its own `--ask` questions | as W23b |
| T19 | `chat post` | chat.post · the place; the one recipient | blind worker | **its thread only**, before its delivery and after | the recipient is the teamlead, or none |
| T20 | `chat post --attach`, `task deliver --attach`, `task evidence --attach`, `task note --attach`, `finding note --attach` | attachment.add · the message being posted; for a file of a delivery, a finding, evidence or a note, the task's thread | teamlead; worker; blind worker | as T18, T19; with T9 or T10; all they ask, the state required too, is asked before any byte is stored and again in the write; the texts of one command fit in 1 MiB together | in the transaction of the post, the delivery, the evidence or the note |
| T21 | `commit link HASH TASK`, `commit unlink HASH` | task.commit · the task | worker: its task. teamlead: any task of its intent | as said | link: the task is no gate; the commit is one of that line's (R17's reading; its id, or its first 4 digits or more), or is given by its full id and the copy does not have it: recorded unchecked, which the answer says. In place of an earlier link in the intent. unlink: one link of the caller's intent begins with it, and its task is one the caller may link to; that the commit is still on the line is not asked |

## 6. Reads

The user confirmed an offline guide. The former R23 is no service action.
Anyone can print the embedded texts with `workriver guide`, even without
a credential. They hold no project data. R18 still requires the caller's own start.

A read resolves its target in one read snapshot and returns only the columns named.

| # | Read | Target · what is returned | Allowed | Scope |
|---|---|---|---|---|
| R1 | The sidebar | Open projects; intents under way (drafts too) with state, machine, size, needs-you and unread counts; the questions that wait and the changes of the rules suggested | user | — |
| R2 | A project | Title, state, model settings, whether a merge needs the user's yes | user; manager | its project |
| R2a | A project's repositories | Each one's name, source kind, source, its machine for a local path, state | user; manager; teamlead; worker | its project / the project of its intent (blind worker: refused) |
| R2b | A project's rules | Of each of the three texts the version in force, its text and since when; the open suggestion with its text, its agent and its message. Of a message that shows a suggestion or a version, open or past: which text it is of | user | — |
| R3 | Machines, harnesses and quota | Readers get name, state, version, `connected`, `ever_connected`, `heard_at_ms` and registered `machine_harness` rows with a path, while only the user gets the data service's socket path (`socket`), the last opening and command order refusals (`connection_refused`, `command_refused`) and expired sign-ins per harness (`sign_in`, as in R1) | user; manager; teamlead; worker | — (blind worker: refused) |
| R4 | An intent (`intent show`, `intent list`) | The `intent` row. The user and the project's manager also have `intent list` for the project, under way or ended. A teamlead also: the row of the intent it supersedes or was split from | user; manager; teamlead; worker | its project / its intent |
| R5 | A team (`intent show`) | The `team` row | user; manager; teamlead; worker | its project / its intent |
| R6 | Lines of an intent; one line (`intent show`) | The `line` rows; the handoff message's id | user; manager; teamlead; worker | its project / its intent |
| R7 | Tasks of an intent; one task (`task list`, `task show`) | Text, state, agent, models, the delivery note's text, evidence, findings, dependencies, thread root | user; manager; teamlead; worker | its project / its intent |
| R8 | Its blind task (`task list`, `task show`) | That task's text, state, thread root, what was added to what it asks, and who dropped it, when and why; the findings and evidence it wrote itself. **Tasks it depends on, the task it reviews, the finding that caused it, the outputs it was given, and anything a card refers to: the id only** (the id is returned, never left out). A list returns that one task | blind worker | its blind task |
| R9 | A merge request and its result (`intent show`) | `merge_request`, `merge_result`, each with its repository, and what the request shows; in a merge gate's own read the same of its commit, the branch, the base and the repository's name of its line, and the last yes the user gave on its line before answering it | user; manager; teamlead; worker | its project / its intent |
| R10 | An approval's summary | The `approval` row and its answers' deliveries | user; manager; teamlead; worker; blind worker | manager: an agent of its project; teamlead: an agent of its intent; any agent: an approval it raised |
| R11 | An approval's full request | The request's text, from the agent's output at the data service ([services.md](services.md) 6.4); "not arrived yet" until its row has come (8.1) | user | — |
| R12 | An agent's state (`agent show`, `agent list`) | The `agent` row. Only the user gets what an idle agent's harness runs in the background (`background`: one command's text and the number of all, [sidecar.md](sidecar.md) 3.3) | user; manager; teamlead; worker | its project / its intent |
| R13 | An agent's output (`agent read`) | Pages of its output at the data service, after the position the reader has (its file and `seq`, [services.md](services.md) 8.1). A row's `raw` is answered by the agent's machine (O6), while it can be reached | user; teamlead | teamlead: a worker of its intent |
| R14 | A channel or thread, one page (`chat read`) or one message whole (`chat show`) | [chat.md](chat.md) section 4, within the scope of its section 5 | user; manager; teamlead; worker; blind worker | chat.md section 5 |
| R15 | Unread counts, and which messages those are, in pages; each is then read by R14 | Per channel | user | — |
| R16 | An attachment: its row, its bytes (a message's: `chat show`) | The row; the bytes, kept at the data service ([services.md](services.md) 6.4); an agent gets the path of its own copy ([machines.md](machines.md) section 6) | whoever may read **the record it belongs to**, by that record's own read: a message (R14), evidence, a finding or a note (R7; R8: a blind worker's own; of notes, those on its own task and those it added to its own findings) | Its id and the hash give nothing alone; the same bytes on another record need that record's right |
| R17 | A code diff | For a line or a commit of it, **in that line's repository**, read on the data service's computer, from the mirror in L5 | user; teamlead; worker | its intent (blind worker: refused; **a manager: refused, it never touches code**) |
| R18 | `GET /api/brief` for `workriver brief` | The caller's own brief ([agents-cli.md](agents-cli.md) section 6). R18 grants a non-blind caller its unfinished message deliveries, read under R14. The manager gets gate and approval summaries under R7 and R10. The user alone has R1, R11 and R24. This row also grants a teamlead its project title and the handoff message of the intent it supersedes or was split from (that one message only). It gives each its project's rules in force by its role alone: the manager the three texts, with the message of a suggestion that waits; a teamlead those for everyone and for running the work; a worker those for everyone; never the text of a suggestion. It gives the manager alone its project's schedules and the suggestions that wait, never an instruction's text. It says to the manager and to a teamlead, not to a worker, whether the project's merges need the user's yes. A blind worker sees its task and its thread only | manager, teamlead, worker and blind worker | itself |
| R19 | Leftover processes (the close outcome in `agent show` and `agent list` replies) | Per machine: process, start, the agent its marker names, kind; answered by that machine (O6) | user; teamlead | teamlead: those whose marker names an agent of its intent |
| R20 | Machine load | Samples of the last hour, answered by that machine (O6) | user; manager | — |
| R21 | To-dos (`todo list`, `todo show`) | The project's `open` `todo` rows in rank order; its `archived` rows, newest first, and their count (decision 135); its findings put off (`deferred`, `scheduled`); each list whole ([services.md](services.md) U8); one `todo` row in any state | user; manager | its project |
| R22 | Change notices | The kind of what changed, for the page ([services.md](services.md) 4.3) | user | — (agents: refused) |
| R24 | What became of an input | The input row and its delivery (a gate answer, a sweep: its receipt), in the page's words; for a waiting message its place in the line and how long it has waited; for an agent, that it is held at an unconfirmed message and how many wait behind it; for an agent the user may read (R12): every delivery of it that has not ended, whoever sent it, with its kind, its sender, its first line, how long it has waited and its state (no place: page.md 5.3); and the user's last stop and last close of it that ended | user | — |
| R25 | `workriver kept [N]` (L3) | The machine lists the caller's newest 20 local numbers and operations in decreasing order, or returns one receipt with its saved outcome if any ([services.md](services.md) section 7). It looks up the number under that agent id across starts. If that lookup finds no row, the machine returns 404 with kind `not_found` and code `kept.unknown`. The body is identical whether another agent owns that number or nobody does | manager; teamlead; worker; blind worker | itself across starts |
| R26 | The outputs of an intent, or of one of its tasks (`output list`) | Of each delivery and each accepted gate answer: its number and version (`d1 v1`), its title, its task, its id | user; manager; teamlead; worker | chat.md section 5 (**blind worker: refused**, the same whatever is there: the refusal names no output and does not say whether one exists) |
| R27 | One output whole (`output show`) | A delivery: its text. A gate's answer in its parts: the result, the words of the option picked (an agent's), the user's words; never the message that tells the teamlead what to do next. Its files: their rows; and the bytes of the Nth, for the machine of the agent that asks (`GET /api/outputs/{id}/files/{n}`, an agent's read alone), checked each time as the output is | user; manager; teamlead; worker; blind worker | chat.md section 5. **A blind worker: the outputs its task was given, once it has started it, before its delivery and after**: the words alone (of an answer its result and the picked option's words, not that option's id; Other as such) and its files, each named `attachment N` without its id, by the version and N alone, never the number, the title, the version, who wrote it or whether a newer one is there. Any other id, its own delivery's too, is answered as one that is not there |
| R28 | A project's schedules | Each `active` or `paused` one: its text, its rule, when it is next due, and its last run with what became of it; the suggestions that wait, each with who suggested it; one suggestion of that project by its id, whatever became of it; and when a daily rule's first run would be, were it put in force now | user | — |
| R29 | The backup | Its folder, its time, how many copies stay, its state and when it is next due; its newest 30 runs, each with what it did or why it failed; since when it has failed; and whether the work of a run that was given up hangs | user | — |

An agent has no read of "its pending messages": it is prompted; it does not poll.

A read that a machine answers (O6) fails with "the machine is cut off" while it is, and
with "the machine has not connected yet" before its first connection
([services.md](services.md) 6.3).

## 7. Sidecar notices, machines, reactions

### 7.1 Sidecar notices

A sidecar's frames reach the data service through its machine service, up that machine's
WebSocket, in the order they happened there ([services.md](services.md) 4.1). Every notice
is authorized as `sidecar(agent, start)` and is taken only when all three hold; what is
done when one does not differs:

| What must hold | When it does not |
|---|---|
| It came on the connection that sent `hello` for that agent and start, **and that connection is the one bound now** (a later `hello` for the same agent and start takes the binding) | The frame is dropped, with a log line, and its connection is hung up |
| That start is the agent's present one | The frame is refused and the binding is ended: a sidecar of a start the row has left has nothing more to say. This holds for an `entry` too |
| Its close has not been accounted for | Nothing of the agent is taken from it, with no log line. Its position in the output still moves. **An `entry` is the exception**: what it states of a delivery is still taken (R6 alone answers it) |

**An `entry` is taken whatever start made the entry**: the start and turn an entry names
are not compared with the row, since an entry is the agent's ([delivery.md](delivery.md)
R7). The connection it comes on is still the one bound for the agent's present start.
Both tokens end when the close is accounted for. **What each notice may then change, and
what it must match first (its turn, the row's state), is the table of
[runtime.md](runtime.md) section 12.3**: a notice of an earlier turn, or a repeated one,
does not move the row. **A delivery's state is written only by the data service: from an `entry`; by the unit
that writes a message its recipient may not read (`not_done`, `not_visible`, X5); and, for
the closes of a start, by the unit that accounts for that start, on its sidecar's `closed`
or on the machine service's report (R8) ([delivery.md](delivery.md) R6 lists the three).
A sidecar's `entry` can change only a delivery of its own agent that is not ended**: the row is looked up by the connection's
agent and the id the entry names ([data.md](data.md) `delivery`), so one that names
another agent's delivery finds no row and changes nothing; an id that is of no form the
data service gives is a fault that ends the connection ([delivery.md](delivery.md) R6). Each write is made by the reaction named,
in one transaction.

| # | Notice | Target | Written by |
|---|---|---|---|
| S1 | `hello` | Its agent | X18 binds the connection. Every running row takes the state and turn as S2 allows. A row `starting` stays so. On the first binding of a restart outside a pause the data service records position zero and a system message to that agent with its delivery (sidecar.md 9). Give every delivery of this agent that is not ended. During the pause of machines.md 7.3 a hello with a state gets an empty first batch and its cursor. With no state both wait. What it says of the background is held in memory for R12 while it is bound |
| S2 | `state`, `stopped`, `unusable`, `usable`, `compacted` | Its agent | X11 for a starting harness's first up report or launch failure, except that a `stopped` notice carrying `no_session: true` claims a fresh start if no close is owed ([sidecar.md](sidecar.md) 5B.2); otherwise X18 for `agent.state`, `turn`, `runs_model`, and for `unusable_reason` and `unusable_since`, set by `unusable` and emptied by `usable`; `machine_harness` quota; X9 for the message, for `unusable` with the reason `quota` |
| S3 | `pending` added | A request of its agent | X19: opens an `approval` row. A request of a turn that was running when the team ended is opened too. X9 for the request's card with no recipient |
| S4 | `pending` settled | A request of its agent | X19: `approval.settled` |
| S5 | `entry` | A delivery of its agent | X7 records what is stated for a delivery that is not ended. A `begun` of a schedule's run covers the times that passed ([runtime.md](runtime.md) 6.1, step 1). A missing delivery gives the proof of machines.md 7.3 (delivery.md R6) |
| S6 | `turn_ended` | A turn of its agent | X18: `agent.turn`; nothing of another agent and nothing of a delivery |
| S7 | `closed` | Its agent | X18: `agent.closed`, `close_outcome`, once per start (an earlier start's outcome in the row does not count); **its tokens end**; X16. Nothing of a delivery: the close's own `entry`, stated before `closed`, ends it |
| S8 | `notice`, `head` | Its agent | Nothing is written: a `notice` is a row of the agent's output and is shown there; a `head` tells the machine to send output, and what it says of the background takes the place of what was held (S1). M7 advancing the committed position, and another `background`, notify the page. **A message for a classifier's refusal (X9, [chat.md](chat.md) section 7) is not built**: no harness measured so far sends one that needs it ([sidecar.md](sidecar.md) 5A.3) |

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
| M1 | Open the WebSocket: the machine's id; the identity of this start of its machine service; its command table's identity; the starts of before whose sidecar it could not end; each agent's highest start acted on | the machine | `active` | It is the machine's bound connection; one bound before from the same start is ended in the same unit, with everything an end does. A different start is refused while one is bound. **Another identity than the one last handled for that machine**: one unit records the new identity and the death of each start of that machine that had a sidecar (its row bound, `lost` or `starting`), but those the request names, by the one function that records every death ([runtime.md](runtime.md) 12.4); **in that unit, the new start of each worker among those deaths that X10's conditions allow is claimed**. Then O3 for each agent of the machine not shown closed, and every order owed ([services.md](services.md) 5.3). During the pause of machines.md 7.3 the binding stands and the unit that records a changed start with its claims waits |
| M2 | A sidecar's frame, passed on | the machine | — | Section 7.1, as the sidecar's token says |
| M3 | That a sidecar's connection to the machine service ended | the machine | — | X18, by [runtime.md](runtime.md) 12.3: the binding is gone. The row is found by agent and start; one for a start the row has left changes nothing |
| M4 | A start looked at: running, ended or not known; while it launches, the time left | the machine | — | X18 and X11, by runtime.md 12.3. The row is found by agent and start; one for a start the row has left changes nothing |
| M5 | The harnesses found | the machine | The machine, command table and request on this connection | Show a path and version or a reason per selection. A repeated answer has no second effect |
| M6 | An agent's command (L3) | the machine | Active machine, its registered table, an agent of that machine and a start that agent has had | Its own agent, under the row of sections 3 to 6 for the operation. The unit that applies it also records the position, mark and outcome. Only the same table, position and mark get the outcome again. A refusal of a command reported as kept tells its agent once ([services.md](services.md) section 7) |
| M7 | A page of output | the machine | Active machine, its registered table, an agent of that machine and a start that agent has had | Kept by agent and file, appended in one transaction that moves the output's position ([services.md](services.md) 8.1) |
| M8 | What came of an order | the machine | — | By the order's row below, found by the order's id. Check a reported start as at M1. A proof pauses work and M8 itself is refused during the pause (machines.md 7.3) |
| M9 | The answer to a read | the machine | — | The reader's answer (O6), found by the read's id on the binding that asked |
| M10 | An answer about a line's copy ([machines.md](machines.md) 5.2) | the machine | `active`; its live connection; the list it has now (that the copy is not as the list said: also an earlier one); a line or a repository of that list, the line with the end it has there | What is known of the copy, kept with the link. Of an open line it may say that the change was found in the line's base: X26, if the commit it names is the head of a change the copy here holds, and that change is not empty |

What a machine is given (S4). An order is owed from the commit of the unit that makes it,
is given on that machine's bound connection only, again at every connection while it is
owed, and is acted on there once per id ([services.md](services.md) 6.2):

| # | Order | Owed from | Its id | What comes back |
|---|---|---|---|---|
| O1 | Start a sidecar for an agent | X25 committed both tokens for the claimed start | The agent and the start number: started at most once | That it was spawned or could not be (X11). Then M4 and the sidecar's `hello` |
| O2 | End a sidecar | A launch past its deadline ([runtime.md](runtime.md) 12.2) | The start's | Signal sent, no child, or not now. A signal alone proves no death |
| O2a | End what a dead start left: the sweep of its marker | A close that is not ended, of a start whose sidecar is known dead ([delivery.md](delivery.md) R8) | The close's id | `Swept`: per process ended, alive, not verifiable; the close's row ends `effect` and its outcome is recorded from it (X7) |
| O3 | Look at a start | At a connection's opening: an agent not closed whose start has no binding | None | M4. It is not this order's answer: the machine service sends the same by itself when something changes |
| O4 | A sweep of leftover processes | W30 | The order's | Per process: ended, alive, not verifiable (the `sweep`'s receipt) |
| O5 | Check only the selected programs (L1). Behaviour tests follow the cutover | W33, later W34 | A request id for this binding, lost on disconnect | M5 for W33. X22 belongs to W34 |
| O6 | Read processes and leftovers (R19), output file sizes and original frames (R13), or load (R20) | The request, its reader authorized by that row first | A request id | M9, or that it failed |

### 7.3 Reactions

Each calls its own module's write, reads the present state, and is safe to run again
([code.md](code.md) section 2).

The runs of a job are none of these, for the consumer has no part in them: the jobs' own thread
makes, begins and ends them ([runtime.md](runtime.md) 6.2). It writes `job_run` and the job's next
time and nothing else, and no caller reaches it.

| # | Reaction | Target | State required | May write |
|---|---|---|---|---|
| X1 | Start a team | A delegated intent, on the machine it was delegated to | Also at the data service's start. No team, or `start_try` above `team.tried`; **if the teamlead was closed by the user, the request is the user's or opens the intent again** (W13; closed by the user: the close row of its present start, the user's first, [runtime.md](runtime.md) section 12.4). **Never a `finished` or `stopped` team. While the teamlead's row is `starting`: only `team.tried` is taken up, no new claim. While a close of the teamlead is owed, or its row is `lost`: nothing, and `team.tried` is left**. A request that may not start the team is taken up: `tried` reaches it and nothing is claimed | `team`; the teamlead's `agent` row as `starting`. The spawn is X25's |
| X2 | Stop a team | A live team whose intent is abandoned. **And a `stopped` team with an agent not `closed`** | The second also at the data service's start | The first: `team.stopped`, nothing else. The second: nothing of `work`; each such agent is closed through `agents`; a stopped teamlead moved and not yet claimed is closed there at once, as archiving closes such a manager: its last start is dead on the machine it left. Run again: only those still not closed |
| X3 | Close a finished team's teamlead | A `finished` team's teamlead | Idle, **none of its requests pending, no question of its own waiting for the user, and no delivery waiting or in progress for it** (what waits for a closed agent stays waiting: [delivery.md](delivery.md) section 8) (the card of a denial under `auto` is pending for at most its 1 minute, [sidecar.md](sidecar.md) section 5.5) | The agent closed |
| X5 | Write what is sent to an agent | A message, an answer, a stop or a close, in the unit that writes it | **Nothing about any agent's state is read** | Its `delivery` row with its written number: `waiting`; or, for a recipient that may not read the message's place, `not_done`, `not_visible` ([delivery.md](delivery.md) section 4), and then, in the same unit, the one system message to its sender ([delivery.md](delivery.md) section 9). A close: its row is the record that it was asked. A gate answer and a sweep have a receipt instead, in their own rows (`gate_answer`, `sweep`), a gate also its task and its message |
| X6 | Give to a sidecar | An agent whose sidecar is connected | After the unit that writes a delivery or sets its message's `void_at` ([chat.md](chat.md) section 2): `give` with that delivery. At each `hello`: `give` with every delivery of the agent that is not ended. Nothing is kept of what was sent. By the dispatch, a step of the data service's one consumer; sent to that agent's connection and to no other ([runtime.md](runtime.md) section 12.1). A sweep is the machine service's own | Nothing; sends to the sidecar and does not wait |
| X7 | Write what is stated | A delivery that is not ended: on an `entry` of its agent's sidecar; for a close of a start whose sidecar is known dead, on the machine service's report (O2a) | — | That delivery, by [delivery.md](delivery.md) R6; for a close, the agent's row; **the notice to its sender, if any, in the same unit** ([delivery.md](delivery.md) section 9); **at the `begun` of a schedule's run, the schedule's next time, in the same unit** ([runtime.md](runtime.md) 6.1, step 1); a close leaves its message in the agent's place ([inputs.md](inputs.md) section 2.4), written by X18 in the unit that records the agent `closed` (S7), not here. **A stop that ended `effect` leaves no message: not built**; the agent's line shows "stop sent" ([page.md](page.md) section 9) |
| X9 | Post a message for a record | The record just written (for S2: `unusable` with the reason `quota`, when the fact is set) | In that record's transaction, by the reaction or command that writes the record | `message` |
| X9a | Put a question of Codex's before the user | The agent's own output row that asks it | One card for each output row in which something shows, whoever asks and however many wait | `message`, to nobody, and `question`, in one unit |
| X10 | Recover an agent | A manager or teamlead whose process died: its row is `stopped`, never `lost`. **A worker ended by its machine service's restart is not this row's**: its new start is claimed in the unit that records the deaths (M1), for each such worker this row's conditions allow ([services.md](services.md) 5.3) | The team working (a manager: its project open); **no close of it was written**. A teamlead is started with its intent's harness and model as they are then (W10). Leave a teamlead whose last start failed (`team.fail_reason` set) to `intent start-again`. A manager whose launch failed waits for `project start-again`. **One that ended by itself waits first**, 1 s to 30 s, and one that ended soon after its start five times in a row has a failed start; one the user asked to start again is X1's or X12's, at once ([runtime.md](runtime.md) section 7) | The agent's row, a new start; a system message with no recipient, or, where it did not end by itself, to whom it is told ([chat.md](chat.md) section 7) |
| X11 | Complete or fail a launch | An agent row `starting` for a start | Still `starting` for that start. The first `hello` binds and gets its `give` (S1). It does not complete the launch. A close in it is carried out before starting a harness. Otherwise the first report that the harness is up completes the launch no close reached. It records the session and any model and version reported. S2 records a model reported later. A spawn failure, `state stopped` or the present child's exit before that report fails the launch, except that a `stopped` notice with `no_session: true` and no close owed claims a fresh start instead ([sidecar.md](sidecar.md) 5B.2). On success the agent takes the reported running state and turn. For a teamlead, change the team to `working` only if it is still `starting`. On failure the agent is `stopped` and both tokens of that start end in the same unit. For a teamlead, **when the team is `starting`**, `team.failed` with the reason; **a `working` team stays `working`, with the reason in `team.fail_reason`** (shown as Stuck). **A `hello` for a start with a close not ended is bound and given it; one for a start the row has left is refused** | The agent's row, the team's row and the start's tokens |
| X12 | Start and stop managers | Each open project's manager, on the machine its row names ([services.md](services.md) U23) | A project's manager is started when **no start of it was ever claimed, or `project.start_try` is above its row's `launch_try`, or its last close was not the user's** (`launch_try` is the request last taken up: at a claim, and when the user's close is written; a close of workriver's or of an agent holds nothing, [runtime.md](runtime.md) section 12.4). A failed start or a close by removal waits for a newer request (W6), including a request absorbed by removal after a natural close. One whose process died is X10's, unless a newer request (W6) waits. A closed manager gets its new start only once its close is accounted for ([runtime.md](runtime.md) section 12.4). Closed when the project is archived (a close of workriver's) | The manager's `agent` row |
| X13 | Record the harnesses found | A machine | Its machine service's report (M5) for O5, written only once the user confirms; never by itself at a start (the user's design of 2026-12-13, [runtime.md](runtime.md) section 9) | Only the chosen rows of `machine_harness`, together, if the latest check still matches the paths and versions on this binding and the user still has permission |
| X14 | Send an idle reminder | An idle agent, per [runtime.md](runtime.md) section 6 | Not already sent with nothing new since; still idle, no message waiting for it, no `unusable_reason`, no close written, its team not `stopped`, not waiting on the user (a gate, a request or a question of its own): all in the writing unit | `reminder`; a message |
| X16 | Mark requests gone | The approvals of an agent that closed or changed start, or of a manager or a teamlead that ended by itself | — | `approval.settled`, `gone` |
| X16a | Open a question again | The question answered by a message whose delivery ended `taken_back` or `not_done` | It is still `answered` by that message. Not for `unknown`, nor for a take-back that is only asked for | `question`: open, at the next opening, in the unit that records the end |
| X17 | Make a gate wait | A gate `todo` whose predecessors are all delivered (a gate: answered); a gate with a dropped predecessor | The intent delegated and its team `working`, checked in the transaction that writes | `task.state = waiting` and a card in its thread with no recipient. For a dropped predecessor nothing is written: the read shows "its predecessor was dropped" |
| X18 | Record a sidecar's notice | Its agent (S1, S2, S6, S7; M3, M4) | The conditions of 7.1 and the notice's row of [runtime.md](runtime.md) section 12.3, checked in the writing unit. **By the data service's one consumer, each connection's notices in the order they came; nothing else writes what a sidecar says is so** | `agent`; `machine_harness` quota; the tokens' end |
| X19 | Open or settle an approval | A request of an agent (S3, S4); one opened while the connection was down comes with the replay ([sidecar.md](sidecar.md) 3.5) | The conditions of 7.1 | `approval` |
| X22 | Record a behaviour test | A machine's harness (O5) | — | `machine_harness`: `passed_version`, `check_result`, `check_summary`, `checked_at` |
| X23 | Carry out a teamlead's stop or close | The agent, start (and turn) of T15, T16 | The same exact-target checks as X5. **The delivery row is written in the command's own unit (`origin` `local`, order number 200 or 100, its written number), a close's row being all that says it was asked, and the command answers from it at once: in its own unit, without waiting for any delivery** ([runtime.md](runtime.md) section 12.6). While its machine is cut off the command is kept like any other ([services.md](services.md) section 7); X6 gives it | A `delivery` of kind `stop` or `close` (a close's row is the record that it was asked) |
| X25 | Order a claimed launch | An agent row `starting` for a start | Its team, if any, is not `stopped` (X2 closes its agents), and no close of that start was written (its close row), **checked with the row in the unit that issues the start's tokens, the last before the order**. After commit a single O1 covers Before and spawn. Repeating it uses the same pair of tokens. A close due by the first `give` goes first, even if X2 must still write it for a stopped team. No harness starts then | Both tokens. M8 goes through the consumer queue. X11 settles the launch |
| X26 | Tell the user of a merge without their yes | An open line whose last copied change its machine found in its base (M10) | The project needs the user's yes; the line open, that machine's, and its branch and base those the copy was found by; no yes for this commit on any line of its repository and base, and no request of the line for it but withdrawn or failed ones; not said before. All of it in the writing unit | One system message to the user, in the intent's channel, by its draft one for each line and commit. No agent is prompted. A report that does not count writes nothing, and the same one counts later |
| X27 | Send a scheduled run | A schedule | It is `active`, its project open, its `next_at` has passed, and it has no last run or one that ended in any way | One run: a system message to the project's manager, its delivery, and the schedule's last run and next time, in one unit ([runtime.md](runtime.md) section 6.1). If its next time cannot be computed: no run, and the schedule `paused` |

## 8. Test cases beyond one per row

- **Substitution**: a worker reads R7 with a task id of another intent; R16 with a hash it
  knows from another message; R9 with a merge request of another intent; W25 for an input on
  a different target; T15 with a worker of another intent.
- **Old start and old connection**: a token of start G after G+1 began; a command kept
  under G and applied after G+1 began (applied, as its agent is then); a command kept by an
  agent closed since (refused); a sidecar notice of G; a notice on a connection that did not
  send `hello` for that agent; a `pending` notice after that start's close was accounted
  for; T16 naming G.
- **Giving, stating and late notices** ([runtime.md](runtime.md) section 12): the cases
  of [delivery.md](delivery.md) sections 7 and 8, each as a test; and of these rows: an
  `entry` on a connection that is not the bound one (dropped); an `entry` whose id finds
  no delivery of the connection's agent (nothing changes); an `entry` whose id is of no
  form the data service gives (a fault: the connection ends); an `entry` on a connection
  of a start the row has left (refused, the binding ended); an `entry` after the close is
  accounted for (taken); an `entry` for an ended delivery (nothing changes); a
  delivery written with no sidecar connected (`waiting`, shown "not delivered"; given at
  the next `hello`); an order number in a request (ignored: the writing unit computes
  it); a store fault applying an `entry` (drop the binding, reconnect, given and stated
  again); a notice put in the channel by the connection's thread while another is applied
  (applied in order); a `hello` arriving while a lost connection is observed (the row is
  never left `lost` with a sidecar bound); a replaced connection's end and an old child's
  exit (neither changes the row); a first `hello` with no close written (still `starting`
  until the harness reports that it is up); a team stopped between X25's unit and the
  child's start (the sidecar starts no harness); the end of turn 1, and `idle` of turn 1,
  after turn 2 began (the row stays `working`, 2); a liveness check across a reconnect
  with a turn running (never `idle`); `not known` in a look at a connection's opening
  (`lost`, no new start); a close written while the present start's close is not
  accounted for, then a start again (no second start beside the first; the start not used
  up); the user's close after a close of workriver's (the user's governs: the manager is
  not started again); `closed` of start 2 with start 1's outcome in the row (recorded); a
  teamlead's stop with the data service killed after its unit (given at the next `hello`,
  one interrupt); the machine service killed with an entry begun (every sidecar of before
  ended by KILL; the entry `unknown` when the next start opens the file, its sender told
  then; each agent that may be started is started once; kept commands applied from L3).
- **The command line is never the user**: a command with no agent's token, or with one
  refused, acts as nobody.
- **To-dos and branches**: `todo start` twice on one to-do (one intent; the second
  refused); a manager starting, or reading, a to-do of another project; a teamlead calling
  W18 or R21; `line add` with its base as its branch, with `main`, with `feat/` and no
  name (each refused with its sentence); `merge request` on a closed `spike/` line.
- **The project's rules**: a refusal of W2b to W2d and R2b by role or scope is the same with rules
  and without, a kept command's too: for a teamlead, a worker, a blind worker and another
  project's manager. Only what the user and the project's own manager are refused names a number.
- **Blind**: every row of sections 5 and 6 as a blind worker, **once before its review is
  delivered and once after: the same answers**; T6 naming a blind review; T6 naming a blind
  worker for another task; T6a on a task that is not blind or a review already assigned (even to a closed worker); T6a with a harness that is not
  registered (refused with the list, no agent row, the task unassigned); T14 cannot make a
  blind worker; a blind worker reading or posting in the intent's channel or another task's
  thread; a blind worker resumed (T17) is still one.
- **The user is not everything**: the user calling T1–T20; the user reading R18.
- **Machines**: a machine calling a route of sections 3 to 6 as itself; a call of a
  `removed` machine; an order owed to a machine that is then removed (never given); a
  second WebSocket of one machine (the first ended, its bindings gone); M1 with the same
  identity (nothing restarted) and with another (the deaths recorded, but those named, and
  each worker X10's conditions allow claimed in that unit); an
  order given again after a reconnect (acted on once); `project start-again` and `intent
  start-again` for a removed machine (refused, with the way out); W2a changing the machine
  while the manager runs (refused).
