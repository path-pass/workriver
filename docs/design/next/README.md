# next: the design of the new model

Status: a design for confirmation. [services.md](services.md) is the architecture: one
database behind one data service. Where another file differs from it, services.md holds;
the user's decisions hold over both.

| File | Holds | Status |
|---|---|---|
| This file | Overview, glossary, what is fixed, state machines, flows, segments and N1's acceptance, objections | Fixed, except sections 8 and 9.2 |
| [services.md](services.md) | **The architecture**: the user's decisions U1 to U26, the base rules S1 to S9, the parts and their connections, what a machine sends up and is sent, an agent's commands, the output, the cases, what goes and the order of work | **Fixed**; its section 12 lists what is open |
| [data.md](data.md) | Ids, transactions, tables | **Fixed** |
| [delivery.md](delivery.md) | **Everything sent to an agent**, from the needs: the four kinds, the two lists (the database's rows, the agent's file's entries), the eight rules, what the sidecar does with an entry, the two frames, every failure, who is told | **Fixed** |
| [inputs.md](inputs.md) | The four kinds of input, the page's words, the gate answer and the sweep, the gate, the case table | **Fixed** |
| [chat.md](chat.md) | Channels and threads, the one recipient, a message's order number and form, the interface, who reads and posts | **Fixed** (its section 9: direction) |
| [permissions.md](permissions.md) | The permission inventory: every way in, one row each | **Fixed** |
| [runtime.md](runtime.md) | The agent runtime | Direction (N2, N3); tokens, models, commands **fixed** |
| [sidecar.md](sidecar.md) | N2 in detail: the sidecar's process and protocol, its file and entries, the Codex adapter, close and sweep, N2's slices and one-way doors | See sections 14.1.3 and 14.4 for decisions and open choices |
| [machines.md](machines.md) | N5 in detail: what exists and what the two spikes measured; the link's form; joining a machine; code by a mirror; a message's files; across a cut; the failures; the machine boundary; the slices and what is measured first | L1 built. Section 12.1 lists the checks by stage. Q9 revised 2026-12-16 (section 14) |
| [page.md](page.md) | N4 in detail: the page's map, every user action and the state of what the user sent, the names the page and the agents share, the cards, agents and their output, machines, "needs you", what the page asks of the API, performance; a static mock in `page-mock/`. **Its section 21 is N4's plan**: the slices, the API by slice, the acceptance | See 21.9 for remaining questions |
| [client.md](client.md) | The desktop client: a window that loads the page service's URL from its settings ([services.md](services.md) U20) | Confirmed; the window and the terminal are built, the packages are not |
| [accept.md](accept.md) | Acceptance with real models: the cases (what each sends and must see, its cost, what only a real model shows), the first batch, the rig that runs them through the page's API; [accept-ec2.md](accept-ec2.md) is the throwaway machine's runbook | See the recorded stand-in and real-model runs in accept.md |
| [perf.md](perf.md) | The large data set, the tiers, how it is measured | Numbers the manager's and adjustable, except those the user fixed (decisions 41, 148); measuring is direction |
| [code.md](code.md) | A request's path, reactions, the division of the code | Fixed for N1's parts |
| [agents-cli.md](agents-cli.md) | The agents' command line (each command with its route and its row of the inventory), what a command prints, what an agent is told at its start and with each message, the brief, the guides the binary embeds, the slices and the tests | User decisions in 10.2, including the revised rehearsal in 9.3 |
| [changes.md](changes.md) | The history of revisions | |

## 1. In one page

- **Project → intent.** No workspace, no unit, no Herdr, no terminal.
- **Four parts** ([services.md](services.md) section 3): the application (a browser, or
  the client, a window); one page service; one data service; a machine service on every
  machine that runs agents. The page service and the data service are one process on the
  always-on machine; a machine service is a process of its own everywhere, that machine
  included.
- **One database, on the always-on machine, behind the data service**, which holds every
  record and runs every rule. A machine service touches what is on its machine and decides
  nothing; its sidecars live and end with it. A machine service and the data service meet
  through one API, `/api/v1/` through ssh. The base rules are services.md section 2 (S1 to
  S9).
- **One manager per project**, on the machine its own row names, the always-on machine by
  default ([services.md](services.md) U23), for project-level things. **It coordinates
  and never touches code**: it answers a team's merge request with wait or merge now.
  **The team merges**: the teamlead merges its line into the trunk on its own machine,
  pushes, and records the result. **One team per intent**, whole on one machine,
  organized by its teamlead. Workers come only from the teamlead's command.
- **The user makes projects and intents and nothing else directly.** The user steers through
  channels, gates and approvals, and may stop any turn and close any agent. The user acts
  on the page only, signed in with the account's password; the command line carries
  nothing of the user's ([services.md](services.md) section 4.2).
- **Conversation is channels**: one per project, one per intent. Any message may have a
  thread; a task's thread is the thread under the message that announced it. **A message has
  at most one @**; it says who is prompted. A message is given between turns: that is
  today's condition, not a principle (decision 116). Every notice
  (a delivery, a handoff, a merge request, a reminder) is such a message; nothing has a
  route of its own.
- **A boundary inside the codebase is held by static constraints and by failing fast**
  (the user: «内部边界靠静态约束和 Fail-Fast，绝不写运行时代码防自己»): types, visibility
  and the compiler hold it, and a broken invariant is an assertion that stops. No run-time
  code defends against ourselves. One kept exception, because it is built (the user:
  «做完了那保留吧»): the consumer's restart inside the process
  ([runtime.md](runtime.md) 12.7). A report that cannot be applied is a fault of ours,
  logged; nothing skips it (the user, 2026-12-09; [sidecar.md](sidecar.md) 3.5). If the same event keeps
  causing a failure, one fixed line in "needs you" points to the log (the user,
  2026-12-13; [page.md](page.md) 7.2): counted in memory for that line alone.
- **The product does not enforce workflow.** How many reviews and who reviews: recorded and
  shown. What it enforces is mechanism: a delivery has a note; a line's close and a team's
  finish have a handoff. **One step is held, until the user switches that off for a project**: a
  merge is requested only with the user's yes (section 5.6).
- **An input is one row, and what became of it another**, written in one unit by the data
  service. For what is sent to an agent that row is a **delivery** with one state, the same
  for a message, an answer, a stop and a close, whoever wrote it
  ([delivery.md](delivery.md)). The row has six states and the page seven words for them:
  `not_done` has two, by its reason. The sidecar keeps each
  delivery as an entry in its agent's file and marks it "begun" before it writes.
- **workriver starts and holds every agent**: a Rust sidecar per agent, on the local `claude`
  or `codex`, started by its machine's machine service. An agent's command goes to its own
  machine's machine service, which passes it on; one that writes is kept there first
  ([services.md](services.md) section 7). **A new start replaces a dead sidecar and tries
  to resume the session unless it is fresh ([sidecar.md](sidecar.md) 5.1). An old sidecar
  that appears is refused. What was sent to the agent belongs to the agent, not to a start ([delivery.md](delivery.md) R7).**
- **Code travels by git only, and there are no sites.** A project has a list of
  repositories, each with a name and its own code source: a remote URL (then any machine can
  work in it, and on each machine it has a fixed place under workriver's data directory) or
  a local path (then it lives on that machine only). A line says which repository it is in;
  an intent may have lines in several. A delegation names a machine. workriver runs no git; it tells the agent the
  places.
- **The switch to the new system is complete and direct.** Nothing reads the old data.

## 2. Glossary

One term per concept, used in every file.

| Term | Means | Table |
|---|---|---|
| machine | A computer running a machine service of workriver, joined by the user | `machine` |
| always-on machine | The machine the data service runs on ([services.md](services.md) section 3). Nothing is decided by which computer shows the page | — |
| data service | The one part that holds the database and runs every rule; all SQL is in its store package | — |
| page service | The part that serves the page's files and API, signs the user in and tells the application what changed. It holds no record | — |
| machine service | The process on each machine that starts and ends its sidecars, holds their connections, keeps its agents' commands (L3) and reaches the data service through `/api/v1/`. It decides nothing | — |
| application | What shows the page: a browser, or the client | — |
| cut off | Of a machine: its connection to the data service is down. Nothing new is known of it and nothing can be given to it ([services.md](services.md) section 6.3) | — |
| project | One or more repositories and their goal | `project` |
| project's rules | Three texts the user writes on how the project's work is run: **for everyone** (what holds for whoever writes, runs or commits something), **for running the work** (branches, reviews, merges, when the user is asked) and **for the manager** (what comes first, what it may decide, how it reports). Each role's brief has its own ([agents-cli.md](agents-cli.md) 6.1) | `project_rules` |
| schedule | An instruction to a project's manager and when it is due: every day at a time of a zone, or every so many hours. Only the user puts one in force; the manager can suggest one, which is nothing before the user accepts it. The page calls it a scheduled instruction ([runtime.md](runtime.md) 6.1) | `schedule` |
| run | One sending of a schedule's instruction to the manager: a message that workriver signs, with its delivery. Of a job, one carrying out of it | `message`, `delivery`; `job_run` |
| job | A standing order of the user's to workriver itself, without an agent and in no project: what, and when. There is one, the backup to a folder ([runtime.md](runtime.md) 6.2) | `job` |
| repository | One of a project's repositories: a name and a code source. A project with one is a list of one | `repository` |
| code source | Where a repository's code comes from: a remote URL, or a local path on one machine. On a machine the code is at `<data>/repos/<project id>/<repository name>/` (remote) or at that path (local) | `repository.source` |
| manager | A project's agent, facing the user. It coordinates across intents (priorities, the order of merges, conflicts between intents) and never touches code | `agent` |
| intent | One piece of work done on its own | `intent` (the project's half), `team` (the execution half) |
| team | All agents carrying out one intent, on one machine | `team` |
| teamlead | The team's leading agent | `agent` |
| worker | An agent a teamlead started with `workriver agent start` | `agent` |
| blind worker | A worker made for one blind review by `workriver task assign --new`, and that review's for its whole life: it sees that task's thread only and takes no other task | `agent.blind_task_id` |
| line | A branch in one repository within an intent, and the tasks around it. Not a concept the user handles | `line` |
| spike | A line whose branch is `spike/…`: an experiment. It is never merged and is closed with what was learned | `line.branch` |
| task | One thing for one agent (implement, review, research), or a gate | `task` |
| gate | A task only the user can do | `task` |
| finding | A problem a review found; the teamlead accepts, rejects, defers or revises it; the user decides it too, and changes the teamlead's decision, and has those put off done together or drops them | `finding` |
| merge gate | A gate that asks the user for a yes or a no to merging one exact commit of a line (section 5.6) | `task.subkind` |
| merge request | A teamlead's request to merge one exact pushed commit of a line. The manager replies in the request's thread; the team then merges and records the **result** | `merge_request`, `merge_result` |
| delivery note | The sentence a task is delivered with; a message in its thread | `message` |
| handoff | What a line's close and a team's finish must write; a message | `message` |
| channel | The project channel; an intent channel | `message` |
| thread | The flat replies under one message of a channel (its root). A task's thread is the one under the message posted when the task was made | `message.thread_root` |
| recipient | The one a message is to be given to: at most one | `message.recipient` |
| input | What the user does on the page for an agent or a team: a channel message, a gate answer, an approval answer, an operation on an agent | each its table |
| delivery | One thing sent to one agent (a message, an answer, a stop, a close) and its row in the database, which is what its sender sees of it | `delivery` |
| order number, written number | The two integers that order what one agent's sidecar does first: the first from what the thing is and who wrote it, the second from when its delivery was written | `order_no`, `delivery.no` |
| entry | The sidecar's record, in its agent's file, of one delivery it was given: to do, begun, or ended with its result | the agent's file |
| give | The data service sends a delivery to its agent's sidecar, when it is written and at every `hello`; the sidecar states each entry back | the frames `give`, `entry` |
| to do, begun | An entry nothing of which was written to the harness; one about to be written, or written with its evidence awaited. "Begun" is durable before the first byte | the entry's state |
| receipt | What became of a gate answer or a sweep: its progress and its result, columns of its own row | `gate_answer`, `sweep` |
| approval | A harness's request that the user allow an operation | `approval` |
| question | What an agent asks the user and does not wait for, with `chat post --ask` or by Codex's own tool; it is open until the user answers it or its asker settles it ([chat.md](chat.md) section 7) | `question` |
| delegate / supersede / split | Give an intent to a machine / a new intent replaces an abandoned one / a new intent takes part of another | columns of `intent` |
| to-do | One item of a project's roadmap: something that has not started. A title, a few sentences, a size, a place in the order. Starting it makes an intent draft and the to-do is gone | `todo` |
| sidecar | The small process that holds one agent's process | — |
| start, start number | One start of an agent: a sidecar and its harness. Its number is on the agent's tokens and on its processes' marker, and has no rules of its own ([services.md](services.md) U16) | `agent.generation` |
| client | The optional desktop application: a window that loads the page service's URL from its settings. It runs no workriver command and holds no data and no rule of the product ([client.md](client.md)) | — |
| reaction | Code that reads the present state after a change and brings things in line | — |

## 3. What is fixed now and what is direction

### 3.1 Fixed now

Everything N1 builds, and every one-way door whichever segment builds on it:

- [services.md](services.md) whole, but what its section 12 lists as open.
- [data.md](data.md) whole; [inputs.md](inputs.md) whole; [chat.md](chat.md) sections 1–8;
  [permissions.md](permissions.md) whole.
- This file's sections 5 (state machines, `team finish`, `intent done`) and 9.1 (N1's
  acceptance).
- [runtime.md](runtime.md) sections 4.1, 9, 11, and the
  brief's contents in section 7. [code.md](code.md) sections 1, 2, 4.1 and
  N1's rows of 4.2 and 4.3. [perf.md](perf.md) section 3.

### 3.2 Direction

N2: the sidecar's details, recovery, close. N3: Claude. N4: the page. N5: the machine
service as its own process and the API between machines ([services.md](services.md)
section 11.3, steps 5 to 8). N6: offline (services.md section 9), supersede, split. Each
is detailed and reviewed before it starts.

N2 has its detail: [sidecar.md](sidecar.md). It has ten one-way doors of its own, listed
in its section 11 and not repeated in the table below, and changes none of the table's.

### 3.3 The one-way doors

A one-way door is a decision later segments build on and could not undo without changing
tables or meanings. All are decided now.

| # | The decision | Where |
|---|---|---|
| 5 | UUIDv7 keys | [data.md](data.md) §3 |
| 6 | An agent's id is stable; an input names its exact target: (agent, start number, turn), (agent, start number, request), (machine, pid, start time, marker). **A close names a start; a sweep carries its list; there is no "all"** | [data.md](data.md) §3; [inputs.md](inputs.md) §2.4 |
| 7 | Order is a stored integer written by the data service, never ids or clocks. **Two orders: an agent's deliveries (the order number, then the written number), and a conversation's (`pos`, given when a message is written)** | [data.md](data.md) §3; [chat.md](chat.md) §3; [delivery.md](delivery.md) §5; [services.md](services.md) §6.1 |
| 8 | One write connection; all SQL in the data service's store package | [data.md](data.md) §4; [services.md](services.md) S1, U6 |
| 9 | Chat joins the caller's transaction, passed as an opaque unit of work | [data.md](data.md) §4; [chat.md](chat.md) §4 |
| 14 | An input is a row; what became of it (a delivery, or a receipt) is keyed by the input's id and written in the same unit | [inputs.md](inputs.md) §1.1; [services.md](services.md) §6.1 |
| 15 | **A delivery is a row in the database and an entry in its agent's file. The row has six states. A row that is not ended takes what the sidecar states of the entry; besides that, a message its recipient may not read is written already `not_done`, and the unit that accounts for a start ends its closes `effect` (R8), on the sidecar's `closed` or on the machine service's report; an ended row never changes; seven words on the page for the six states (`not_done` reads "not delivered", or "did not take effect" for the reasons `refused` and `no_output`).** A receipt (a gate answer, a sweep) keeps progress and result as two columns | [delivery.md](delivery.md) §3 (R1, R6), §4; [inputs.md](inputs.md) §1.2 |
| 16 | **The data service gives every delivery that is not ended, when it is written and at every `hello`; the sidecar keeps it by its id, alone decides when it is done and which first, and states its entries. "Begun" is durable in the file before the first byte goes to the harness, and a begun entry is begun again only when the harness itself said it did not run it. An entry belongs to the agent, not to a start** | [delivery.md](delivery.md) §3 (R2 to R5, R7), §5; [inputs.md](inputs.md) §1.3; [runtime.md](runtime.md) §2 |
| 18 | **A launch writes its row before spawning, and a close asked while an agent is starting waits as a delivery (decision 86); what the user closed only the user starts again**. An unbound agent is observed again on child exit or lock release, with the checks in §2.6 | [inputs.md](inputs.md) §2.4, [sidecar.md](sidecar.md) §2.6 |
| 19 | The shape of chat: two kinds of channel; **a thread is a message's optional root, flat; at most one recipient per message; a role recipient resolved to the role's agent when the message is written; a delivery bound to the start and the turn its evidence names; an agent's post always names its place** | [chat.md](chat.md) §1–3 |
| 20 | Chat's interface and that only it reaches its tables; **the caller passes the recipient; the recipient's scope is checked when the message is written** | [chat.md](chat.md) §4, §5 |
| 21 | **Every notice is one message with an @; nothing has a route of its own** | [chat.md](chat.md) §7 |
| 22 | Permissions: an agent's token or the user's session → principal at the entry; **the target resolved and authorized inside the operation's transaction; default deny for everyone, the user and the services included; an id carries no right; a credential serves one purpose**; no inheritance; a blind worker's scope is one thread, for its whole life | [permissions.md](permissions.md) §1 |
| 23 | An intent is two rows: the project's half and the team's half | [data.md](data.md) §6 |
| 24 | Handoffs and delivery notes are messages written by their own command; rows hold only the id | [chat.md](chat.md) §7 |
| 25 | **Every operation that adds work or agents is fenced by `team.state = working` in its transaction; `intent done` needs the finished team, its handoff in the channel, every agent closed, no approval pending** | this file §5.1, §5.2; [permissions.md](permissions.md) §5 |
| 27 | The sidecar never touches the main database; an agent's output and its entries are a file of its own; its machine service sends the output's events to the data service, and the sidecar states its entries (`entry`) | [runtime.md](runtime.md) §1, §3; [services.md](services.md) §8 |
| 28 | A reaction reads present state and is safe to repeat | [code.md](code.md) §2 |
| 29 | One owner per state; the store owns the mechanism, the domains own the tables; reads go through the owner | [code.md](code.md) §4.1 |
| 30 | Code travels by git only: a repository is exchanged through its remote | [services.md](services.md) U23 |
| 31 | Nothing for the old system's data | [data.md](data.md) §6.4 |
| 32 | **No sites: a delegation names a machine; no directory is registered or checked; the code's place on a machine follows from the project and the repository** | [data.md](data.md) §6.1 |
| 33 | **What took effect, what was not done and what cannot be known are different ends: `effect`, `not_done` with its reason, `unknown` (begun, and the harness it was written to is gone without its evidence). An end is set once.** | [delivery.md](delivery.md) §3 (R5), §4 |
| 39 | **The order of what is sent to an agent is one stored number per thing, computed once when it is written (close 100, stop 200, answer 300, messages 1000 to 4000 by the writer), and the written number. Only the sidecar decides by them which is carried out first; the data service sorts by them where it lists an agent's deliveries that are not ended (what a `give` carries, a waiting message's place on the page) and decides nothing from that order. The one place a kind becomes a number is the unit that writes the delivery (a close, a stop and an answer by their kind; a message by its writer); once stored, no code maps a kind to an order and nobody sets a priority** (decisions 105, 108, 170) | [delivery.md](delivery.md) §3 (R4), §5; [data.md](data.md) §6.1 |
| 40 | **What waits for an agent is in the database and in the agent's file, with one rule between them (the data service gives what is not ended). The data service never reads whether an agent is idle and keeps no record of what it sent; nothing compares the two lists** (decisions 170, 179) | [delivery.md](delivery.md) §3 (R2, R6); [runtime.md](runtime.md) §12.1 |
| 35 | **A merge: the team merges; the request and the result are the teamlead's rows; the manager replies in the request's thread. The request names an exact candidate commit; the result records the resulting one** | [data.md](data.md) §6; this file §5.6 |
| 36 | **A project has a list of repositories, each with its own code source (a list of one has no special case). A line names its repository and keeps it; a merge request and its result carry it. A line in a local-path repository is made only on that repository's machine** | [data.md](data.md) §6.1; this file §5.6 |
| 37 | **Storage is behind ports. An owner's logic depends on its own port, in its own terms, and may not see: `rusqlite`, SQL, a table, the store; the name of the backend. All SQL is in the store, each owner's behind that owner's port ([services.md](services.md) U6). A port says who is responsible for a record by a named field; no generic database layer. Inside it, costly to change once built on: a unit's closure has no effect outside the unit; ports are synchronous** | [code.md](code.md) §4.1, §4.5 |
| 38 | **What an agent is made for is a fixed attribute of its row, written when the row is made and never changed. A blind review's worker carries its task (`agent.blind_task_id`); the row identifies the principal, and the named task supplies the thread. No principal and no scope is worked out from a task's state, so neither changes during an agent's life** (decision 78) | [data.md](data.md) §6.1 `agent`; [permissions.md](permissions.md) §2, T6a; [chat.md](chat.md) §5 |
| 41 | **The architecture's own**: one writer, with no `owner`; the machine service decides nothing; the shape of `/api/v1/` once main is cut over; a command is a row with a number before it is sent; a row of output is named by agent, file and `seq`; every joined machine is an administrator of the data; no command line is the user | [services.md](services.md) §12 |

What the decisions removed from earlier revisions is listed in [changes.md](changes.md)
and, for the one database, in [services.md](services.md) section 11.1.

**Two-way doors**: column and command names; display numbers; thresholds; the time columns
a table carries; the split into modules; the page's layout; the library that windows lists;
how performance is scripted; whether the one recipient is a column or a table.

### 3.4 The user's decisions of 2026-12-02, decisions 86 to 100 of 2026-12-01, and decisions 102 to 153

In the user's words. The numbers are the ones the decisions were recorded under.

| # | The user | What it decides | Where |
|---|---|---|---|
| 71 | «按推荐吧» | **Set aside by decision 113.** (It was: a message that "cannot be confirmed" may be resent once per message.) Resending is not done, and what was built for it is deleted ([services.md](services.md) U10) | — |
| 72, 73 | «基准偏了可能、依赖有必要的话就加，依赖许可证和维护没问题就行，不加的情况是指显著影响体积或内存使用等»; «在满足基准的情况下 有依赖就不要尽量手写» | A dependency is preferred to hand-written code when it is needed, its licence and maintenance are fine, and it does not notably add size or memory. The manager judges each one and reports it. The `uuid` crate makes the ids | [code.md](code.md) §4.1, §5 row 17; [data.md](data.md) §3 |
| 74 | «我想象的场景是teamlead最后准备merge了at我或者manager说准备好了，manager看到跨intent的整体状态 告诉他等一下或者现在合并»; «都做完了先保留吧，加个小patch，这些command现commentout不开放»; «根本不告诉agent有这3个；既然不存在 鉴权不需要改吧» | The user never asked for a merge queue. `merge queue`, `merge turn` and `merge return` do not exist: what was built for them is deleted, code and tables ([services.md](services.md) U10, «删掉»). `merge request`, `withdraw`, `done`, `failed` stay | section 5.6; [permissions.md](permissions.md) R9 |
| 75 | «去掉，自己数一下就知道的东西» | Review rounds are not counted. The review tasks and the commit each reviewed remain as records | section 5.4 |
| 76 | «a吧» | A manager whose launch failed stays stopped with the reason until the user starts the project again; the page service's start does not try again | [permissions.md](permissions.md) X10, X12; [runtime.md](runtime.md) §7 |
| 77, 78 | «task assign的时候假如是盲审强制创建新的worker呢»; «可以»; «不对；盲审以后改成"指派时强制新建 worker"现在做；sandbox现在不做» | Assigning a blind review makes a new worker for it, in one step. That worker is the task's for its whole life: its thread only, no other task; after delivering it stays for questions until the teamlead closes it. Done now | section 5.4; [permissions.md](permissions.md) §2, T6, T6a; [chat.md](chat.md) §5; [data.md](data.md) §6.1 `agent` |
| 77 | «现在intent里的sandbox agent也可以用同样的机制，sandbox是切断网络等隔离起来绝对防止信息外发» | Later, not now and not designed: a sandbox agent by the same mechanism (section 9.2) | section 9.2 |
| 79 | «b 我觉得b逻辑上更简单» | An idle worker with a task assigned and not started is reminded in that task's thread, as for a task it is doing. Two cases only: a worker that has a task; a worker that has none | [runtime.md](runtime.md) §6 |
| 80 | «启动中系统知道？ui上启动中不让按关闭不就行了» | **Replaced by decision 86 below.** It was: While a manager or teamlead has a start request pending, or an agent is starting, Close is disabled. A close request is refused with the reason: “It is starting. Close it once it has started.” The pending start stands | [inputs.md](inputs.md) §2.4; [permissions.md](permissions.md) W29, T16, X11 |
| 81 | «系统机制不变 底层是新的id 但是人类识别用的ixx的id保持一致 怎么样»; «任务编号本身系统id也是独立的吧，那新的intent里从头开始更好理解吧» | Superseding makes a new intent with the same display number. Task numbers start again at 1. The page groups earlier attempts under the present one. A split gets a new number | sections 5.1, 7.2; [data.md](data.md) §6; [permissions.md](permissions.md) W15–W16 |
| 83 | «直接改成加队列吧 队列的实现用什么»; «等等 我的理解是这个队列是sidecar用的 sidecar读取然后安排agent 所以读取到关闭 能瞬间关闭 理解一致吗»; «准确说是个订阅模型？sidecar订阅主进程 ，然后自己内部queue？» | **Changed by decision 170 (2026-12-07)**: the sidecar keeps what it was given, in the agent's file, and asks for nothing; the subscription, the notices back and the one consumer stand. It was: The sidecar subscribes to the data service. What is sent to an agent is a row; a close the sidecar reads takes effect at once; the outcome comes back as a notice. The data service never calls a sidecar and waits, and applies each sidecar's notices in order (by its one consumer, decision 85). **The queue inside the sidecar, which this decision was first read as, is taken out by decisions 102 to 104: what waits is in the database, and the sidecar asks for one at a time** | [runtime.md](runtime.md) §2, §12; [code.md](code.md) §2, §5 rows 4, 5; [permissions.md](permissions.md) X6, X7, X18, X23, X25; [inputs.md](inputs.md) §1.3, §2.4 |
| 85 | «我原来的image是主进程只有一个pub 所有的事件都进去（或者分topi），sidecar订阅 是自己的事件就进自己的queue处理 ，不是的就丢弃？»; «回来就是一反向的，sidecar—》主进程的queue的意思？»; «两个方向在主进程里是2个queue还是1个». The sketch: in the main process a box "event 分发" fed from outside, with a line to each sidecar; each sidecar has its own queue before its agent; arrows from the sidecars back to a box "接收用 queue" in the main process, which feeds "单一消费者" | **Changed by decision 170 (2026-12-07)** in what the dispatch sends: `give`, when a delivery is written and at every `hello`; there is no `owed`, `more`, `ask` or `take`. One dispatch, one queue and one consumer stand. It was: In the data service, out: one dispatch, no queue; it reads from rows and sends to that agent's sidecar only (`owed` at a binding, `more`, and `ask` in answer to a `take`) (not to all for each to discard: a blind worker's sidecar must not receive another agent's content). In: one queue for the whole data service and one consumer, which alone writes what is so, binds, publishes and spawns. No task per agent. The dispatch needs no list of recipients: the agent is on the request's row, and the connection is the consumer's map | [runtime.md](runtime.md) §12.1 item 4, §12.7, §12.8; [code.md](code.md) §2, §4.3, §5 row 5; [permissions.md](permissions.md) X6, X18, X25 |
| 86 (2026-12-01) | Recorded on the intent, replacing decision 80 | **Changed by decision 170 (2026-12-07)** in its words only: the close is given at the start's `hello` with everything not ended, and the sidecar begins a close at once. It was: A close asked while an agent is starting waits as a row (a waiting close delivery): no refusal, and the page does not disable Close. It is handed when the start binds, first in what is owed, and the sidecar closes at once, writing no prompt. There is no way to call a start back. A sidecar that never connects: the data service carries the close out when the launch deadline fails the launch | [inputs.md](inputs.md) §2.4; [permissions.md](permissions.md) W29, T16; [runtime.md](runtime.md) §12.2, §12.6; [sidecar.md](sidecar.md) §2.7 |
| 87 (2026-12-01) | «一定要按时间来定吗？» | Time limits, first version: events first. Two deadlines only: one launch deadline that covers the launch up to the harness being up (the sidecar has no limit of its own on the harness's start), and a short forced end at a close, a few seconds. No deadline for a prompt written and not confirmed: it is settled by an event (the harness's confirmation, the turn's end, the sidecar's or the harness's death, the user's close; "the user's stop" stood here until decision 137) and the page shows how long it has been in progress. The other times the user sees (`lost` after silence, observing again, the quota check) take the design's values and are replaced by an event wherever one exists | [sidecar.md](sidecar.md) §2.7, §4.4, §6.1, §14.5 |
| 88 (2026-12-01) | Recorded on the intent | A sidecar that holds its lock and does not answer is ended by the user's sweep alone, never by the machine service. A harness that lives on after its sidecar is certainly gone is ended by the machine service itself: that one process, after its pid and start time are checked again | [sidecar.md](sidecar.md) §2.6, §2.7, §6.5 |
| 89 (2026-12-01) | Recorded on the intent, confirmed after questions | **Changed by decision 177 (2026-12-07)**: one rule for every error that means the harness cannot be used now; the message whose turn failed so is to do again; no reset time. "workriver sends no prompt of its own" stands. It was: An agent leaves `waiting_quota` by itself when its harness says the account may be used again: it is `idle` again, its sidecar takes, and waiting messages are handed by the ordinary rule. workriver sends no prompt of its own. Stated limit: the message whose turn hit the limit is not sent again | [sidecar.md](sidecar.md) §8.2; [runtime.md](runtime.md) §6 |
| 90 (2026-12-01) | Recorded on the intent | A restarted agent is told so by one system message in its place | [sidecar.md](sidecar.md) §9; [runtime.md](runtime.md) §7 |
| 91 (2026-12-01) | «不能转化成UI元素吗»; «先按拒绝做吧» | A model's question to the user is a card answered on the page; one marked secret is refused. An MCP server's form is refused for now | [sidecar.md](sidecar.md) §5.5; [inputs.md](inputs.md) §2.3 |
| 92 (2026-12-01) | Recorded on the intent; of the card, «auto模式这个可以» | **This version supports `auto` only** (the user, 2026-12-06: «这一版做成只支持auto»; [runtime.md](runtime.md) section 9). The first record here, "Codex keeps `ask` and `auto`", said more than the user's answer, which was about the card under `auto`. Under `auto` a denial by the automatic review is a card with one action, "approve one retry": it records consent only, the original command stays declined, a retry is reviewed again. A review that timed out is a notice. Stated limit: the card does not show what came of the retry | [sidecar.md](sidecar.md) §5.1, §5.5; [inputs.md](inputs.md) §2.3 |
| 93 (2026-12-01) | «不正常退出按进程树我能理解»; «进程树可以» | At a close the harness is first asked to exit the normal way; what is still there and is tied to the agent by the process tree read while the harness lived, or by its session, is ended, marker readable or not, each after its pid and start time are checked again. A crash goes by the marker | [sidecar.md](sidecar.md) §6.1, §6.4; [runtime.md](runtime.md) §5 |
| 94 (2026-12-01) | Recorded on the intent | When a dead agent is recovered, what its previous start left is ended before the new start, and the restart message says so | [sidecar.md](sidecar.md) §6.4, §9; [runtime.md](runtime.md) §7 |
| 95 (2026-12-01) | «死掉的时候显示个重启按钮不就行了» | After the user force-ends an agent that does not answer, it stays ended and its line shows a start button; it is not started again by itself. A manager or a teamlead that really crashed is still recovered | [sidecar.md](sidecar.md) §6.4; [runtime.md](runtime.md) §7 |
| 96 (2026-12-01) | «CODEX_THREAD_ID 这个环境变量呢»; «加上» | For Codex, `CODEX_THREAD_ID` equal to the agent's session is a second marker: an extra clue, within its stated limits. **Removed on 2026-12-06** | [sidecar.md](sidecar.md) §6.1 to §6.3, §10; [runtime.md](runtime.md) §5 |
| 97 (2026-12-01) | «codex的事件不是记录在sqllite里吗？»; «那就做办法1 办法二那个不要» | **Its crash sweep is set aside on 2026-12-06** (below, the user's «b»). It was: the recorded `tool` event keeps the command's process; a crash sweep also takes the session of each recorded command process. Nothing is listed by working directory; the page says what is left can be ended by hand or by restarting the machine | [sidecar.md](sidecar.md) §4.3, §6.3, §6.4 |
| 98 (2026-12-01) | «sqllite不要删字段 返回的全部都保存下来» | The sidecar's file keeps what the harness returns whole: each frame as received, beside the mapped fields | [sidecar.md](sidecar.md) §4.1, §4.3, §7 |
| 99 (2026-12-01) | «我要的就是完整的输出 结果上是完整的原始帧就可以» | What is kept whole is the complete output: the completed item's frame. A streamed delta keeps its mapped text and no raw frame | [sidecar.md](sidecar.md) §4.1, §7 |
| 100 (2026-12-01) | «他也应该走审批一条路吧 只不过是带有时限的审批 不然还得造一条单独的路径？»; «加个timeout 过期就自动作为拒绝记录» | The card of a denial goes the same path as every approval, with a time limit: unanswered at the limit it is settled as declined by the sidecar, and nothing is sent to the harness. **1 minute** in the first version, adjustable in one place. While it is open it is a pending approval like any other, under "needs you", with no idle reminder for its agent, no close of a finished team's teamlead and no `intent done`. It holds back `team finish` while it needs the user (§5.2). It never holds its agent | [sidecar.md](sidecar.md) §4.5, §5.5, §14.5; [inputs.md](inputs.md) §2.3 |
| 82 | «这种情况task drop掉 然后新建task的流程是不是更简单？» | A blind review is assigned once. To change reviewers, drop the task and make a new blind review with its own thread and a new worker | section 5.4; [permissions.md](permissions.md) T6a |
| 102 | «为什么要看agent空闲？？»; «sidecar里不是有queue？»; «实装暂停 fable完整查看设计 审查有没有不符合新的投递模型的旧设计残留» | **"When it asks" is set aside by decision 170 (2026-12-07)**: the sidecar judges it itself and asks nobody. The data service does not wait for an agent to be idle and does not choose by an agent's state. That a message is given between turns is the sidecar's to state, when it asks (decisions 103 to 106; and 116: it is a condition, not a principle) | [delivery.md](delivery.md) §3; [runtime.md](runtime.md) §12.1, §12.5 |
| 103 | «整个消息投递没有明确的状态管理才是问题»; «我希望按照message的生命周期追溯整理，不要基于现在的系统设计是怎么样的» | Delivery gets explicit state management, built from one message's life traced from first principles, not from the design as it was. Who queues and who waits follows from the states | [delivery.md](delivery.md) §4 |
| 104 | «一条一条，加个优先度 1、2、3 优先度高的先投送» | **Set aside by decision 170 (2026-12-07)**: a delivery is given to the sidecar when it is written, and the sidecar keeps what it was given. One message at a time stays, as the sidecar's own judgement. It was: One at a time: what waits is in the database only; the sidecar asks for the next; the data service stores `handed` first and then gives it. A message has a priority; the higher is handed first, then by when it was written | [delivery.md](delivery.md) §3, §6; [sidecar.md](sidecar.md) §4.4 |
| 105 | «1最高»; «不由谁定，写死了 人高于manager高于teamlead高于worker 就是sidecar要消息 主进程按优先度，时间排序投递»; «那就4级» | **Changed by decision 170 (2026-12-07) in who compares**: the four levels stand; the sidecar compares, not the data service. It was: Four levels, fixed by who wrote the message and set by nobody: 1 the user, 2 a manager, 3 a teamlead, 4 a worker | [delivery.md](delivery.md) §5; [chat.md](chat.md) §2 |
| 106 | «我希望统一成一个机制» | Everything sent to an agent goes through one mechanism with one set of states: a message, a stop of the running turn, a close, the answer to an approval or a question | [delivery.md](delivery.md), whole |
| 107 | The page "a message's life", second draft, question 1 = a | A message "took effect" when the model gives its first output in the turn the message started, not at the turn's end. **Replaced on 2026-12-06** («现在的两步保留 条件改成or»): both kinds of evidence are kept and either is enough, the harness's echo of the message or the model's first output after it; one state, not two in sequence. **Restored by decision 180 (2026-12-07)**: the model's first output, and not the echo | [delivery.md](delivery.md) §5; [sidecar.md](sidecar.md) §5.2 |
| 108 | «a ；优先级的存储全部设计成数字» | A message written by the system has level 1, like the user's. The whole order is stored as one number (a close, a stop, an answer, then the message levels), not a kind that code maps to an order: smaller first, then the written number. The numbers are the design's: 100, 200, 300, 1000, 2000, 3000, 4000, with gaps | [delivery.md](delivery.md) §5; [data.md](data.md) §6.1 |
| 109 | Question 3 = a | Starvation of a lower level is not handled. The page shows each waiting message's place and how long it has waited | [delivery.md](delivery.md) §5; [chat.md](chat.md) §3.2 |
| 110 | «先按a做 简单» | After the user stops a running turn the agent takes the next waiting delivery by the ordinary rule; no "held by the user" mark and no "continue". Known: stopping and writing nothing makes the agent go on with what waits. For now | [delivery.md](delivery.md) §8 |
| 111 | Question 5 = a | **Its second sentence was removed on 2026-12-06** (only a message can be taken back); the answer to a take-back comes from the sidecar (decision 173). It was: The page offers "take back" for a waiting message only. A waiting stop or answer can be taken back by the mechanism and has no button now | [delivery.md](delivery.md) §7; [inputs.md](inputs.md) §1.5 |
| 112 | Question 6 = a | **Changed by decisions 170, 171 and 176 (2026-12-07)**: a role is one agent, so its next holder has its messages; a message to an agent that is closed does not end, it stays to do. It was: A message written to a role that still waits when the role's holder is closed or changes goes back to `unclaimed`, and the next holder gets it. One written to a named agent that is closed ends "not delivered: the agent is closed" | [delivery.md](delivery.md) §4, §8 |
| 113 | «先不做重发了»; «先不做» | Resending is not done: no transition, no button, no command, no word in a guide. What was built for it is deleted ([services.md](services.md) U10). Sets decision 71 aside | [chat.md](chat.md) §4 |
| 114 | Question 8 = b | When a message an agent sent ends "did not take effect", "cannot be confirmed" or "not delivered" for good, the system tells that agent: one system message. Such a notice that itself fails causes no further notice. (As first recorded it also covered messages the system wrote; decision 117 says those have no sender) | [delivery.md](delivery.md) §9 |
| 115 | The last question of the page = a | **Replaced by decisions 117 and 118.** (It was: when the writer of a failed message cannot be told, the failed message appears under "needs you") | [delivery.md](delivery.md) §9 |
| 116 | «那就打断啊 当时为什么有这个rule？»; «以后设计整个这个规则都不要。 现在按照(一) 只针对刚才那个窄缝。做» | **Its "now" no longer arises (decision 170, 2026-12-07)**: the one loop that judges "free" is the one that writes, so there is no window. Its correction of the record and its "later" stand. **Decision 33 is superseded by this one**: "an @ never interrupts a running turn" (decision 33) was the manager's proposal of 2026-11-30, which the user agreed to that day («可以», to the manager's «这条按"不打断，等空闲"可以吗？») and reversed on 2026-12-02 with the words above. (An earlier wording here said it "was never the user's": wrong, the user had agreed.) Now: a message is given between turns in the ordinary case, because the sidecar asks when its agent is free; when the agent started a turn between the asking and the giving, the sidecar writes the message all the same (under Codex it joins the running turn): no refusal, no "not written", no notice. Later, not now: the condition goes and messages may be written into a running turn | [delivery.md](delivery.md) §8; [sidecar.md](sidecar.md) §4.4, §5.3 |
| 117 | «谁发的告诉谁啊» | One rule for what did not get through: whoever sent it is told, nobody else. A message the system wrote has no sender. A sender that can no longer be told: nothing further. Replaces 115 | [delivery.md](delivery.md) §9 |
| 118 | «人发的needs you ， anget发的告诉他不行了» | Completes 117: what the user sent and did not get through appears under "needs you", besides its state; what an agent sent: that agent is told by the one system message of 114 | [delivery.md](delivery.md) §9; section 5.2 |
| 119 | Confirmed 2026-12-02 | **No longer arises (decision 170, 2026-12-07)**: an entry not begun is still to do; and what a dead start left is said by the agent's next start from the agent's file (decision 172). It was: The base rule changes: an attempt is recorded before it is made, and a delivery has **at most one attempt that may have reached the object**. A delivery whose attempt provably was not made (its sidecar reports it wrote nothing) goes back to `waiting` with its numbers and is taken again: a message only; an answer or a stop ends `moot` with the reason. What was handed to a sidecar that is gone is `unknown`. Nothing is judged from the rows a dead start wrote in the agent's file: not what became of a thing handed to it, not which processes it left. The file is the agent's: rows not yet sent are sent, and the next start goes on writing it. `harness.json` and `launch.json` are records of processes and are read as before ([services.md](services.md) U16). Written with an outcome not known stays `unknown` and is never given again by itself. | [delivery.md](delivery.md) §3 (R5, R7), §5 |
| 120 | Confirmed 2026-12-02 | **Replaced on 2026-12-06**: a stop is done when its interrupt has been written or the turn has ended, whichever comes first; nothing is concluded about why the turn ended. Before: a stop that was written while its turn ended another way ends `no_effect` (tried, and known not true), not `moot`. The page says "did not take effect: the turn ended another way" | [delivery.md](delivery.md) §5 |
| 121 | Confirmed 2026-12-02 | A stop may end `unknown`: it was written, and then the harness died or the outcome is in doubt. `unknown` is no longer for a message and an answer only | [delivery.md](delivery.md) §5, §8 |
| 122 | Confirmed 2026-12-02 | **Removed** ([services.md](services.md) U15: a sidecar is never older than its machine service). It was: the sidecar states in `hello` which kinds of request and which shapes of answer it can carry out, and is handed only those | — |
| 123 | «不处理» | After a loss of power that loses the sidecar's "about to write" mark, one message that was written goes back to waiting and is written twice. Known and accepted: one duplicated message, nothing damaged, nothing lost. Not handled: no `fullfsync`, no measurement for it | [sidecar.md](sidecar.md) §4.1 |
| 124 | Confirmed 2026-12-02 | (`moot` is `not_done` since decision 170.) What the user sent and did not get through is under "needs you" with no condition by kind (a stop or an answer that ended `moot` too), and leaves when the user has read it, by the read record of a message that @s the user; nothing is deleted. That record (`chat_read`) could not carry the thing itself; settled by decision 125 | [delivery.md](delivery.md) §9; section 5.2 |
| 125 | Confirmed 2026-12-02 | A system message means "know it"; "needs you" means "do something". What the user sent and did not get through is told by one system message that @s the user, posted in the unit that writes the end: the same act as for an agent sender. It is under "needs you" only as any unread message that @s the user, and leaves when read (`chat_read`, unchanged). "Needs you" has three kinds (**later extended** by U24 and U26 and the decisions in [page.md](page.md) 7.2). Where the message is posted for an answer, a stop or a close is settled by decision 127 | [delivery.md](delivery.md) §9; section 5.2 |
| 126 | «先不设上限» | **No longer arises (decision 170, 2026-12-07)**: an entry not begun is still to do and nothing returns. It was: The returns of a delivery to `waiting` across an agent's starts are not bounded for now. The row keeps the count, the page shows it, and a take-back ends it | [delivery.md](delivery.md) §4 |
| 127 | Confirmed 2026-12-02 | The notice that a delivery did not get through is posted where the sender did it, one rule for every kind: a message, in its own place (channel and thread); an answer, in the thread of the approval or question card it answers; a stop or a close, in the channel where its agent is (its intent's; the project's for a manager), in no thread | [delivery.md](delivery.md) §9 |
| 128 | «行»; «替换»; «可以»; «可以»; «行 先这么做» | The page's choices. A task's name is its intent's number and its own (`i14#5`). A task's thread replaces the channel in the right column. A third switch, "agents", in the middle. Code shows one line at a time. The other projects' needs-you count stands beside "← 所有项目" | The page's own design (N4) |
| 129 | «原来的backlog没啥用。 合并成待办吧。 左侧是已经开始了的（包含准备委派） 待办就是原来的roadmap»; «a» | The left column lists the intents that have started: drafts being prepared for delegation, and delegated ones. The project's to-dos are the ordered list of what has not started: the old roadmap, with the old backlog merged into it; the manager's own notes are rows of the same list. A to-do is a light record (a title, a few sentences, its place in the order). The user and the manager add one. "Start" turns it into an intent draft that carries its title and text, and the to-do is gone | Section 5.1; [data.md](data.md) §6.1 `todo`; [permissions.md](permissions.md) W18, W18a, R21 |
| 130 | «你把intent的size tag丢了»; «标签现在没用» | An intent's size (S, M, L) comes back: on a to-do, carried to the intent at its start, shown on the intent's row on the left. Tags are dropped | Section 5.1; [data.md](data.md) §6.1 |
| 131 | «种类主要用于确认分支的前缀 应该是绑到unit上的»; «有强制力吗»; «行 spike也要，现在经常用» | An intent has no kind. The kind of work is the prefix of a line's branch, and it is enforced as in the present version: a line has a branch that is `feat/`, `fix/` or `chore/` and a name, never its base; a spike's is `spike/` and a name. A spike stays: an experiment whose code is never merged, closed with what was learned | Section 5.3, section 5.6; [permissions.md](permissions.md) T2, T12 |
| 132 | «行 ，不要叫丢弃 叫 aarchieve» | The three additions to the to-dos are confirmed: `intent add` stays; a to-do can leave the list without being started; an intent's size can be set on the intent. Leaving the list without starting is **archive**: `todo archive`, state `archived` (not "dropped", which stays the word of a task and a line) | Section 5.1; [data.md](data.md) §6.1; [permissions.md](permissions.md) W18 |
| 133 | «给agent的，和允许agent发的都长id only比较好吧？ 给agnet选择他会用哪个？»; «行 这都页面机器查表就行了 不会影响后台逻辑对吧» | Agents see and write full ids only: messages given to an agent, command output and arguments. A name such as `i14#5` exists only on the page, which draws ids as chips and turns names the user types into ids at sending; a lookup by the page, nothing in the data service, chat's `post` or the command line changes | [page.md](page.md) section 3.4; [data.md](data.md) section 3 stays |
| 134 | «行» (to «让manager开始他的时候呢») | Whoever starts a to-do, the user or the manager, one record card is posted in the project channel in the same transaction: "mgr 开始了待办《…》→ i16". It has no recipient: no delivery, not under "needs you". The page picks the new draft only when the user started it | [chat.md](chat.md) section 7; [data.md](data.md) §6.1; [page.md](page.md) 6.1 |
| 135 | «行» (to the manager's amendment of PROPOSED 19 of page.md) | The archived to-dos are listed under the open ones, folded, "已归档 (N)", newest first; an archived to-do can be **restored**: `todo restore`, by the user or the manager with the rights of archive, `archived` → `open`, at the end of the order | [data.md](data.md) §6.1; [permissions.md](permissions.md) W18, R21; [page.md](page.md) 6.1 |
| 136 (2026-12-03) | «a» | The fix for a bare URL in rendered Markdown (the user's report: `https://www.sss.com(123)` became one link) is done with N4's page, not on the present system. From the research: the present CJK boundary rule stays, a library says where a bare URL ends, and the earlier of the two is taken; no URL pattern of our own; plain text that is not Markdown uses the same detector. **Not confirmed**: which library (the manager recommends linkify-it 6.1.0; the researcher, Autolinker 4.1.5) | [page.md](page.md) 2, 21.4; the library: decision 147 |
| 138 (2026-12-04) | «行，用 Tauri 2» | The desktop client's shell is Tauri 2. The page stays one web build, used by the client and by a remote browser. No Electron, no second user interface | [client.md](client.md) 1, 2 |
| 139 (2026-12-04) | «行» | The client's embedded terminal is xterm.js with a pty owned by the client's process: a plain login shell. The user pastes commands there himself; a remote machine is reached by typing `ssh` in it. Built with N4's page, not before | [client.md](client.md) 4 |
| 140 (2026-12-04) | «对 我希望是分开» | The page server and the UI application are separate. The page service serves the page's files and the API from one origin; the client is a window that loads the page from it and carries only the window, the terminal and system abilities. A remote browser and the client see the same page | [client.md](client.md) 1; section 8 |
| 141 (2026-12-04) | «行» | The page gets its data only through `/api`, never by a shortcut inside the process, so that the page's files, and later the layer that serves its data, can be split out without changing the page. No split now | [page.md](page.md) 17 (P7), 21.1 |
| 142 (2026-12-04) | «这两条也可以» | **Its first half is set aside by U20** ([services.md](services.md): the client is a window and runs no workriver command). It was: when the daemon is not running, the client shows "service not running" and can start it. The local shell (the pty) can be called only by the client's own bundled terminal view; the page loaded from the page service cannot call it | [client.md](client.md) 3, 4 |
| 143 (2026-12-04) | «brew分成2个，这样远程机器不需要客户端» | Two brew packages: the core (the services, the sidecar, the command line, the page's files), on every machine; and the desktop client, optional, only where a window is wanted. **Not confirmed in detail** (the manager's reading): the core a formula, the client a cask that depends on it, in workriver's own tap | [client.md](client.md) 5 |
| 146 (2026-12-04) | «第一条 a，类似aws console的cloud console» | The terminal is a panel docked at the bottom of the client's window, as the AWS console's CloudShell: a button opens it, it collapses, its height is dragged, the page is above it. A separate window only if Tauri's several views in one window fail the client's first check. **Not confirmed** (the manager's reading): a maximize; no tabs for several shells in the first version | [client.md](client.md) 2 |
| 147 (2026-12-04) | «a» | Bare links in rendered text are found with the library linkify-it; the rule for CJK text directly after a link stays ours, on top of it. Completes decision 136 | [page.md](page.md) 21.4 |
| 148 (2026-12-04) | «a» | A blocking acceptance of N4: the new page left idle in WebKit (the client's engine) uses at most 1 % of one core; not met is not done. (The present page idles at about 33 % there, 4.7 % in Chrome) | [page.md](page.md) 21.4, 21.7 |
| 149 (2026-12-04) | «a» | A message written to the agent and not confirmed for more than 30 s shows an orange "may be stuck" hint beside it, pointing to stop and close; a hint only, nothing is done by itself. The unconfirmed state and its waiting time are shown always, a fact apart from the hint. 30 s is the manager's estimate, measured and adjusted when the real Codex is there | [page.md](page.md) 5.3, 21.9 |
| 150 (2026-12-04) | «a；另外这种情况应该开gate给我» | A command only the user can run gets no new kind of message: the agent writes it in a code block (every code block on the page has a copy button; the guide tells agents to write full paths), **and the agent opens a gate for the user for it** (the existing gate: under "needs you", holding what depends on it until the user decides). **Not confirmed in detail** (the manager's reading): the gate's text carries the command; the user runs it and then decides the gate; the agents' guide says to open such a gate instead of only naming the user | [page.md](page.md) 8.2, 21.9 |
| 151 (2026-12-04) | «a» | The memory of the data and page service's process is measured with and without a page connected and recorded in N4's acceptance report; no threshold for now | [page.md](page.md) 21.4 |
| 152 (2026-12-04) | The user, on signing the client | The first client is not signed with an Apple Developer ID: it comes from workriver's own brew tap, and the system's quarantine is handled at install. The user has a developer account, so the packaging leaves the place for signing and notarization. An agent never asks the user for credentials | [client.md](client.md) 5 |
| 153 (2026-12-04) | The user, on which systems | The first client is for macOS only: the user's decision, not a consequence of decision 143. On Linux the core alone is installed and the page is opened in a browser | [client.md](client.md) 2 |
| 137 (2026-12-03) | «sidecar接受停止 不应该是先扣下来 agent回复收到，sidercar执行停止吗»; «主服务扣住也一样，就是sidecar没收到回复的时候说我现在不接受吧？»; of a harness that never answers: «卡死了是别的问题？ 能检测到卡死吧，长时间没动静之类的» | **Held in the sidecar since decision 170 (2026-12-07)**: a stop is begun only when it can be carried out; there is no `take`. It was: **A stop is handed only when it can be carried out.** The sidecar's `take` states a turn that can be stopped only once the harness has named its turn (for Codex: the turn id is known, so the interrupt can be written). Given earlier, while a prompt is written and not yet answered, the stop waits in the database ("not delivered", waiting); the harness's answer changes the situation, the sidecar takes again and the stop is carried out. This replaces the merged behaviour (the stop read at once, nothing written, the turn ended, the stop "not delivered: that turn has ended") and the designer's reading of the same day (the stop "took effect"): in that window the harness most likely runs the prompt, so neither was true. Consequences: a stop settles no unconfirmed prompt, so decision 87's list loses "the user's stop"; if the harness never answers, the stop keeps waiting and the prompt stays in progress, and the way out is the close. A stuck harness is another matter: the time a prompt has been unconfirmed is known and shown, and nothing is settled by it (decision 87 stands). **Not confirmed, the manager's proposal for the page's build**: past a threshold (30 s unconfirmed, say) the agent's line says it may be stuck, with close beside it; display only | [delivery.md](delivery.md) §3, §7; [sidecar.md](sidecar.md) §3.3, §4.4, §4.5, §5.2, §12.2, §14.1.1; [runtime.md](runtime.md) §12.1; [inputs.md](inputs.md) §4; [page.md](page.md) |
| — | The manager's decision from the base rules, 2026-12-03 (not the user's) | **No fence.** "A close of (agent, start) was asked and not withdrawn" is the delivery rows: a close of it not ended, or `effect`. The agent row's `closed_by` and `closed_try` go: who closed is that row's sender (the user's first); `closed_generation` and `close_outcome` stay, written when the close is accounted for. A close is not taken back. Nothing is remembered when a close is written: `project.manager_closed_try` and X24 go, and X12 reads the user's close of a manager from its row | [data.md](data.md) §6.1; [permissions.md](permissions.md) X12; [inputs.md](inputs.md) §2.4; [runtime.md](runtime.md) §12.4, §12.6; [delivery.md](delivery.md) §5, §8 |
| — | The manager's decisions in the fix rounds of the agents' runtime, 2026-12-03 (not the user's) | **Its first sentence is withdrawn by the user (2026-12-09)**: a report that cannot be applied is a fault of ours, logged, and nothing counts or passes over it. It was: the report three bindings in a row ended on is passed over, as read past with its fault logged (the binding's normal end breaks the count). **A position is in a file identity**: (the file's identity, sequence number) per agent ([services.md](services.md) 5.1), so a copy put back or a file made again is read from its own start. Which processes a dead start left is not judged from the rows it wrote in the agent's file; what it left of its deliveries is said by the agent's next start from that file (decisions 170, 172). The file is the agent's: rows not yet sent are sent, and the next start goes on writing it. `harness.json` and `launch.json` are records of processes and are read as before ([services.md](services.md) U16; the user's «b», section 3.4) | [sidecar.md](sidecar.md) §3.5, §8.2 |
| — | The designer's readings from the base rules for slice N2.2, 2026-12-03 (not the user's) | ~~A stop carried out on a running turn with nothing to interrupt took effect~~: **withdrawn, wrong, replaced by decision 137.** The reading made the attempt and then called its having written nothing an effect; in that window the harness most likely runs the prompt. **Whatever answers "not known" for an agent owes the next look**: the runtime sends it, and the consumer keeps no timer for an agent the machine does not show dead. **A sweep that was started always reports its end, a failure included**; the consumer keeps no deadline for one. Left to the user: what the data service's process does when its consumer's thread has ended | [sidecar.md](sidecar.md) 4.5, 2.6, 12.1, 12.2 |

**Numbers 154 to 169** are the user's decisions of 2026-12-04 to 2026-12-06 as the intent's
record counts them. This table carries no row for them; the files that cite one have its
words or its rule in the place named here. The others of that range are cited by no number (169 is the first row of the table of 2026-12-06 below).

| # | Day | What the files cite it for | Where it stands |
|---|---|---|---|
| 154 | 2026-12-04 | A process the tree or a session ties to a start is ended without its environment being read, and a workriver an agent started under itself is ended with it | [sidecar.md](sidecar.md) §6.0, §6.1; [runtime.md](runtime.md) §5 |
| 161 | 2026-12-05 | The cautious mode for an answer on a Codex version the cases were not run on; lifted by the user on 2026-12-06 | [sidecar.md](sidecar.md) §14.1.3, "Questions for the user and decisions", row 19 |
| 162 | 2026-12-05 | The Codex version the measurements are of | [sidecar.md](sidecar.md) §14.1.3, "Questions for the user and decisions", row 17 |
| 163 | 2026-12-05 | The tests that need the real Codex are run when needed, without asking each time | [sidecar.md](sidecar.md) §14.1.3, "Questions for the user and decisions", row 14 |
| 164 | 2026-12-05 | workriver sets nothing of Codex's question feature | [sidecar.md](sidecar.md) §14.1.3, "Questions for the user and decisions", row 18; §5.5 |
| 165 | 2026-12-05 | The user is reminded when Codex's question feature is off; where the page shows it is N4's | [sidecar.md](sidecar.md) §14.1.3 |
| 167 | 2026-12-06 | «测试应该记录usecase，输入什么给codex， 然后期待什么行为»: a harness's behaviour is tested by use cases, and nothing recorded is kept as evidence | [sidecar.md](sidecar.md) §14.1.3 |
| 168 | 2026-12-06 | No CI until after the cutover to main; until then the cases are run by hand. **Changed by the user on 2026-12-09**: a workflow that runs the whole suite of next exists since 2026-12-09 at the user's word («让opus现在实装一个跑全量的workflow 以后看cicd的结果», «opus本地照样跑测试，需不需要复查靠cicd»); it installs no harness. Nothing else of CI comes before the cutover: the harness's use cases are still run by hand | [sidecar.md](sidecar.md) §14.1.3 |

**Decided by the user on 2026-12-06**, on what is sent to an agent and on the seam to a
harness. Where a row above says otherwise, these hold.

| The user | What it decides | Where |
|---|---|---|
| «为什么要去证实不证实？ 结束 把状态传过 画面上的agent页面能看到 teamlead也能看到交付物 不是吗？»; «去掉» | workriver does not verify what the harness did with an answer. An answer written is shown as answered; what follows is in the agent's output. The exact Codex version gate goes | [sidecar.md](sidecar.md) §5.5, §14.1.3 |
| «现在的两步保留 条件改成or»; «按照之前的or原则» | **Changed by decision 180 (2026-12-07)**: a message took effect at the model's first output, and at nothing else. It was: A message is delivered at the first of the two he named, the harness's echo and the model's first output after it (and, not his words but the design's for a harness with no echo, the end of the call that wrote it). One state, for every harness, with no separate rule for one that has no echo. Replaces decision 107's two steps in sequence | [delivery.md](delivery.md) §5 |
| «可以» | A stop is done when the interrupt has been written to the harness or the turn has ended, whichever comes first. Nothing is concluded about why the turn ended. Replaces decisions 120 and 121 | [delivery.md](delivery.md) §5 |
| «可以» | **No longer arises (decision 170, 2026-12-07)**: the sidecar keeps it until it can be done or cannot. It was: An answer or a stop that its sidecar reports as not attempted ends `moot` at once with its reason; only a message goes back to waiting | [delivery.md](delivery.md) §5 |
| «可以» | Only a waiting message can be taken back; an answer, a stop and a close cannot once sent. Decision 111's "by the mechanism" goes | [delivery.md](delivery.md) §7 |
| «这一版做成只支持auto» | This version supports the `auto` approval mode only: every agent is started and resumed under it, the mode is no choice of the user's and is never changed at a resume | [sidecar.md](sidecar.md) §5.1 |
| «我的意思是workriver启动的时候查一下本机的设置 然后通知user»; «workriver可以只读。 禁止sidecar发送给harness» | Whether Codex's question feature is on is read once, read-only, from Codex's configuration on the machine when workriver starts there, and the user is told when it is off. Nothing read from that file is sent by a sidecar to a harness | [sidecar.md](sidecar.md) §14.1.3 |
| «去掉» | `CODEX_THREAD_ID` as a second marker goes: leftover processes are found by workriver's own marker, or by the `harness.json` record. Replaces decision 96 | [sidecar.md](sidecar.md) §6.2 |
| «b» | **Changed by decisions 170 and 172 (2026-12-07)**: the next start of the agent reads the entries of the agent's file and says what a dead start left of them; the data service and the machine service still read nothing of that file for a delivery, and leftover processes are still found by the marker. It was: Nothing is judged from the rows a dead start wrote in the agent's file: not what became of a thing handed to it, not which processes it left. The file is the agent's: rows not yet sent are sent, and the next start goes on writing it. `harness.json` and `launch.json` are records of processes and are read as before. The sweep before a start finds leftovers by workriver's own marker, or by the `harness.json` record, and reads no tool rows. Replaces decision 97's tie by tool rows | [sidecar.md](sidecar.md) §6 |
| «去掉，8b 8c可以» | "Read, not answered" is not tracked: an agent's post always names where it goes. The try counters reduce to "closed by the user" and as few counters as hold: only the user's close uses up the start requests made before it | [chat.md](chat.md) §3.2; [data.md](data.md) |
| «这个做»; «不需要» | Evidence records the commit at the time of delivery and shows it; no judgement of "stale", and no label "self-reported" | [page.md](page.md) |
| «本来acp就是正式的路径， codex和claude code不官方支持才做的单独适配啊»; «现在workriver用到的接口 都必须acp能实现»; «我说的是必须能通过acp实现 包括 使用acp的扩展» | ACP is the general path to a harness; Codex and Claude Code have adapters of their own because they do not support it officially. Everything workriver uses of a harness must be reachable through ACP, its extension points included | [sidecar.md](sidecar.md) §10.2 |
| The user, 2026-12-06, on the mode of an ACP agent | On an ACP agent workriver neither forces nor chooses a session mode; the mode the agent itself reports is recorded and shown on the agent's row; the agent is started whatever it is. "`auto` only" is what workriver sets on the harnesses it can set | [sidecar.md](sidecar.md) §10.2; [data.md](data.md) `agent.runs_mode` |
| The user's decisions U1 to U26, with their words in [services.md](services.md) section 1 | One database on one always-on machine, behind one data service that holds every record and runs every rule; a page service; a machine service on every machine, a process of its own. The user signs in on the page with a password; the command line carries nothing of the user's. The client is a window given the page service's URL and runs no workriver command. The merge queue and resending are deleted. A machine service that restarts restarts its sidecars, ending those of before itself (decision 88 changes for that case). Which processes a dead start left is not judged from the rows it wrote in the agent's file (what it left of its deliveries is said by the agent's next start: decisions 170, 172). The file is the agent's: rows not yet sent are sent, and the next start goes on writing it. `harness.json` and `launch.json` are records of processes and are read as before. "Generation" is only the number of a start. A sidecar's notices go up the machine service's one WebSocket; the sidecar's own file keeps its SQL in the sidecar's package. An expired authentication (ssh's or a harness's, every 20 hours) is shown under "needs you" and the user renews it; the client says when it cannot reach the page service | [services.md](services.md); [sidecar.md](sidecar.md) §1, §2.6, §4.1 |

**Decided by the user on 2026-12-07**, on how a thing sent to an agent reaches it. Where a
row above says otherwise, these hold. 171 to 178 and 180 to 186 answer the designer's
questions on [delivery.md](delivery.md).

| # | The user | What it decides | Where |
|---|---|---|---|
| 170 | «感觉还是删掉的sidecar自己的缓存导致有问题»; a sketch: data service, machine service, a "sidecar queue" above the sidecar above the harness, the thing written into the queue and "took effect" reported back up; of the queue «文件»; «机器服务不直接加 而是让sidecar加呢»; «文件名是id。sqllite或者id。jsonl， 这样永远知道这个sidecar的所有代都是看一个文件？»; «文件里的event本身有优先级，这个优先级的判断逻辑只保留在sidecar这里 理解一致吗？»; of `more` and the sidecar asking for the next: «留是因为你一直绕在现在的设计里»; «换人 还是同一个id，只不过是不resume的代不行吗？»; of what the page must tell apart: «现在的一大堆处理不就是为了显示这些？»; «为什么只看眼前的问题 我说过从第一性原理思考吧» | Delivery is designed again from the needs. A thing sent to an agent is given to its sidecar, which keeps it in the agent's file, one file per agent for all its starts, written by the sidecar alone. The sidecar alone decides when it is done and which first, by the number each thing carries. A role's holder is replaced by a start of the same agent that does not resume. The page does not tell a waiting thing in the database from one in the file. Not the user's, the designer's: what is given is the thing itself and not a notice to fetch it; "received" is not reported; the sidecar looks at its file at its events and once a minute (decision 177), not at a shorter fixed interval; a take-back is the same message given again marked void | [delivery.md](delivery.md), whole |
| 171 | Of messages not begun when their agent is closed: «留着»; «留着的话DB显示是没结束对吧？» | They stay to do. The row does not change; the page shows the thing's state and the agent's state side by side. If the agent is started again they go on | [delivery.md](delivery.md) §8 |
| 172 | Of an agent that died and is never started again, with a thing under way: «数据库什么状态？ 有没结束的记录？ UI上显示Agent已经死了，但是有没结束的记录不就行了？»; «第二条可以»; «sidecar和agent还是一死都死吧？» | The row stays "in progress" beside a dead agent; nobody ends it and its sender is not told. The agent's next start, if there is one, says "cannot be confirmed" from the file, and then the sender is told. A sidecar and its harness still die together | [delivery.md](delivery.md) §5, §8 |
| 173 | Of a take-back that has no result at once: «可以» | Taking back marks the message; whether it was taken back or had begun is known when the sidecar states it | [delivery.md](delivery.md) §7; [inputs.md](inputs.md) §1.5 |
| 174 | Of a machine that is cut off going on with what its files hold: «可以» | What was given before the cut goes on and is stated when the machine is back. A stop, a close and a take-back do not arrive meanwhile | [delivery.md](delivery.md) §8; [services.md](services.md) §6.3 |
| 175 | Of a lost file doing one thing again: «可以» | Not handled. Only what the lost file had begun or ended with its statement not yet arrived can be done again | [delivery.md](delivery.md) §8 |
| 176 | Of the manager's id existing from the project's creation and the teamlead's from the intent's: «可以» | A role's agent row is made with what it is the role of. A message to a role never started waits for it | [delivery.md](delivery.md) §4; [data.md](data.md) `agent` |
| 177 | «不需要特殊的规则，agent api error（额度用完，api认证失效等等） 都直接每分钟查一次不就行了？ 又不用额度 sidevar反正也没事做？»; «第7条，sidecar知道文件里有没有没处理的消息，sidecar除了有事件 1分钟定时读文件，有消息就尝试唤醒agent呢»; «主要是 看文件尝试唤醒 能对应：。如果某种错误没有"问一句"的办法，那一种就只能靠别的方式恢复 而且也不会发送莫名其妙的系统消息»; «那就是falllback的逻辑。 有接口问接口，没接口发消息试» | One rule for every error of a harness that means it cannot be used now, the quota used up and an expired sign-in alike. Besides its events the sidecar looks at its file once a minute; when a message is to do it asks the harness by the harness's own read where there is one, and where there is none it tries with the waiting message. workriver sends nothing of its own making. The manager's reading, told to the user: the message whose turn failed so is not done and stays to do; the reset time and the 30 minutes go | [delivery.md](delivery.md) §5, §10; [sidecar.md](sidecar.md) §8.2; [runtime.md](runtime.md) §6 |
| 178 | Of ended entries in the file: «sqllite不会膨胀？»; to "an ended entry keeps its id and result, its text is cleared": «可以» | An ended entry keeps its id and its result and loses its content | [delivery.md](delivery.md) §4 |
| 179 | «都是系统内，不需要考虑和数据服务的数据不一致？» The manager's answer, which the user did not dispute | (The manager's answer, not disputed.) Nothing compares the database with an agent's file and nothing repairs one from the other: the database only lags. On 2026-12-13 the user let this go on as it is for now («14条 先这么推进») | [delivery.md](delivery.md) R6 |
| 180 | Of when a message took effect, asked with the rule of decision 177 given as its reason: «这个和第7条完全是不同的问题，完全是codex的问题，不要硬凑到一起。 按照第一段输出» | A message took effect at the model's first output after it: not at the harness's echo, not at the return of the call that wrote it. This is a rule of its own and does not rest on decision 177; that Codex echoes a prompt and then fails the turn is a fact of that adapter ([sidecar.md](sidecar.md) 8.2). The manager's reading of his words, as decision 107 had it: nor at the end of the turn, so a turn that ends with no output did not take effect. In the manager's reading of 2026-12-23 (not confirmed by the user), a tool call of the model that the harness shows only as a request to the user is the model's output too. Changes the decision of 2026-12-06 (the echo or the model's first output, whichever comes first) | [delivery.md](delivery.md) §5 |
| 181 | Of an agent out of quota with nothing to do, which stays shown as waiting until a message comes: «可以» | No second rule: nothing is asked while no message is to do | [delivery.md](delivery.md) §8 |
| 182 | Of clearing an agent's "cannot be used" mark when another agent of that machine and harness finishes a turn: «现在sidecar知道每个agent的状态了，完全能做到每个agent状态单独显示。 而且现在即使额度没了 认证没了 也能继续接受消息，回复之后sidecar会让harness继续。 理解有问题？» | The manager's reading, told to the user: the rule goes whole, for the quota and for an expired sign-in. An agent's mark is set and ended by its own sidecar alone; each agent's state is shown by itself; nothing of one agent is concluded from another. An agent with nothing to do stays shown as it was until a message comes. Changes the user's «a» of 2026-12-06 on one success clearing all ([services.md](services.md) U26). On 2026-12-13 the user let this go on as it is for now («14条 先这么推进») | [runtime.md](runtime.md) §6; [delivery.md](delivery.md) §8 |
| 183 | Of the four places the designer listed where a state comes from elsewhere than the agent's own sidecar: «4条都可以» | The four stay. A machine that is cut off shows its agents lost ([services.md](services.md) §6.3). An expired sign-in is one "needs you" line per machine and harness, with how many agents carry it ([page.md](page.md) §7.2; services.md U26). A machine's harness is shown out of quota while an agent there is ([data.md](data.md) `machine_harness`). The idle reminders look at the team's state ([runtime.md](runtime.md) §6). (The designer's note:) the first is a state taken from the machine's connection; the other three are sums or conditions and conclude nothing of one agent from another, so decision 182 stands beside them | As named |
| 184 | Of a manager whose machine is changed and changed back, which does again what its old file still held to do; asked «会丢消息？» (the manager's answer: nothing is lost, things are repeated): «换机器再会回来可以重复。 标注成已知问题» | A known issue, of decision 175's class. No mechanism | [delivery.md](delivery.md) §8 |
| 185 | Of where a manager runs: «这个项目在哪台机器上 需要这个设置？ 或者说需要设置的是manager在哪台机器上 不是项目？»; to the manager's proposal that the field moves from the project to the manager and the page names it so: «改» | The machine a manager runs on is a field of the manager's own agent row, set by the user, the always-on machine by default, changed while the manager is closed or stopped. `project.machine_id` goes; a project is on no machine. Changes U23 in where the field is held. The designer's: the command `manager machine`, its row W2a, the page's words "where the manager runs" | [data.md](data.md) §2, §6.1; [permissions.md](permissions.md) W2a; [page.md](page.md) |
| 186 | Of the page's word for a role never started, asked whether "not started" is right: «那就代数» | The manager's reading: the page shows an agent's start number, the count of its starts, on the agent's line; 0 says it never started. No word and no state of its own for "never started". The designer's: at 0 the line shows no state word, so that it does not read as closed by somebody | [page.md](page.md) §5.3; [data.md](data.md) `agent.generation` |

**Decided by the user on 2026-12-12 and 2026-12-13**, before the cutover to main. Where a
row above says otherwise, these hold.

| The user | What it decides | Where |
|---|---|---|
| 2026-12-12, «a，那个是harness该做的» | workriver keeps an agent from acting as the user through workriver's own ways (its API, its command line). It does not defend against an agent of the user's own account that reads or writes workriver's files directly: that is the work of the harness's sandbox | [permissions.md](permissions.md) §1.1 |
| 2026-12-12, «a» | A Claude agent goes on reading the settings and hooks of the folder it works in | [permissions.md](permissions.md) §1.1; [sidecar.md](sidecar.md) §5B.5 |
| 2026-12-12, «一起做完» | Several machines (N5) are built before the cutover: `next` replaces `main` once, with several machines working | section 9.2; [services.md](services.md) §11.4 |
| 2026-12-12, «a» | On the day the old system's agents are wound down first (deliver or stop; what is open is written down), the old service is stopped, the new one started, and projects and open work are entered again by hand. The two never run side by side | [services.md](services.md) §11.4 |
| 2026-12-13 | Join all three machines on the day. Use one project on day one and enter the others on day two | [services.md](services.md) §11.4 |
| 2026-12-13 | Start the Mac's machine service from a terminal or a login item for now | [services.md](services.md) §10 |
| 2026-12-12, «b，旧文件手动放到其他backup的地方» | The new system uses the same data directory as the old one; on the day the user first moves the old system's files to a backup place by hand | [services.md](services.md) §11.4; [data.md](data.md) §6.4 |
| 2026-12-12, «a» | Sign-in by the account's password with stored sessions is built before the cutover; the standing token, the one-time codes and their exchange are removed | [services.md](services.md) §4.2; [permissions.md](permissions.md) §1.1 |
| 2026-12-12, «a» | The left column's twelve words for an intent's state are all built before the cutover, computed by the data service | section 5.2 |
| 2026-12-12, «a», after asking what the rule adds | A role that is closed is not written the system's "an agent stopped" notices of that time; at its start its brief lists each of its agents' present state | [chat.md](chat.md) §7; [permissions.md](permissions.md) §1.1 |
| 2026-12-13, «a» | A system message is a fixed sentence and carries no text an agent wrote (but for the user's own note, to a gate, a task or a finding, and the text of a schedule's run as stored, which the user wrote, or was shown whole and accepted); the message of an approval says only that one waits, and the page draws the command from the approval's row | [chat.md](chat.md) §7; [permissions.md](permissions.md) §1.1 |
| 2026-12-13, «b» | Show both an expired Claude sign-in and an exhausted Claude quota in "needs you", whichever harness it is that says so. Keep the quota message. Agents continue with waiting work after sign-in, or once the quota is back. Recognition after model output remains open | [sidecar.md](sidecar.md) §5B.4, [page.md](page.md) §7.2 |

## 4. Architecture

The picture, the parts and what each owns are [services.md](services.md) section 3; the
base rules, section 2; the connections, section 4. In short: the application talks to the
page service; the page service and the data service are one process on the always-on
machine, beside the one database; a machine service on every machine, the always-on one
included, holds its sidecars and reaches the data service through `/api/v1/`; an agent's
`workriver` command goes to its own machine's machine service. Code is outside the
picture: a teamlead pushes to and fetches from the repository's remote, and workriver
runs no git.

## 5. State machines

### 5.1 Intent

```mermaid
stateDiagram-v2
  [*] --> draft: the user or the manager starts a to-do, or makes it directly
  draft --> delegated: delegated to a machine
  draft --> abandoned
  delegated --> done: intent done
  done --> delegated: opened again
  delegated --> abandoned: abandoned, or superseded
  done --> [*]
  abandoned --> [*]
```

- **What has not started is a to-do; what has started is an intent** (decision 129). A
  project's to-dos are its roadmap: an ordered list, each a title, a few sentences and a
  size. The user and the manager add, edit, order and archive them. **`todo start`** is one
  transaction: an intent `draft` with the to-do's title, its text as
  the goal and its size, the to-do `started`, naming that intent, and a record card in the
  project channel saying who started it (decision 134; [data.md](data.md) section 6.1). From then on it is an intent, listed with the others on
  the left; nothing turns an intent back into a to-do. A to-do can also leave the list
  without being started: **`todo archive`** sets it `archived` (decision 132); it is kept
  and can be read, and **`todo restore`** puts it back among the open to-dos, at the end of
  the order (decision 135). A started to-do is not written again. `intent add` stays (decision 132), so a draft can
  also be made with no to-do before it, as a successor and a split are. A to-do is a place
  to keep what is not started, not a step every intent must take.
- **An intent has a size**, `S`, `M` or `L`, or none (decision 130): its to-do's, or set
  with `intent add` and `intent edit`. It is shown; no rule reads it. An intent has no tags
  and no kind (decision 131: the kind of work is a line's, section 5.3).
- Superseding is one transaction: the old intent `abandoned`, the new
  one made with a new id and `supersedes` naming the old id. The new intent keeps the old
  display number. Its task numbers start at 1. A split gets its own display number.
- **`intent done`** — the manager or the user. Refused unless all hold: the intent's team
  row is `finished`; its `handoff_message_id` names a message in this intent's channel;
  every agent of the intent is `closed`; no approval of them is `pending`. A draft cannot
  be done, only abandoned. Abandoning needs nothing.
- **A done intent can be opened again** for more work, by the user or the manager
  (section 5.2). It is the same intent: its task and line numbers go on, what it has stays,
  and its closing note stays until an `intent done` that gives another. **An abandoned
  intent is never opened again.**
- An intent's end state wins on the page whatever its team's row says.

### 5.2 Team

```mermaid
stateDiagram-v2
  [*] --> starting: the intent is delegated
  starting --> working: the teamlead is ready
  starting --> failed: it could not start; the reason is kept
  failed --> starting: start again
  working --> finished: team finish
  finished --> working: its intent is opened again
  starting --> stopped: the intent is abandoned
  working --> stopped: the intent is abandoned
  failed --> stopped: the intent is abandoned
  finished --> [*]
  stopped --> [*]
```

**`workriver team finish --handoff-file F`** — the teamlead only, one transaction. Refused
unless all hold:

1. Every task of the intent is `delivered`, `dropped` or `answered`. A gate `waiting` or
   `todo` refuses it.
2. Every line is `closed` or `dropped`.
3. No approval of the team's agents still needs the user's answer
   ([inputs.md](inputs.md) section 2.3). The user may have just approved this very
   command, with the sidecar's report still on its way.
4. Every worker of the intent is `closed`.
5. Every merge request of the intent has a result or is withdrawn. (The team merges, so a
   team that ended with a request still open could never merge it.)
6. The handoff text is not empty.

Then it writes the handoff as a message **in the intent's channel, to the manager**, stores its
id in `team.handoff_message_id`, and sets `finished`: one transaction.
Afterwards the teamlead is closed when its turn ends and nothing waits or is in
progress for it, and nothing starts this
team again but its intent opened again (below).

**`finished` holds because everything that adds work is fenced.** `agent start`,
`task add`, `task assign`, `task start`, `line add`, `line reopen`, `merge request` each
check `team.state = working` in their own transaction
([permissions.md](permissions.md) section 5). A launch writes the agent's row before it
spawns, so a launch under way counts as a live worker and refuses the finish; a finish that
committed first refuses the launch. `agent resume` is fenced the same way.
T14 and `team finish` share a `Needs:`: the team's row read by either unit cannot change
before it commits ([runtime.md](runtime.md) section 12.1).

**More work after the team has finished: `intent start-again --reopen [--machine M]`**, the
user or the manager, one transaction. It takes an intent whose team is `finished`, done or
not, in an open project, and refuses every other.

- **It is asked for by name, never read from the state.** A command kept while its machine
  was cut off is done later ([services.md](services.md) section 6): a restart of a failed
  team that arrives after the intent is done is refused, and opens nothing.
- The intent is `delegated`, `start_try` is raised, and the team is `working` at once, not
  `starting`: a teamlead still open goes on in its present start, and X1 starts one that has
  ended, once its close is accounted for, as it starts any `working` team's teamlead. It
  resumes its conversation, or begins a new one where W10 gave it another harness. That the
  user closed it holds nothing here: the team had finished.
- The teamlead is told in the intent's channel, in the same unit, with the id of the last
  handoff, which stays in `team.handoff_message_id` until the next finish.
- Its workers stay closed. Closed lines and merged branches stay as they are.
- **Without `--machine` it goes on where it was**; a machine cut off is waited for, and one
  removed is refused. **With another machine**, connected and with the teamlead's harness,
  the teamlead moves in the same unit: it has to be closed or stopped with no close owed, and
  has a new conversation there ([data.md](data.md) section 2). Only a finished team's intent
  changes machines.

**What still goes through after `finished` or `stopped`**, and nothing else:

- a sidecar's notices that settle what was open (a turn's end, a request settled, an agent
  closed);
- **a request opened by a turn that was already running when the team ended**: it is shown
  and answered as any other, and blocks `intent done` until it settles; the teamlead is
  closed only when it is idle with no request pending, no question of its own waiting for
  the user and no delivery waiting or in progress for it;
- a close and its delivery, a sweep and its receipt;
- **what carries no team state in the inventory, because it adds no work, no agent and no
  turn of its own making**: a stop of a turn, by the user or the teamlead (W28, T15); a post
  in the intent's channel or a thread of it (T18); adding a note or evidence to a task
  (T10); deciding a finding (T11); withdrawing a merge request (T13);
- for a `stopped` team: closing its agents.

A notice of a new request after the start's close is accounted for is dropped.

`stopped` needs no condition and no handoff. Inputs that clean up (close, sweep) are still
taken for a stopped or finished team.

**Starting, starting again, stopping: what must happen is read from rows, never kept in a
return value** ([code.md](code.md) section 2, rule 6). A data service that dies between a
commit and the effect it calls for finds the effect again at its next start, and so does a reaction
run a second time.

- **The teamlead to spawn is the teamlead's row `starting`**, the launch's claim, written
  with the team's row in one transaction. `agents` spawns what is claimed and not yet
  spawned; nobody has to remember that a start was decided.
- **One launch at a time.** While the teamlead's row is `starting`, a higher `start_try`
  claims nothing new: the team takes `tried` up to it and the launch under way answers for
  both requests. If that launch fails the team is `failed` as usual and is started again by
  a newer request.
- **A team that is `working` stays `working` when a new start of its teamlead fails**: the
  diagram has no way out of `working` but finish and stop, and its workers go on. The
  teamlead's row is `stopped`, and the reason is kept in `team.fail_reason` until the next
  start is claimed; the page shows it with "Stuck". Only a `starting` team becomes `failed`.
- **`stopped` is written first, and closes the fence at once; the closes follow from it.**
  What is still to close is "a `stopped` team with an agent that is not `closed`", read
  again each time: at the data service's start, and whenever the reaction runs. A run that finds
  the team already `stopped` writes nothing and names only the agents still not closed.
- **`intent start-again` without `--reopen` is refused for a team that is `finished` or
  `stopped`**: it starts no such team. A request that crosses a finish or a stop is recorded and starts
  nothing; the page shows the team's end state. For a
  teamlead the user closed it is the user's alone, whatever the team's state (a `failed`
  team included): the user's close took `team.tried` up to the requests made before it,
  and after it only the user's request raises `start_try` above `team.tried`. A
  request that may not start the team is taken up all the same: `tried` reaches it and
  nothing is claimed, so the team leaves the start list until a newer request.
- **"Closed by the user" holds from the moment it is written**: it is a close written for
  the teamlead's present start, whatever the row's state says meanwhile.
  **While that close is still being carried out, or the teamlead is `lost`, X1 neither
  claims nor takes `tried` up**: the request waits, and starts the teamlead once the close
  is accounted for. A new start is never claimed beside one that may still run
  ([runtime.md](runtime.md) section 12.4).
- **What N1 leaves for `agents` (N2).** In N1 `agents` is a stand-in: `work` writes the
  claim through it, lists the `stopped` teams that still have an agent not closed beside
  the live teams to stop, and names those agents each time it is asked. N2's `agents`
  carries out the spawn of every claim (X25, where it also settles how a claim whose spawn
  may have been made before a crash is told from one that was never spawned) and the
  closes; neither needs a new row or a new read of `work`.

What the page shows for an intent is the first of these that holds:

| Shown | When |
|---|---|
| Abandoned / Done | `intent.abandoned` / `intent.done` |
| Draft | `intent.draft` |
| Cut off | The team's machine is cut off ([services.md](services.md) section 6.3); with the time it was last heard |
| Close in progress | A close was written for the teamlead's present start and is not yet accounted for, even if the row already says `closed` |
| Start failed | `team.failed`, with the reason and "start again" |
| Waiting to start | Delegated; no `team` row yet, or `starting` |
| **Needs you** | The intent has work for the user, as counted in [page.md](page.md) sections 4 and 7.2. A failed send is counted through its unread system message to the user (decision 125, [delivery.md](delivery.md) section 9) |
| Teamlead closed | The teamlead is `closed` while the team is `working`: by whom, and "start again" (the user's alone when the user closed it). Its workers go on |
| Stopped, Stuck | The teamlead is `stopped`, or `lost`, while the team is `working`; with the reason when its last start failed (`team.fail_reason`), and "start again" only for `stopped` |
| Waiting for quota | The teamlead's `unusable_reason` is `quota` |
| Finished, with the manager | `team.finished`, the intent still `delegated` |
| Under way | `team.working` |

"Cut off" comes before "needs you": while the machine is cut off nothing is given to its
agents.

**All twelve rows are built before the cutover** (the user, 2026-12-12, «a»). The data
service computes which holds and the answer carries it; the page draws the word it is
given and works none out.

In N4 an abandoned intent's row also shows "closing N agents", counting the team's agents
still to close. The count is shown while it is above zero.

### 5.3 Line

`open` → `closed` or `dropped`; `closed` → `open` by `line reopen` (a line that must take the trunk in).
**`line close --handoff-file F`** writes the handoff into the intent channel to the manager
and stores its id. A merge is not a state of the line.

**A line's branch is checked when it is written** (`line add`, and a `line edit` that
changes it; decision 131, the rule of the present version). Every line names a repository, its
branch and its base ([data.md](data.md) `line`), and that branch

- is not its base (`branch` is `base`, or `base` is `origin/` and `branch`): everyone's
  commits on the base would count as the line's. Refused with "a line's branch must not be
  its base (`<base>`): make the line's own branch from it (`git switch -c feat/<name>
  <base>`) and give that";
- is `feat/`, `fix/`, `chore/` or `spike/` and a name. Refused with "a line's branch starts
  with `feat/`, `fix/`, `chore/` or `spike/` and a name (`feat/<name>` for new work,
  `fix/<name>` for a fix, `chore/<name>` for the rest, `spike/<name>` for an experiment
  that is never merged); `<branch>` does not".

**Both, where they are written, are names and nothing else**: no white space of any kind, no control
character nor one that hides or turns text, at most 255 bytes, which is what git can keep as a file's name.
They stand in the record a merge is decided by (section 5.6), where a sentence in one would read as the
record's. Refused with "the branch is a name with no white space and no control character, of at most 255
bytes; this one has white space" (the base alike). A line that has such a name already goes on.

The prefix is the kind of the work, and nothing else records one. **A spike is a line whose
branch is `spike/…`.** One thing differs for it: `merge request` is refused (section 5.6).
It ends as every line does, by `line close` with a handoff, which for a spike says what was
learned, or by `line drop`. No column marks a spike (the user, 2026-12-03, «可以是可以»). The
prefix carries it, because the branch is checked at every write and the one rule about a
spike reads the line's branch.

### 5.4 Task

```mermaid
stateDiagram-v2
  [*] --> todo
  todo --> doing: start
  doing --> delivered: deliver --note
  todo --> dropped
  doing --> dropped
  delivered --> [*]
  dropped --> [*]
```

- Making a task posts a system message in the intent's channel; that message is the root of
  the task's thread (`task.thread_root`).
- **`task deliver --note`** writes the note as a message in the task's thread to the
  teamlead and stores its id. Refused without a note. A review's delivery carries its
  findings (possibly none) and the full id of the commit it reviewed. The manager
  chose the same spelling as for a merge request (section 5.6) because the two ids
  are compared as text.
- A gate: `todo` → `waiting` (every task it comes after is delivered) → `answered` (the
  user's answer); the teamlead may drop it at any time. When a task it waits on was dropped,
  the workflow marks the gate "its predecessor was dropped"; the teamlead deals with it.
  **A gate is made to wait only while its intent is delegated and its team is
  `working`**, checked in the transaction that makes it wait: a gate of an intent
  abandoned meanwhile asks the user nothing.
- **A blind review is assigned by making a new worker for it** (decision 78).
  `task assign TASK --new NAME --harness H [--model M]` does not pick an agent: the teamlead
  names the harness and the model, and one transaction writes the new worker's row, with the
  task it is made for, the task's agent, and the "assigned to you" message. The harness must
  be installed and the name free. The review keeps its worker even after close. To change
  reviewers, drop the task and make a new blind review with its own thread and worker.
  The plain `task assign` refuses a blind review, whoever is named, the teamlead included,
  and the teamlead cannot start one.
  **That worker is the task's for its whole life**: it reaches its own task and that task's
  thread and nothing else, before the delivery and after; no other task can be given to it.
  After it delivers it stays, to answer questions about its review in that thread, until the
  teamlead closes it. The next blind review gets another worker.
  Why: a new worker has no message waiting from before, so nothing from outside the thread
  can be on its way to it; an existing worker's context already holds other work, so only a
  new one is blind in fact; and the rules of a worker that turns blind and back are gone
  (section 3.3).
- An ordinary task's agent is changed only while the task is `todo` or `doing`: on a delivered task
  it says who delivered.
- There is no limit on reviews and no count of rounds (decision 75): the review tasks and
  the commit each one reviewed are the record.

### 5.5 Finding

`open` → `accepted` (it may lead to a fix task) / `rejected` / `deferred` / `revised` (accepted, to
be fixed in the way the decision's note gives, which it needs). Only the teamlead decides. Its
reviewer and the teamlead may add to it at any time, whatever was decided; whoever works on a task
it caused is told. When unsure it @s the user in the task's thread and decides from the answer; when
it must block, it makes a gate.

### 5.6 Merge

```mermaid
stateDiagram-v2
  [*] --> requested: the teamlead, for one exact pushed commit of a closed line
  requested --> withdrawn: the teamlead
  requested --> merged: the team merged that commit, pushed, and recorded the result
  requested --> failed: the team could not, and recorded why
  merged --> [*]
  failed --> [*]
  withdrawn --> [*]
```

**There is no queue, no turn and no sending back** (decision 74; [services.md](services.md)
U10: what was built for them is deleted). A teamlead that is ready says so with `merge
request`, which writes a message to the manager; the manager sees the whole across
intents and repositories and replies in the request's thread: wait, or merge now. The
manager never fetches, merges or pushes, and it reads no code. The teamlead (or a worker
it gives the job) merges its line into the trunk on its own machine, pushes to the
remote, and the teamlead records what happened.

| What | Row | Written by |
|---|---|---|
| The request, for one candidate commit; its withdrawal | `merge_request` | The teamlead |
| The result: the resulting commit and how, or that it failed and why | `merge_result` | The teamlead |

- **`merge request`** is refused unless the line is `closed` (so it has a handoff), **is not a spike**
  (section 5.3; refused with "BRANCH is a spike's branch; a spike is never merged"), the request
  names the line's own branch, **the user has said yes where that is needed** (below), and the team is working.
- **A merge request names an exact candidate commit** (`head_sha`).
  `merge_result.request_sha` is the one the team merged or tried; `merged_sha` and `how`
  are what resulted. The teamlead gives the full id for each commit, 40 or 64
  lowercase hex digits. A line that moved (after taking the new trunk in) is a new request.
- **Every step is one message with its one recipient**, written in the same transaction as
  its row: a request, and a result, to the manager. In the intent's channel.
- **On a conflict between intents** the manager says in the channel what the later team
  is to take in first; that team rebases or merges the new trunk into its line and makes
  a new request.
- **Two teams pushing to the trunk at once**: git refuses the later push. workriver has no
  mechanism for it; that team merges the same commit into the new trunk, or records `failed`, or
  takes the trunk in and makes a new request.
- A withdrawal and a result are both the team's, so they cannot cross: a request with a
  result cannot be withdrawn.
- `merge done` and `merge failed` are keyed by the request: run again after a crash, they
  record once. They do not look into git: workriver records what the teamlead reports.
- **Not enforced; these are the project's rules**: whether one team merges at a time;
  whether the team waits for CI before or after. The product records each request and each
  result.
- **The product refuses no merge request for lack of review.** The request shows, as they
  are: the review tasks **of this line** whose `reviewed_sha` is this commit; findings of
  this line by state (`open`, and `accepted` or `revised` with no delivered task among whose causes is that
  finding, count as unhandled: a fix that was dropped and replaced is handled by the
  replacement); what the implementation and each review were started with and what the
  harness reported it ran ("not reported" where it said nothing).
- **Every request and result carries its repository**, taken from its line. The page shows
  the project's requests with the repository of each entry, and an intent's merge requests together.
- **A change that spans repositories is not merged atomically.** The product does not solve
  that: it is several requests, each for one commit in one repository, each with its own
  result; one can be merged while another fails. The manager coordinates.
- `intent done` does not look at merges: by then the team has finished, and a team cannot
  finish with a request still open (5.2).

**The user's yes.** A **merge gate** is a gate of the kind `merge`. It names one commit of its line by
the full id, which never changes, and its answers are workriver's, not an agent's: **yes** (stored
as the gate's result `done`) and **no** (`problem`, with a note). Each project has a switch, whether a
merge needs the user's yes. It is on until the user turns it off, and the user alone turns it, on the
page (W2). **It decides one thing: whether a new request is taken when its line and commit have no
merge gate.** A gate can be made, and counts, on or off; a dropped one is as none:

| The gate for this line and commit | `merge request` | Another merge gate |
|---|---|---|
| None | **On: refused. Off: taken** | Made |
| No answer yet | Refused | Refused |
| No | Refused | Made |
| Yes | Taken, a retry too | Refused |

- **No merge gate is made while a request for this line and commit is outstanding**, neither
  withdrawn nor with a result, so that a no never stands beside a live request.
- **Both commands compare records and guess nothing**, and read them in the transaction that writes;
  `merge request` reads the switch there too. A yes in another kind of gate or in the conversation does not count.
- **Turning the switch changes no other record and tells nobody.** A request already made goes on. A
  waiting gate blocks while it is there; the teamlead may drop it: then an earlier no holds, or else
  the switch. An answer is for one line: switched off, the same change on another is not checked.
- **The yes is for what the user was shown.** While a line has a merge gate that is not dropped, its
  branch and base cannot be changed, also when it is closed or opened again: another target is a new
  line. Once the gate is answered, nobody adds a note or a check to it. The user alone can move the
  repository's source (W3); no rule looks at that.
- **The order**: the teamlead takes the target branch in, opens a pull request where the repository
  wants one, passes the checks and reviews on that commit, asks, closes the line and requests. A
  closed line can be given a gate. **If the target branch moves after the yes, the agreed commit is
  merged as it is.** The target is taken in again only on a conflict or where the repository demands it,
  which makes a new commit, and so a new question.
- **Taking a yes back** is telling the team, which withdraws the request; nothing enforces it. Ending an
  open line (W41) only stops new requests. A dropped line gets no merge gate and no request; one that
  waits there can still be answered, and its form and the answer to the team say that no merge of the line can be
  requested any more; a request made before goes on.
- **It holds the request, not git.** A team that merges without a request is not stopped: only the
  permissions of the repository's host can do that.

**A merge that went around the request.** While the switch is on, the user is told once when a machine
finds an open line's last copied change in the line's base ([machines.md](machines.md) 5.5) and the record
has neither the user's yes to this commit for this repository and base, on whichever line, nor a request of this
line for it, other than a withdrawn or a failed one; a request taken with the switch off counts as one. It is one
system message in the intent's channel, once for each line and commit, which "mark read" settles. No agent is
prompted. It says the line, the commit, the base and the machine, and that there is no yes for this commit. It
does not say who merged: git does not know.
- **It is looked at when the machine reports it**, as a rule once for each list it is given
  ([machines.md](machines.md) 5.2): a switch turned on later, or a request that fails later, is seen with the next
  report, at the latest after the next list.
- **It misses** work put straight on the base; a squash or a rebase; a line closed, or a branch
  deleted or moved on, between the merge and the next look; a merge not fetched on that machine;
  what was merged before the first copy.
- **It speaks without need** when the user merged an open line's branch by hand; when the yes is for a later
  commit, of this line or of another that the change went in with; when the branch was begun on others'
  commits, which the base then took in; when the base is a branch of the team's own; when it was merged while
  the switch was off, or before there was one; or when the merge was never pushed, or was taken back since.

## 6. Permissions

The inventory is [permissions.md](permissions.md): every command and route, every read,
every sidecar notice, every call of a machine service and every reaction is one row with
its action, its canonical target, who may, the scope and the state it needs. Every row is
a test case.

Its rules, in short: default deny for everyone, the user and the services included; an
agent's token or the user's session gives a principal at the entry; the target is resolved
and authorized inside the operation's own transaction; an id carries no right; containing
gives no right; a blind worker's scope is one thread, for every way of reading.

## 7. Flows

### 7.1 A request, to a merge

Every arrow between an agent and the data service passes through that agent's machine
service ([services.md](services.md) sections 6 and 7).

```mermaid
sequenceDiagram
  actor U as User
  participant D as Data service
  participant M as Manager (its machine)
  participant T as Teamlead (machine B)
  participant W as Worker (machine B)
  U->>D: says what is wanted, in the project channel, on the page
  D->>M: a delivery, given to the manager's sidecar
  M->>D: makes the intent, delegates it to machine B (the note holds what only this intent needs)
  D->>T: the team row; B's machine service starts the teamlead with its guide, which tells it to run brief (it has the project's rules)
  T->>D: lines, tasks, agent start, @worker in the task's thread
  W->>D: @teamlead with a question, task deliver --note
  T->>D: a review task, findings, decisions, a fix
  T->>T: git push
  T->>D: a merge gate for the pushed commit; the intent shows "needs you"
  U->>D: answers the gate with yes (an input), with its receipt in the same unit
  D->>T: @teamlead in the thread, given to its sidecar
  T->>D: line close --handoff-file, merge request (branch, the same commit)
  M->>D: in the request thread, @teamlead: merge now (or: wait)
  T->>T: git fetch, merges that commit into the trunk, pushes
  T->>D: merge done (the resulting commit, @manager in the intent channel)
  T->>D: team finish --handoff-file (in the intent channel, to the manager)
  M->>D: intent done, tells the user in the project channel
```

A push that is held back (a hook of the project) is an
ordinary approval.

### 7.2 Other flows

- **Cut off and back**: [services.md](services.md) sections 6.3, 7 and 9; [inputs.md](inputs.md)
  section 4; [delivery.md](delivery.md) section 8.
- **Supersede**: one transaction abandons X and makes Y with a new id and X's display number.
  The sidebar has one entry for that number: Y, with X inside it as an abandoned earlier
  attempt. Y's tasks start from 1. Its brief has what was recorded of X. X's team stops
  with the abandonment (5.2), and what waited for its agents stays waiting beside each
  agent's state (decision 171); a close owed to a machine that is cut off is given when it is back.
- **Split**: the new intent gets a new display number and names its source in `split_from`. That the old
  team should let go of the part before the new team starts is how the mechanism is used, written in the
  manager's guide as a consequence of the commands, not checked.
- **Stuck**: a worker stopped or idle → the idle reminders and the teamlead; a teamlead
  that died → recovered by workriver; one the user closed → stays closed until the user
  starts it again, its workers going on meanwhile; the harness cannot be used now (the quota used up, a sign-in expired) → shown (both in "needs you", a used-up quota while a message waits for the agent; the user signs in on the machine); the sidecar asks or tries once a minute while a message is to do and the agent goes on with it by itself, with no idle reminder meanwhile ([delivery.md](delivery.md) section 5; [runtime.md](runtime.md) section 6); a machine
  cut off → shown, the user decides to wait or supersede; a machine removed → the manager
  is given another machine, the intent superseded and its successor delegated
  ([services.md](services.md) section 6.5).
- **Upgrade, restart**: a machine service and the data service of different versions work
  together ([services.md](services.md) section 4.1). A machine service that restarts
  restarts its sidecars, and the agents that may be started are started again, a worker
  included ([services.md](services.md) section 5.3); the data service's restart stops no
  agent ([services.md](services.md) section 9).

## 8. The page (direction, N4)

[page.md](page.md) has N4's detail; this section is its summary.

- **Three columns** (the user's decision 101 of 2026-12-02, with its correction): left,
  projects and the intents that have started (the one place the intents are listed);
  middle, the work (an intent's flow, one DAG drawn top to bottom with each node's line
  shown by its branch, never by a colour (a line is seen by picking it in the key), its code, its agents; a project's merges, to-dos, manager and schedules; the machines);
  right, the conversation, with "needs you" as its second choice. One thing is shown in
  one place only. Agents see and write full ids only (decision 133); the page draws a
  task's id as `i14#5` (decision 128), an intent's as `i14`, an agent's as its name.
- **Left**, in two levels: the projects; a click enters one, whose head is the project
  (back, name, manager, "项目页") and under it the list of its intents that have started,
  drafts included (decision 129), with a way back. Ended ones behind "ended". An intent's
  row: display number, title, its size (decision 130), its state (5.2), its machine in its
  own place, and the needs-you number, the one number that means "things wait for you
  here". No row is filled with a colour. At the bottom, "machines" and "settings".
- **A project's to-dos are its roadmap** (decision 129): what has not started, in order,
  each with a size and "start", which makes the intent a draft on the left. No backlog, no
  tags. A line's kind is its branch prefix; a spike (`spike/…`) is shown as one and never
  merged (decision 131).
- **In a channel**: messages, each with its optional thread (any message's, as Slack's; a
  task's thread adds the task's facts as its head); cards for delivery, handoff, gate,
  approval, merge; every input with its state in the words of [inputs.md](inputs.md)
  section 1.2 and "taken back" ([delivery.md](delivery.md)), no resend; long messages as
  summaries. The input box picks at most one recipient and starts empty.
- **A task**: its detail and its thread; code diff and attachments load when opened. A
  blind review names the worker made for it.
- **A blind worker** is marked as one wherever agents are listed and on its own view, with
  the review it was made for; after its delivery: "delivered; kept for questions until its
  teamlead closes it". A message that @s it outside its thread shows "not visible to it: it
  sees only its review's thread".
- **Merges**: the requests and their results (section 5.6).
- **An agent**: its live output, its state, what it really runs, "stop turn" (no question
  asked) and "close" (asked once). Close is not disabled while the agent is starting: the
  close waits ([inputs.md](inputs.md) §2.4).
- **Machine page**: machines and their versions; connected, or cut off since when; per harness
  the executable, its version, the last version that passed the behaviour test, "not tested"
  or the failure; quota as last seen, and an expired sign-in with since when and how many agents; load; "add harness" (the user's design of 2026-12-13, [runtime.md](runtime.md) section 9, L1); leftover processes, and for each one ended its outcome in three kinds (ended, still alive, could not be checked); output files' sizes with a warning
  above about 10 GB.
- Every object's id can be copied.
- **A bare URL** in a message ends where the present CJK boundary rule or a library says,
  whichever is earlier (decision 136).
- **The page gets its data only through `/api`** (decision 141), from the origin that
  serves its files; it has no mock inside it and does not know whether a browser or the
  client shows it.
- **The desktop client** ([client.md](client.md)): a Tauri 2 window that loads the page
  service's URL from its settings and runs no workriver command ([services.md](services.md)
  U20).
- **Sign-in**: the user signs in on the page with the account's password; a session ends
  after 30 days without use, at a sign-out and when the password changes
  ([services.md](services.md) section 4.2). The page service listens on `127.0.0.1` of the
  always-on machine; how another computer reaches it is open (services.md section 12).
- **The client's first version** is for macOS, unsigned, from workriver's own brew tap
  (decisions 152, 153).

## 9. Segments

Each has its own branch and its own review, and runs on its own at its end. Reviews use
[code.md](code.md) section 5. Performance items are placed by [perf.md](perf.md) section 6.

### 9.1 N1 — the store, the domains, chat, inputs, permissions, the command line. FIXED

One computer. No agent runtime, no machine service, no page. What stands in for them:

- **Agents are scripts** with real tokens issued through the real entry.
- **The tests' runtime puts the real sidecar core in each sidecar's place**, the sidecar
  crate's rig with a fake harness, behind the interface of
  [runtime.md](runtime.md) section 12.8: frames are published to it and it gives notices
  back; nothing is called and waited for. **It keeps its entries as a sidecar does**
  ([delivery.md](delivery.md) sections 4 and 5): it is given deliveries, decides when each
  is done, states its entries, and
  **counts every write to its harness**. It can drop the connection with a statement still
  unsent after the effect; die before "begun", after it, after the write or
  after the result; reconnect while awaiting evidence; lose its harness; stay silent
  before `hello` (the row stays `starting` in N1); or exit before reporting the harness up. Liveness has three answers.
  It is compiled for tests only: `node` has no default runtime
  ([code.md](code.md) section 4.3). The test is the data service's one queue: it chooses the next
  event to go in (a connection's next notice, a commit's `Changed`, a deadline, a child's
  exit) and has the one consumer handle it. They check after each step that every delivery's row holds what its entry last stated and that no ended row changed ([delivery.md](delivery.md) R6), the order by the two numbers, no new claim
  or consumed start while a close is not accounted for or the row is `lost`, and the manager's start try
  across a user's close, a failed launch and a restart of the data service (runtime 12.8).
  Directed tests use the real thread and queue: send two first events for one agent at
  once and count one spawn; check the store's watch coalesces commits while queued and
  a commit during a pass wakes a second pass; fill one connection's share while another
  enqueues; let a timer deliver its deadline. Inject a panic in a unit and in `publish`
  separately: each time the loop starts again and the store can still write. N1 covers
  one data service, and a crash followed by a restart, of it and of a stand-in. N2 takes
  the machine service's `<data>/lock`; the data service's own lock, in the place where the
  database is, excludes a second data service ([services.md](services.md) section 10).
- **Merges are recorded only**: the script playing the teamlead calls `merge done` with a
  commit id it made up. workriver runs no git in any segment; a real team merging for real
  is N5's.
- **A second machine is another row of `machine`**, its agents stand-ins under it; the API
  between machines is N5's.

Each item is entered through **[api]**, the real binary through the command line or the
API, but item 2, through **[store]**, the store's own functions. Each asserts rows **and effects counted on the stand-in**, and, where the page is concerned,
what the page's read call returns.

**The storage boundary** ([code.md](code.md) section 4.5) is N1's from the first module and
is checked by the build and the review (checklist rows 9 and 16), not by a numbered case:
every owner's logic compiles against its port alone with one backend parameter; the store
(`store/`, a module tree of the binary) holds the SQLite backend and every line of SQL;
each port method takes its owner's witness and, where it leans on the backend, has its
`Needs:` line.

**Store** [store]

2. The data service refuses to open a database if a registered table is missing, has
   different columns or a different primary key (including order), or uses `WITHOUT ROWID`.
   The `counter` row is keyed by its name. A separate test compares the SQL of all four
   newly created files with the saved definitions. From the day `next` replaces `main`,
   schema changes require a new version for the main, output and machine databases
   or a new format for sidecar files. Never upgrade sidecar files in place
   ([data.md](data.md) sections 4 and 5).

**Domains** [api]

8. The whole path: a project with two repositories, an intent, a delegation to a machine,
   the team, lines in each repository, tasks, a
   question and its answer in a task's thread, a delivery, a review, the three decisions of
   a finding, a fix, a gate, a line's close, a merge request, a merge, the team's finish in
   the intent channel, the intent done.
   Repositories: a project made with one repository behaves as a list of one, through the
   same commands; `line add` names its repository and the line keeps it; a line in a
   local-path repository is refused on a machine that is not that repository's, with the
   reason, and accepted on it; an intent with lines in a remote repository and in a
   local-path one on its team's machine works; a repository whose source is being edited or
   removed while a line in it is open is refused. The teamlead's brief names each
   repository's base (`<data>/repos/<project>/<repository>/`, or the local path), **its
   worktrees place (`<data>/repos/<project>/<repository>.worktrees/`)**, which repositories
   cannot be used here, and `.local/` at the project's level, with what it is for.
9. Mechanism refusals: a delivery without a note; a line's close and a team's finish without
   a handoff; a merge request on an open line; `team finish` with a waiting gate, an open
   task, an approval awaiting the user (the card of a denial under `auto` is one for at most its 1
   minute, decision 100), a live worker, a launch under way, a merge request with no
   result and not withdrawn; no command accepts an
   existing message's id as a handoff.
10. The fence: after `team finish`, `agent start`, `task add`, `task assign`, `task start`,
    `line add`, `line reopen`, `merge request` are each refused; a finish and a launch in
    both commit orders: exactly one wins; a late approval notice after finish settles and
    starts nothing; a finished team's dead teamlead is not recovered.
    Kill the data service after `team.stopped` commits and before the closes. On restart it finds
    every agent still to close. After one closes, running X2 again names only the rest.
    Take up a start request, then another while the first launch is `starting`. `team.tried`
    reaches the second request and the stand-in counts one spawn for one start.
    Let a teamlead's launch succeed after the team has stopped. The team stays `stopped`.
    Try to assign a blind review with the plain `task assign`, to the teamlead and then to
    a worker; then have the teamlead start the unassigned review. All are refused and the
    task stays `todo` and unassigned.
    Find a gate ready to wait, then abandon its intent before X17 writes. The gate stays
    `todo` and no message asks the user to answer it.
11. `intent done`: refused before the team is finished; before the handoff's message is
    written; while an agent is not closed (the refusal names the question of it that waits
    for the user, if one does); while an approval is pending (the card of a denial: for at
    most its 1 minute, decision 100).
12. Merging. **Asserted: the binary's command tree, its help, every built-in guide and
    the API contain no `merge queue`, `merge turn` or `merge return`, and no table
    holds an order or a turn.** The path: request (the manager is prompted) → the
    manager's reply to the teamlead in the request's thread → `merge done` (the manager is
    prompted) → the page's read shows merged with both commits. Refused: `merge done`,
    `merge failed`, `merge request` by a manager; a manager reading a code diff; a
    withdrawal after a result; a second result. **Across repositories**: an intent with
    requests in two repositories shows them together, and one merged while the other
    failed is shown as exactly that. `merge done` run twice records once.
    **The user's yes**: each cell of section 5.6's table, with the switch on and off; a gate beside an
    outstanding request, on a spike's or a dropped line, or without a full commit id; the branch and
    the base of a line that has a merge gate.
    Also recorded, not refused: a merge request with no review shows "no review of this commit";
    a review on the implementer's model is accepted and shown; a review of another line with
    the same commit is not counted; the task shows what was asked for and what was reported,
    "not reported" when nothing was.
13. Harnesses: `agent start` with a harness that is not registered is refused **and lists
    what is registered**; with any model it starts, and the stand-in's error for an unknown
    model is returned as it is. A machine's harness rows are made only when the user
    confirms "add harness" on the machine's page, never at a service's start (the user's
    design of 2026-12-13, runtime.md section 9, L1);
    a missing executable fails that start and leaves the registration intact, including a
    path confirmed while the failure was on its way (the user, 2026-12-17). Only the user
    removes a registration. Existing agents and launches already given continue.
13a. A blind review's worker. `task assign --new` on a blind review: one transaction holds the
    agent's row (`starting`, `blind_task_id` the task), the task's agent and the "assigned
    to you" message; the stand-in counts one spawn; the message waits and is given at the
    binding `hello`. With a harness that is not registered: refused with the list, no row,
    the task unassigned. On a task that is not blind: refused. The worker then: starts and
    delivers its review; reads and posts in its thread only, to the teamlead or nobody;
    **after the delivery every read and post answers as before it**; a message that @s it in
    the intent's channel is `not_done`, `not_visible`, before the delivery and after;
    the plain `task assign` of another task to it is refused; resumed after its process
    died it is still a blind worker; `team finish` is refused until it is closed; the next
    blind review's `task assign --new` makes another agent.
    Check these paths too:

    - Fail the launch. The worker is `stopped` with the reason, the task still names it
      and “assigned to you” waits. Run `agent resume`: that worker gets the message and still
      reads only its review and thread.
    - After launch, close the worker before delivery. The task keeps the closed worker.
      T6a with a free name is refused and spawns nothing. Drop the task, make a new blind
      review and assign it: a new thread, a new worker and exactly one new spawn.
    - Drop a review while its worker is live. Reads still have the same scope; T8, T9 and
      T10 refuse the dropped task. The teamlead's reminder says to close the worker.
    - Kill the data service after T6a commits. Restart and repeat the same command: “name in use”.
      Count one worker row and one spawn in all. A retry with a fresh name also spawns nothing.
    - On every path that writes either column, check both directions. An assigned blind
      review names the worker whose `blind_task_id` is that review. Every worker with
      `blind_task_id` is that task's `agent_id` and no other task's agent.

14. Superseding is one transaction: the old intent is abandoned and its successor has a new id
    and the same display number. Its first task is numbered 1. One sidebar entry shows
    both attempts. A split from the present intent gets its own number.

**Chat** [api]

15. The one recipient: a message with two is refused; the user with none goes to the
    channel's owner; an agent with none prompts nobody; a name in the text prompts nobody;
    `@manager` in an intent channel is delivered to the project's manager; a named agent is never replaced; the user as recipient counts as unread.
16. Threads: a reply's root is in the same channel and is not itself a reply; a task's thread
    is under its announcing message; an agent's post that names no place is refused.
17. **Delivery** ([delivery.md](delivery.md)): one test per life of section 7 and per row
    of section 8, each on the database's row, the entry and the count of writes to the
    harness. Among them: a delivery written while the sidecar is connected is given at
    once, and every one not ended is given again at each `hello`; given twice, it is kept
    once and its entry stated again; a turn running → the message stays to do; the model's
    first output after it → `effect`; its turn ended with no output → `not_done`,
    `no_output`; a refusal → `not_done`, `refused`; the harness gone after "begun" → `unknown`, and nothing after it; a
    statement for an ended row changes nothing. A post with no place is refused; a turn
    the harness started settles nothing; the recipient's scope checked when the message is
    written (a blind worker @-ed outside its thread: `not_done`, `not_visible`).
18. **The order** ([delivery.md](delivery.md) section 5): for one agent with a close, a
    stop, an answer and messages of the four levels to do: done in the order 100, 200,
    300, 1000, 2000, 3000, 4000, each only when its condition holds; equal order numbers
    by the written number; a level-1 message written after ten of level 4 is done before them and
    never before the one in progress; the system's messages (a restart message, a
    reminder, a failure notice) are level 1; the number is the writer's role when written
    and does not follow a later change; a request that names an order number is ignored.
    A message to a role never started waits, and its agent's first start is given it.
19. The interface: a message, its `pos` and the pointer in the caller's row commit or roll
    back together; `post` writes the order number from the scope and takes none from the
    caller; a long message comes as a summary. **There is no `resend`**: no route, no
    command, no page, no function.
20. Counts come from the indexes of [perf.md](perf.md) section 3 (query plans asserted),
    and are right at thread boundaries and for zero.

**Inputs** [api]

21. **Every row of the case table** ([inputs.md](inputs.md) section 4), for a gate
    answer and a sweep: the receipt, the page's word, the effects counted, and what the user
    can do next where the row names it. A delivery's cases are item 17's.
22. One unit: an input and what became of it (its delivery, or a receipt) are written in
    one unit, or neither is ([services.md](services.md) section 6.1).
23. The entries and a death at any moment: a kill of the data service at each
    boundary (before the input is written, after it, before and after the `give`, with a
    statement in the queue), for each kind: one delivery row, the right state, **one effect**; a
    kill of the sidecar at each step of [sidecar.md](sidecar.md) section 4.2, for each
    kind: never a second effect; what the dead start had begun is `unknown` when the
    agent's next start opens the file, and stays `begun` until then; what was to do is done
    by the next start; the control: writing a begun prompt again is a second effect; an
    unreachable sidecar leaves each row as it was. No hold has a
    time limit: a message begun and never answered keeps later messages to do, the
    agent's line says so with the time and the count behind it, and the user's close
    releases it (a stop is begun only when the harness has named the turn: decision 137).
24. Approvals, stops and their evidence: each cell of
    [delivery.md](delivery.md) section 5's table with its own fixture, and section 8's
    rows for a request answered twice and for a stop of a turn that ended. Workriver does
    not verify what the harness did with an answer (the user's decision of 2026-12-06, section 3.4). A `denied` card: a
    click is an answer delivery; at its 1 minute the request ends and an answer to do is
    `not_done`, `request_ended`.
24a. Who learns that it did not get through (decisions 114, 117, 125): a delivery the user
    or an agent sent that ends `not_done` or `unknown` posts one system message
    to its sender in the unit that writes the end, except a stop with `turn_ended`. For the user it is
    an unread message that @s the user, counted under "needs you" and gone from it when
    read; nothing else puts a failed thing under "needs you"; a notice that fails posts
    nothing; a system message that fails posts nothing; nothing is deleted.
25. Exact targets: a stop without a turn, a close without a start number, an empty sweep
    are refused when written; a close for start G does not close G+1 (the control: without
    the start number it does); a close written keeps recovery away. Try a user's and a teamlead's close of a blind worker while its row is
    `starting` (decision 86): both wait as deliveries; the close is given at
    the binding and done first; the sidecar starts no harness and writes no
    prompt; with a sidecar that never connects the machine service carries the close out
    ([delivery.md](delivery.md) R8). A close leaves the messages that are to do as they
    are (decision 171), and none is begun after it by that start. A start
    request saved before the close does not restart the agent, a newer one by the user does;
    a manager the user closed is not started by a restart of the data service or of its
    machine service; `agent resume` on a finished or stopped team is refused; what
    the user closed the manager cannot start again; a sweep run again after a crash signals only what
    was named and still matches.
26. Take back: the button is on the user's own message while it is `waiting`,
    and nowhere else; "take-back asked" until the entry is stated (decision 173);
    both sides of the race (`taken_back`; or "came too late", with the real state);
    nothing but a message can be taken back.
27. Resending is not there: no route, no command, no button, no "resent from" mark, no
    word in a guide, no column and no function.

**Permissions** [api]

31. **One case per row of [permissions.md](permissions.md)**, sections 3 to 7: allowed, in
    its state; refused for every other principal; refused outside its scope; refused outside
    its state. And its section 8.
32. Tokens: an earlier start's token is refused for a new request, with the reason; a
    command already kept on its machine under it is applied as its agent's, as the agent is
    then (L3, [services.md](services.md) section 7). The command line has nothing of the
    user's to fall back to.

**Brief and performance**

33. `workriver brief` [api] for the three roles holds what [runtime.md](runtime.md)
    section 7 lists; a blind worker's holds only its task and thread.
34. [perf.md](perf.md): the generator, a read-only fixture written through the store's write
    function; the write workload of
    item 20, reported as an observation; section 3's query plans.

### 9.2 The later segments (direction)

Each gets its own detailed design and review before it starts.

| Segment | Builds | Its acceptance will at least cover |
|---|---|---|
| N2 | The sidecar and its protocol, the Codex adapter, close and sweep, recovery, the idle reminders, quota | [sidecar.md](sidecar.md) section 14 has the slices and which of these each makes real. The protocol's language-neutral tests; **per real harness, what its adapter is to say** (which output is the model's first; which errors mean it cannot be used now and which of them it has a read for; whether a restarted sidecar learns how a request ended); the case table's sidecar cells for real, with kills on disk; connection lost against process dead; a restart of the data service (the same sidecars and harnesses, nothing applied twice) and of the machine service (every sidecar of before ended by KILL, each agent that may be started is started once, kept commands applied from L3), as two cases; a close written before a spawn, against a real spawn; leftovers in three kinds, checked again before a signal |
| N3 | The Claude adapter, the behaviour test, PATH | The same per-harness answers for Claude; what N0 did not test; the classifier's two forms; no MCP configuration in the arguments. **A probe ran ahead of it** (`claude` 2.1.336, an API key; [sidecar.md](sidecar.md) section 10.1): that section has what it measured, what it did not test (a quota's reset, two approvals held at once, a subscription login, a signal in a close) and the questions it leaves for this segment's design. It decides none of them |
| N4 | The page service's API, the page, the desktop client. **[page.md](page.md) section 21 has the slices** (A0 to A8 the API, with `inputs`, the generator and the routes N1 left; P0 to P7 the page; C1 to C3 the client; Z the acceptance), its rules (a response authorized part by part; acceptance on what is merged; a paged read as a snapshot with a position, for chat and an agent's output only: [services.md](services.md) section 4.3), sign-in by password (services.md section 4.2), what is real before the real harnesses, and each slice's named tests | Every user action; the page's words, a waiting message's place and wait, an agent's hold, "take back"; threads; first, the 10,000-message channel with shadcn's message scroller; its performance items; the client's terminal reachable by its own view alone |
| N5 | The machine service as its own process, reached through `/api/v1/` (orders and reports, the heartbeat); the output at the data service; an agent's commands through the machine service; ssh and a joined machine: [services.md](services.md) section 11.3, steps 5 to 8 | The cases of services.md section 9 for real; three machines; real git for a merge; its performance items, across the API ([perf.md](perf.md)) |
| N6 | Offline, supersede, split | Offline is [services.md](services.md) section 9: its cases on real machines, with a machine cut off and back, and a machine service restarted across it; supersede and split across two machines; everything measured once more |

**N5 is built before the cutover to main** (the user, 2026-12-12, «一起做完»): `next`
replaces `main` once, with several machines working ([services.md](services.md) section
11.4). N6 is not needed for it.

**Later, not designed: a sandbox agent.** The user (2026-12-02): «现在intent里的sandbox
agent也可以用同样的机制，sandbox是切断网络等隔离起来绝对防止信息外发». An agent of an intent that
is cut off from the network and otherwise isolated, so that information absolutely cannot
leave, can later be made the way a blind review's worker is: made for one purpose, with
properties fixed in its row from its creation (door 38). Nothing is designed or built for
it now, and no column is kept for it.

**The end**: N6 passes — from a request to a delegation, the work, a gate and a merge on two
machines, with a machine cut off and back.

## 10. Consequences that remain

These follow from the decisions and cannot be designed away.

1. The user's answer reaches a team's agents only while their machine is connected.
2. A team cut off stops at its first approval or gate until it is connected again.
3. Agents on a machine that is cut off do not reach each other, also on the same machine.
   What they write is kept and applied when it is back (L3, [services.md](services.md)
   section 7). What their sidecars were given before the cut goes on (decision 174).
4. A message prompts at most one agent. To tell two, the user writes two messages.
5. The project's rules are kept in workriver and outlast any manager
   ([agents-cli.md](agents-cli.md) 6.1). The rest of what a manager knows is in its conversation:
   a new one is not given the replies the old one owed, what it waited for or its next step.
6. A repository with a remote URL can be worked on from any machine. A repository with a
   local path lives on one machine: an intent that needs it must be delegated there, and no
   intent can use local-path repositories of two machines. The product does not know at
   delegation which repositories an intent will need; a wrong machine shows at the first
   line.
6a. A change that spans repositories is several merges, not one: it can end half merged.
   The product shows the requests together and the manager coordinates; nothing more.
7. **Files that are not in git are not solved.** Dependencies, local configuration, secrets
   and caches of a project are the user's to put in place on each machine; `.local/` under
   the project's place is only where they are expected, and where the teamlead is told to
   look for them, to download what is missing, and to link from ([data.md](data.md) 6.1).
8. **Everything recorded is on the always-on machine's disk.** A backup to a folder is made only
   when the user has set one up ([runtime.md](runtime.md) 6.2).
9. While the data service is down nobody can write an input; agents work on, and their
   machines keep what they write ([services.md](services.md) section 9).
10. The always-on machine holds everything, the output of every agent included; nothing is
   deleted in this version ([services.md](services.md) section 8.2).
11. Commands use UUIDs.
12. An upgrade or a crash of a machine service restarts its sidecars and interrupts the turns
    running there ([services.md](services.md) section 5.3).
13. After a machine reboots its team is gone until its machine service is started; then the
    agents that may be started are started again ([services.md](services.md) section 5.3).
14. A Claude handshake that passes does not show that approvals, stop or resume work.
15. There is no history of a row.
16. Whether a message was answered is not tracked: an agent's post always names where
    it goes, and the conversation shows what was written.
17. An approval answer that was begun, whose agent was gone before its exchange was
    complete, is shown as "cannot be confirmed". Whether the harness had taken it is not
    known and is not claimed.

18. **Every blind review costs a new agent**: a launch, and its memory until the teamlead
    closes it. A worker that has delivered a blind review is never used again for other
    work; the reminder for an idle worker with no task tells the teamlead it is there.

## 11. Objections

What I find wrong, contradictory or unverified in this correction's inputs, and where two of
the eleven fixes interact, how they were reconciled. Nothing is changed silently.

1a. **Decision 56 moves a hazard that it does not name.** Since the team merges, a team that
   ended with a merge request still waiting could never merge it. So `team finish` has one
   more condition: every merge request of the intent has a result or is withdrawn (5.2).
   This is mechanism, like the other conditions of a finish, not a rule about workflow.
1c. **Decision 57 asks what a local-path repository means for delegating.** The product
   cannot check it at delegation: which repositories an intent will touch is the teamlead's
   to find out. So the rule sits where it can be checked, at `line add`; delegation checks
   nothing about repositories. A wrong delegation costs one refused `line add` and a
   supersede. I did not add a declaration of an intent's repositories at delegation: it
   would be a second place to keep in step with the lines.
2. **Fix 2 and decision 52 pull apart, and both are kept.** Decision 52 says an approval
   answer whose agent restarted reads "did not take effect". Fix 2 says a request that
   disappeared is not proof the answer had no effect. Reconciled: the *stored* row keeps
   the facts apart (never begun: `not_done`, `request_ended`; begun, and the agent gone before its exchange was complete:
   `unknown`, which claims nothing about the old write), and the *page* shows the first as
   "not delivered" and the second as "cannot be confirmed". An end is set once
   ([delivery.md](delivery.md) section 4). Nothing read of the agent's output is
   evidence about an answer (the user's decision of 2026-12-06, section 3.4).
6. **Fix 6 offers a choice for `agent start --task`: invoke the assignment's rules in the
   same transaction, or drop the option.** Dropped. A task is given with `task assign`, one
   row, one set of rules. (Decision 78 does not bring it back: `agent start` still assigns
   nothing. A blind review's worker is made by a form of `task assign`, which runs the
   start's two refusals and writes both rows in its own transaction.)
7. **Fix 10 offers a choice for a request raised by a teamlead's last turn after the team
   finished.** Chosen: the request is opened and answered like any other and blocks
   `intent done`; the teamlead is closed only when idle with nothing pending and no delivery
   waiting or in progress for it. The other
   choice, closing at once, would leave a harness blocked on a card nobody can see.
8. **Fix 6 with decision 54**: the audit asks to split the site probe from harness
   detection. With no sites there is no probe to split; the row is gone, and detection and
   the behaviour test each have their own rows (W33, W34, X13, X22).
10. **Unverified, as before**: what a real harness's errors are that mean "it did not run
    this", the one case in which a begun message is begun again
    ([delivery.md](delivery.md) R5, section 10). Where a harness gives none, the safe
    branch holds: nothing is begun twice, and nothing is claimed.

## 12. Open questions for the user

None is open in this file. What is open for the architecture is [services.md](services.md)
section 12; N2's choices are answered by decisions 87 to 100, and [sidecar.md](sidecar.md)
section 14.4 lists where each is written; the page's are [page.md](page.md) 21.9.
