# next: the design of the new model, revision 3.5

Status: a design for confirmation. **Revision 3.5 changes one thing: everything sent to an
agent (a message, an answer, a stop, a close) goes through one mechanism with one set of
states** (the user's decisions 102 to 125; [delivery.md](delivery.md), which is written from seven
base rules). What waits for an
agent waits in the database only; the agent's sidecar asks for one delivery at a time and
says its situation; the daemon records `handed` and then gives one, the smaller order
number first. The layer it replaces (the daemon waiting for an idle agent, walking
waiting inputs, handing over "P first", a queue in the sidecar, resending) is removed
everywhere; [changes.md](changes.md) lists it. Revision 3.4 changed one thing: a
project may have several repositories (the user's decision 57). Added after: decisions 67 and 70,
storage behind ports with SQLite as one backend and room for a second beside it ([code.md](code.md) section 4.5).
Added after that: the user's decisions of 2026-12-02 (section 3.4), of which one changes the
model: **a blind review is assigned by making a new worker for it**, so blind is something
an agent is made with and never a state a worker passes through. And decision 83: **an agent's sidecar subscribes to the daemon**
([runtime.md](runtime.md) section 12.1; what the subscription carries is revision 3.5's).
And decision 85: **in the
daemon one dispatch sends to each agent's sidecar, and one queue with one
consumer takes everything that comes back**; there is no task per agent. Revision 3.3 changed who
merges (decision 56: the manager only coordinates; the team merges). Revision
3.2 was a small correction of revision 3.1: the eleven smallest fixes of its verification,
and the user's decision 54 (there are no sites). Revision 3.1 was itself a narrow correction of revision 3: it closed
round 3's eleven blocking findings with the rules a prototype tested (branch
`spike/n1-proto`) and took in decisions 43 to 53.

Precedence where inputs disagree: the user's decisions > the prototype and its review >
round 3 > revision 3.

| File | Holds | Status |
|---|---|---|
| This file | Overview, glossary, what is fixed, architecture, state machines, flows, segments and N1's acceptance, objections, open questions | Fixed, except sections 8 and 9.2 |
| [data.md](data.md) | Ownership and streams, the writer of every record, ids, transactions, packets, tables | **Fixed** |
| [delivery.md](delivery.md) | **Everything sent to an agent**: the four kinds, the eight states, the one table of transitions, the evidence, the order as numbers, taking and handing: seven base rules, and everything else derived from them | **Fixed** (new in 3.5) |
| [inputs.md](inputs.md) | The four kinds of input, the five words of the page, the gate answer and the sweep, the fence, the gate, the case table (52 cells) | **Fixed** |
| [chat.md](chat.md) | Channels and threads, the one recipient, a message's order number and form, the interface, who reads and posts | **Fixed** (its section 9: direction) |
| [permissions.md](permissions.md) | The permission inventory: every way in, one row each | **Fixed** (new in 3.1) |
| [runtime.md](runtime.md) | The agent runtime | Direction (N2, N3); tokens, the action record, models, commands **fixed** |
| [sidecar.md](sidecar.md) | N2 in detail: the sidecar's process and protocol, its file and action record, the Codex adapter, close and sweep, N2's slices and one-way doors | Fixed for N2 once reviewed; eight choices open for the user (its section 14.4), none of which holds up its first build slice |
| [sync.md](sync.md) | Sync between machines, changing the page machine, upgrade | Direction (N5, N6); changing the page machine **fixed** |
| [page.md](page.md) | N4 in detail: the page's map, every user action and the state of what the user sent, the names the page and the agents share, the cards, agents and their output, machines, "needs you", what the page asks of the local API, performance; a static mock in `page-mock/`. **Its section 21 is N4's plan**: the slices, the local API by slice, the acceptance | A design for confirmation, third draft on the settled delivery, with its review's findings applied; its proposals (its section 20) all answered by the user. Section 21 is new (revision 3, after its review and its narrow check), with three questions still open for the user (its 21.9) |
| [client.md](client.md) | The desktop client (decisions 138 to 143): a Tauri 2 window on the daemon's page, how it finds and starts the daemon, its terminal and the rule that isolates it, the two packages | A design for confirmation (new) |
| [perf.md](perf.md) | The large data set, the tiers, how it is measured | Numbers fixed; measuring is direction |
| [code.md](code.md) | A request's path, reactions, the division of the code | Fixed for N1's parts |
| [changes.md](changes.md) | Revisions 3.4, 3.3, 3.2, 3.1, and revision 3's ledger | |

## 1. In one page

- **Project → intent.** No workspace, no unit, no Herdr, no terminal.
- **One manager per project**, always there on the page machine, for project-level things.
  **It coordinates and never touches code**: it sets the order of merges across intents and
  says whose turn it is. **The team merges**: the teamlead merges its line into the trunk on
  its own machine, pushes, and records the result. The page machine needs no checkout.
  **One team per intent**, whole on one machine, organized by its teamlead.
  Workers come only from the teamlead's command.
- **The user makes projects and intents and nothing else directly.** The user steers through
  channels, gates and approvals, and may stop any turn and close any agent. The user writes
  on the page machine only.
- **Conversation is channels**: one per project, one per intent. Any message may have a
  thread; a task's thread is the thread under the message that announced it. **A message has
  at most one @**; it says who is prompted. A message is given between turns: that is
  today's condition, not a principle (decision 116). Every notice
  (a delivery, a handoff, a merge request, a reminder) is such a message; nothing has a
  route of its own.
- **The product does not enforce workflow.** How many reviews, who reviews, whether a person
  confirms a merge: recorded and shown. What it enforces is mechanism: a delivery has a
  note; a line's close and a team's finish have a handoff.
- **Every machine has one database with everything in it.** Every row has one writer: the
  role "page machine" (the project stream) or one machine (its machine stream).
- **One way to sync**: the SQLite session extension's changesets, on one connection the page
  machine opens, either as increments or as the whole content of a stream. Any conflict
  stops; nothing is overwritten.
- **An input is one row, and what became of it another**, written by the side the input
  names. For what is sent to an agent that row is a **delivery** with one state, the same
  for a message, an answer, a stop and a close, whoever wrote it
  ([delivery.md](delivery.md)). The page shows one of five words. An action id does
  not prove an effect: the sidecar marks "possibly issued" before it writes.
- **workriver starts and holds every agent**: a Rust sidecar per agent, on the local `claude`
  or `codex`. One kind of token, one entry.
- **One page machine at a time, chosen by hand.** A machine is the page machine because the
  user runs `workriver serve` on it. It takes the role when the previous one's service is
  stopped (nothing is lost), or, when the previous one cannot be reached, after the user
  confirms an emergency (its unsynced tail is void). A number goes up each time; the highest
  number wins.
- **Code travels by git only, and there are no sites.** A project has a list of
  repositories, each with a name and its own code source: a remote URL (then any machine can
  work in it, and on each machine it has a fixed place under workriver's data directory) or
  a local path (then it lives on that machine only). A line says which repository it is in;
  an intent may have lines in several. The merge queue is the project's, across its
  repositories. A delegation names a machine. workriver runs no git; it tells the agent the
  places.
- **The switch to the new system is complete and direct.** Nothing reads the old data.

## 2. Glossary

One term per concept, used in every file.

| Term | Means | Table |
|---|---|---|
| machine | A computer running workriver | `machine` |
| page machine | The machine that serves the page now, because the user ran `workriver serve` on it. In sync it is the hub; the owner value of its role is `hub` | `hub` |
| page machine number | The count of how often the role was taken. The highest one a machine has seen decides whose project data it accepts | `hub.n`, `meta.seen_hub_n` |
| side | Where a recipient or a target lives: the page machine's side (the user, the managers) or a team's machine | — |
| project stream (P) | The rows the page machine's role writes, and their packets | `packet` |
| machine stream (M) | The rows one machine writes, and their packets | `packet` |
| packet | One transaction's changeset in a stream | `packet` |
| whole content | Everything an owner currently owns, as one changeset at a watermark | — |
| project | One or more repositories and their goal | `project` |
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
| finding | A problem a review found; the teamlead accepts, rejects or defers it | `finding` |
| merge request | A teamlead's request to merge one exact pushed commit of a line. The manager gives it its place in the order and its **turn**; the team then merges and records the **result** | `merge_request`, `merge`, `merge_result` |
| delivery note | The sentence a task is delivered with; a message in its thread | `message` |
| handoff | What a line's close and a team's finish must write; a message | `message` |
| channel | The project channel; an intent channel | `message`, `chat_order` |
| thread | The flat replies under one message of a channel (its root). A task's thread is the one under the message posted when the task was made | `message.thread_root` |
| recipient | The one a message is to be handed to: at most one | `message.recipient` |
| input | What the user does on the page that takes effect on another machine's row: a channel message, a gate answer, an approval answer, an operation on an agent | each its table |
| delivery | One thing sent to one agent (a message, an answer, a stop, a close) and its one state; kept by the agent's side | `delivery` |
| order number, arrival number | The two integers that order what is handed to one agent: the first from what the thing is and who wrote it, the second from when it arrived on the agent's side | `order_no`, `delivery.arrival_no` |
| take, hand | The sidecar asks for one delivery and says its situation; the daemon records `handed` and gives one | the frames `take`, `ask` |
| receipt | The answering side's one row about a gate answer or a sweep: its progress and its result | `gate_receipt`, `order_receipt` |
| approval | A harness's request that the user allow an operation | `approval` |
| delegate / supersede / split | Give an intent to a machine / a new intent replaces an abandoned one / a new intent takes part of another | columns of `intent` |
| to-do | One item of a project's roadmap: something that has not started. A title, a few sentences, a size, a place in the order. Starting it makes an intent draft and the to-do is gone | `todo` |
| sidecar | The small process that holds one agent's process | — |
| client | The optional desktop application: a window that loads the page from the daemon, with a terminal of its own. It holds no data and no rule of the product ([client.md](client.md)) | — |
| daemon | The one process per machine that holds the main database | — |
| reaction | Code that reads the present state after a change and brings things in line | — |

## 3. What is fixed now and what is direction

### 3.1 Fixed now

Everything N1 builds, and every one-way door whichever segment builds on it:

- [data.md](data.md) whole; [inputs.md](inputs.md) whole; [chat.md](chat.md) sections 1–8;
  [permissions.md](permissions.md) whole.
- This file's sections 5 (state machines, `team finish`, `intent done`) and 9.1 (N1's
  acceptance).
- [runtime.md](runtime.md) sections 4.1, 9, 11, the action record of section 2, and the
  brief's contents in section 7. [sync.md](sync.md) section 5 (changing the page machine). [code.md](code.md) sections 1, 2, 4.1 and
  N1's rows of 4.2 and 4.3. [perf.md](perf.md) section 3.

### 3.2 Direction

N2: the sidecar's details, recovery, close. N3: Claude. N4: the page. N5 and N6: the sync
exchange, the mechanics of changing the page machine, upgrade. Each is detailed and reviewed before it
starts. What these files say about them is revision 2 where it still holds, corrected by the
decisions, and not expanded.

N2 has its detail: [sidecar.md](sidecar.md). It has eleven one-way doors of its own, listed
in its section 11 and not repeated in the table below, and changes none of the table's.

### 3.3 The one-way doors

A one-way door is a decision later segments build on and could not undo without changing
tables or meanings. All are decided now. "3.1" marks what this correction added or changed.

| # | The decision | Where | |
|---|---|---|---|
| 1 | Every synced row has an `owner`, `hub` or a machine id, that never changes; two kinds of stream | [data.md](data.md) §1 | |
| 2 | Which stream each kind of record belongs to: by record. **A delivery is kept by the side its agent lives on: a manager's in P, a teamlead's or worker's in its machine's stream; the user has none** | [data.md](data.md) §2 | 3.1 |
| 3 | No row is deleted through a stream; no foreign key or trigger on a synced table; a missing referred row is "not here" | [data.md](data.md) §1 | |
| 4 | **Every key and unique index of a synced table is the writer-made `id` or contains `owner`**: two valid writers never stop each other | [data.md](data.md) §1, §4 | 3.1 |
| 5 | UUIDv7 keys | [data.md](data.md) §3 | |
| 6 | An agent's id is stable; an input names its exact target: `(agent, generation, turn)`, `(agent, generation, request)`, `(machine, pid, start, marker)`. **A close names a generation; a sweep carries its list; there is no "all"** | [data.md](data.md) §3; [inputs.md](inputs.md) §2.4 | 3.1 |
| 7 | Order across machines is a stored integer from one machine (`ord`, `pos`), never ids or clocks. **Three orders: arrival (`ord`), handing per agent (the order number, then the arrival number), publication (`pos`)** | [data.md](data.md) §3; [chat.md](chat.md) §3; [delivery.md](delivery.md) §6 | 3.1, 3.5 |
| 8 | One write connection; a session per transaction; one transaction, one stream, one packet | [data.md](data.md) §4 | |
| 9 | Chat joins the caller's transaction, passed as an opaque unit of work | [data.md](data.md) §4; [chat.md](chat.md) §4 | |
| 10 | The packet and progress tables; consecutive `seq` and the `prev` chain; packets kept only to be sent | [data.md](data.md) §5.1 | |
| 11 | The check: **the real table against the registry before any change**, then the change's shape, ownership, no delete; **a whole content is inserts only and is checked before the delete**; any conflict aborts. **The store refuses to open a database that breaks the rules** | [data.md](data.md) §4 item 8, §5.2, §5.3 | 3.1 |
| 12 | The whole content of a stream: same format and apply, replaces everything of that owner at a watermark | [data.md](data.md) §5.4 | |
| 13 | Schema changes are free: equal versions to sync, the same migration everywhere, **every stream sent whole once after it, each row converted from itself alone** | [data.md](data.md) §5.5 | 3.1 |
| 14 | An input is a row in P with `ord` (a counter row of P) and the side that must answer; what became of it (a delivery, or a receipt) is keyed by the input's id and `owner`, and read only from that side | [inputs.md](inputs.md) §1.1 | 3.1, 3.5 |
| 15 | **One state per delivery, eight values, changed only by a row of the one transition table and only by the side that keeps it; five words on the page.** A receipt (a gate answer, a sweep) keeps progress and result as two columns | [delivery.md](delivery.md) §3, §4; [inputs.md](inputs.md) §1.2 | 3.5 (replaces 3.1's) |
| 16 | **The sidecar takes, the daemon commits `handed` and then gives one, the sidecar acts and reports, the daemon writes the state. The sidecar marks `possibly_issued` before it writes and acts once per action id; a delivery has at most one attempt that may have reached its object (one provably not written waits again). One message in progress per agent, one answer per request. Only evidence that names the delivery moves it; `unknown` can only become `effect`** | [delivery.md](delivery.md) §2, §4, §5; [inputs.md](inputs.md) §1.3; [runtime.md](runtime.md) §2 | 3.5 (replaces 3.1's) |
| 17 | **One predicate, "project state is current", holds back the arrival of an input and starting a team from a delegation, and nothing else.** Inputs then arrive in `ord`, and arrival asks nothing about any agent; settled means the team's row is `stopped`; history triggers nothing | [inputs.md](inputs.md) §1.6 | 3.1 |
| 18 | **A close is a fence from its arrival; a launch writes its row before spawning, and a close asked while an agent is starting waits as a delivery (decision 86); what the user closed only the user starts again**. An unbound agent is observed again on child exit or lock release, with the two file and process checks in §2.6 | [inputs.md](inputs.md) §2.4, [sidecar.md](sidecar.md) §2.6 | 3.1 |
| 19 | The shape of chat: two kinds of channel; **a thread is a message's optional root, flat; at most one recipient per message, with its side fixed when written; a role recipient resolved by its side at arrival or when the role gets a holder; a delivery bound to the turn its evidence names; a post's turn recorded only when certain** | [chat.md](chat.md) §1–3 | 3.1 |
| 20 | Chat's interface and that only it reaches its tables; **the caller passes the recipient and its side; the recipient's scope is checked at acceptance** | [chat.md](chat.md) §4, §5 | 3.1 |
| 21 | **Every notice is one message with an @; nothing has a route of its own** | [chat.md](chat.md) §7 | 3.1 |
| 22 | Permissions: token → principal at the entry; **the target resolved and authorized inside the operation's transaction; default deny for everyone, the user and the services included; an id carries no right; a credential serves one purpose**; no inheritance; a blind worker's scope is one thread, for its whole life | [permissions.md](permissions.md) §1 | 3.1 |
| 23 | An intent is two rows: the project's half and the team's half | [data.md](data.md) §6 | |
| 24 | Handoffs and delivery notes are messages written by their own command; rows hold only the id | [chat.md](chat.md) §7 | |
| 25 | **Every operation that adds work or agents is fenced by `team.state = working` in its transaction; `intent done` needs the finished team, its handoff in the channel, every agent closed, no approval pending, on a copy based on the present schema** | this file §5.1, §5.2; [permissions.md](permissions.md) §5 | 3.1 |
| 26 | **The page machine number: it goes up at each take; a machine remembers the highest page machine it has seen (number and machine) before acting on it, serves only when what it has applied is that one, and accepts project data only from it; what a peer announces and what is applied must agree; equal numbers stop, a third machine refuses both, and `--keep` on a machine that saw the dispute settles it** | [sync.md](sync.md) §5 | 3.1, 3.2 |
| 27 | The sidecar never touches the main database; an agent's output and its action record are a file of its own | [runtime.md](runtime.md) §1, §3 | |
| 28 | A reaction reads present state and is safe to repeat | [code.md](code.md) §2 | |
| 29 | One owner per state; the store owns the mechanism, the domains own the tables; reads go through the owner | [code.md](code.md) §4.1 | |
| 30 | Code travels by git only | [sync.md](sync.md) §7 | |
| 31 | Nothing for the old system's data | [data.md](data.md) §6.4 | |
| 32 | **No sites: a delegation names a machine; no directory is registered or checked; the code's place on a machine follows from the project and the repository** | [data.md](data.md) §6.1 | 3.2 |
| 33 | **What is known, what was refused and what is not known are different states: `no_effect` (refused, or taken and unused; one provably not written waits again, decision 119), `moot` (nothing was done and its object is gone), `unknown` (handed, and watching ended). `unknown` can only be promoted, on evidence matched to it. A lost input ends `input_lost` with no lookup** | [delivery.md](delivery.md) §3, §5 | 3.2, 3.5 |
| 39 | **The order of what is handed to an agent is one stored number per thing, computed once when it is written (close 100, stop 200, answer 300, messages 1000 to 4000 by the writer), and the arrival number. No code maps a kind to an order and nobody sets a priority** (decisions 105, 108) | [delivery.md](delivery.md) §6; [data.md](data.md) §6.2 | 3.5 |
| 40 | **What waits for an agent is in the database and nowhere else. To hand a delivery the daemon never reads whether an agent is idle, and it never pushes one; the sidecar asks** (decisions 102 to 104, 106) | [delivery.md](delivery.md) §2; [runtime.md](runtime.md) §12.1; [sidecar.md](sidecar.md) §15 | 3.5 |
| 34 | **`owner` is compared as exact text in every key; a divergence is never overwritten by an ordinary whole content** | [data.md](data.md) §1, §5.4 | 3.2 |
| 35 | **Who writes what of a merge: the request and the result are the team's machine's rows (the team merges); the order and the turn are the page machine's (the manager coordinates). The request names an exact candidate commit; the result records the resulting one. The page machine needs no checkout** | [data.md](data.md) §2, §6; this file §5.6 | 3.3 |
| 36 | **A project has a list of repositories, each with its own code source (a list of one has no special case); the rows are the project stream's. A line names its repository and keeps it; a merge request and its result carry it. A line in a local-path repository is made only on that repository's machine. The merge queue is the project's, across repositories** | [data.md](data.md) §2, §6.1, §6.2; this file §5.6 | 3.4 |
| 37 | **Storage is behind ports (decisions 67, 70). An owner's logic depends on its own port, in its own terms, and may not see: `rusqlite`, SQL, a table, the store; a stream, a packet, a watermark, `owner`; the exchange between machines (`sync`); the name of a backend. Two backends can stand in one codebase: a second is added without editing an owner's rules or a port's signature. A port says who is responsible for a record, as a side or a named field; no generic database layer. Inside it, costly to change once built on: a unit's closure may be run again and has no effect outside the unit; ports are synchronous; the SQLite backend's types live in the store crate** | [code.md](code.md) §4.1, §4.5 | 3.4 |
| 38 | **What an agent is made for is a fixed attribute of its row, written when the row is made and never changed. A blind review's worker carries its task (`agent.blind_task_id`); the row identifies the principal, and the named task supplies the thread. No principal and no scope is worked out from a task's state, so neither changes during an agent's life** (decision 78) | [data.md](data.md) §6.2 `agent`; [permissions.md](permissions.md) §2, T6a; [chat.md](chat.md) §5 | 3.4 |

**Gone with decision 53** (they were asked for by round 3 and the prototype's review, and
are not needed under the new way to change the page machine): a chain of handover records
carried in the `hub` rows and validated at every exchange; a proof of a common prefix that
survives pruning; rules for the moment of a handover (deliveries accepted but not issued at
the cut, making a running manager quiet); a durable "set aside" state; cursors qualified by
a lineage (one integer, the page machine number, does it); a list or a reconciliation of
receipts after an emergency. Door 26 replaces all of them.

**Gone with decision 54**: the site table, registering a directory, checking that a
directory is a checkout, the per-site approval mode, and "a project with no directory on
the page machine cannot be merged".

**Gone with decisions 102 to 115** (they came from review rounds, not from the user;
[changes.md](changes.md) has the list): the daemon accepting a message only for an agent
it saw idle; the consumer's walk of waiting inputs; the hand-over order "P first, then
channel heads, then `created_at` and `id`"; `next_for`, `waiting`, `accept` with its
"later"; the receipt of a delivery with progress and result in two columns, and the
reason codes `not_issued`, `no_echo`, `agent_gone`; the derived tables `chat_settled` and
`chat_settled_input`; the queue of one held prompt in the sidecar and its `busy`; a
fresh `owed` that withdraws; issuing a prompt again where a harness deduplicates;
resending.

**Gone with decision 78** (a blind review gets a worker made for it): a worker that
becomes a blind worker while it holds an undelivered blind review and turns back at its
delivery; "an agent holds at most one undelivered blind review" and its refusals in
`task assign` and `task start`; a scope built from an undelivered task at every call; the
recipient's scope asked a second time before a prompt is written; a delivery accepted and
not yet written whose recipient was given a blind review meanwhile, and its question.
**Gone with decision 75**: the count of review rounds.

**Gone with decision 43**: the per-intent range of worker models and its refusal.
**Gone with decision 48**: per-recipient state of one message, its summary, a partial void.

**Two-way doors**: column and command names; display numbers; thresholds; the time columns
a table carries; the split into modules; the page's layout; the library that windows lists;
how performance is scripted; whether the one recipient is a column or a table.

### 3.4 The user's decisions of 2026-12-02, decisions 86 to 100 of 2026-12-01, and decisions 102 to 153

In the user's words. The numbers are the ones the decisions were recorded under.

| # | The user | What it decides | Where |
|---|---|---|---|
| 71 | «按推荐吧» | **Set aside by decision 113.** (It was: a message that "cannot be confirmed" may be resent once per message.) Resending is not done; what was built for it stays in the code and is not offered | [delivery.md](delivery.md) §11 |
| 72, 73 | «基准偏了可能、依赖有必要的话就加，依赖许可证和维护没问题就行，不加的情况是指显著影响体积或内存使用等»; «在满足基准的情况下 有依赖就不要尽量手写» | A dependency is preferred to hand-written code when it is needed, its licence and maintenance are fine, and it does not notably add size or memory. The manager judges each one and reports it. The `uuid` crate makes the ids | [code.md](code.md) §4.1, §5 row 17; [data.md](data.md) §3 |
| 74 | «我想象的场景是teamlead最后准备merge了at我或者manager说准备好了，manager看到跨intent的整体状态 告诉他等一下或者现在合并»; «都做完了先保留吧，加个小patch，这些command现commentout不开放»; «根本不告诉agent有这3个；既然不存在 鉴权不需要改吧» | The user never asked for a merge queue. What is built stays; `merge queue`, `merge turn` and `merge return` are not in the command line, its help or the built-in guides in this version; authorization is unchanged; `merge request`, `withdraw`, `done`, `failed` stay; the page shows neither the queue's order nor whether a merge had a turn | section 5.6; [permissions.md](permissions.md) W19–W21, R9; [runtime.md](runtime.md) §7, §11; [code.md](code.md) §4.3 |
| 75 | «去掉，自己数一下就知道的东西» | Review rounds are not counted. The review tasks and the commit each reviewed remain as records | section 5.4 |
| 76 | «a吧» | A manager whose launch failed stays stopped with the reason until the user starts the project again; the page service's start does not try again | [permissions.md](permissions.md) X10, X12; [runtime.md](runtime.md) §7 |
| 77, 78 | «task assign的时候假如是盲审强制创建新的worker呢»; «可以»; «不对；盲审以后改成"指派时强制新建 worker"现在做；sandbox现在不做» | Assigning a blind review makes a new worker for it, in one step. That worker is the task's for its whole life: its thread only, no other task; after delivering it stays for questions until the teamlead closes it. Done now | section 5.4; [permissions.md](permissions.md) §2, T6, T6a; [chat.md](chat.md) §5; [data.md](data.md) §6.2 `agent` |
| 77 | «现在intent里的sandbox agent也可以用同样的机制，sandbox是切断网络等隔离起来绝对防止信息外发» | Later, not now and not designed: a sandbox agent by the same mechanism (section 9.2) | section 9.2 |
| 79 | «b 我觉得b逻辑上更简单» | An idle worker with a task assigned and not started is reminded in that task's thread, as for a task it is doing. Two cases only: a worker that has a task; a worker that has none | [runtime.md](runtime.md) §6 |
| 80 | «启动中系统知道？ui上启动中不让按关闭不就行了» | **Replaced by decision 86 below.** It was: While a manager or teamlead has a start request pending, or an agent is starting, Close is disabled. A close request is refused with the reason: “It is starting. Close it once it has started.” The pending start stands | [inputs.md](inputs.md) §2.4; [permissions.md](permissions.md) W29, T16, X11 |
| 81 | «系统机制不变 底层是新的id 但是人类识别用的ixx的id保持一致 怎么样»; «任务编号本身系统id也是独立的吧，那新的intent里从头开始更好理解吧» | Superseding makes a new intent with the same display number. Task numbers start again at 1. The page groups earlier attempts under the present one. A split gets a new number | sections 5.1, 7.2; [data.md](data.md) §6; [permissions.md](permissions.md) W15–W16 |
| 83 | «直接改成加队列吧 队列的实现用什么»; «等等 我的理解是这个队列是sidecar用的 sidecar读取然后安排agent 所以读取到关闭 能瞬间关闭 理解一致吗»; «准确说是个订阅模型？sidecar订阅主进程 ，然后自己内部queue？» | The sidecar subscribes to the daemon. What is sent to an agent is a row; a close the sidecar reads takes effect at once; the outcome comes back as a notice. The daemon never calls a sidecar and waits, and applies each sidecar's notices in order (by its one consumer, decision 85). **The queue inside the sidecar, which this decision was first read as, is taken out by decisions 102 to 104: what waits is in the database, and the sidecar asks for one at a time** | [runtime.md](runtime.md) §2, §12; [code.md](code.md) §2, §5 rows 4, 5; [permissions.md](permissions.md) X6–X8, X18, X23, X25; [inputs.md](inputs.md) §1.3, §2.4 |
| 85 | «我原来的image是主进程只有一个pub 所有的事件都进去（或者分topi），sidecar订阅 是自己的事件就进自己的queue处理 ，不是的就丢弃？»; «回来就是一反向的，sidecar—》主进程的queue的意思？»; «两个方向在主进程里是2个queue还是1个». The sketch: in the main process a box "event 分发" fed from outside, with a line to each sidecar; each sidecar has its own queue before its agent; arrows from the sidecars back to a box "接收用 queue" in the main process, which feeds "单一消费者" | In the daemon, out: one dispatch, no queue; it reads from rows and sends to that agent's sidecar only (`owed` at a binding, `more`, and `ask` in answer to a `take`) (not to all for each to discard: a blind worker's sidecar must not receive another agent's content). In: one queue for the whole daemon and one consumer, which alone writes what is so, binds, publishes and spawns. No task per agent. The dispatch needs no list of recipients: the agent is on the request's row, and the connection is the consumer's map | [runtime.md](runtime.md) §12.1 item 4, §12.7, §12.8; [code.md](code.md) §2, §4.3, §5 row 5; [permissions.md](permissions.md) X6, X8, X18, X25 |
| 86 (2026-12-01) | Recorded on the intent, replacing decision 80 | A close asked while an agent is starting waits as a row (a waiting close delivery): no refusal, and the page does not disable Close. It is handed when the generation binds, first in what is owed, and the sidecar closes at once, writing no prompt. There is no way to call a start back. A sidecar that never connects: the daemon carries the close out when the launch deadline fails the launch | [inputs.md](inputs.md) §2.4; [permissions.md](permissions.md) W29, T16; [runtime.md](runtime.md) §12.2, §12.6; [sidecar.md](sidecar.md) §2.7 |
| 87 (2026-12-01) | «一定要按时间来定吗？» | Time limits, first version: events first. Two deadlines only: one launch deadline that covers the launch up to the harness being up (the sidecar has no limit of its own on the harness's start), and a short forced end at a close, a few seconds. No deadline for a prompt written and not confirmed: it is settled by an event (the harness's confirmation, the turn's end, the sidecar's or the harness's death, the user's close; "the user's stop" stood here until decision 137) and the page shows how long it has been in progress. The other times the user sees (`lost` after silence, observing again, the quota check) take the design's values and are replaced by an event wherever one exists | [sidecar.md](sidecar.md) §2.7, §4.4, §6.1, §14.5 |
| 88 (2026-12-01) | Recorded on the intent | A sidecar that holds its lock and does not answer is ended by the user's sweep alone, never by the daemon. A harness that lives on after its sidecar is certainly gone is ended by the daemon itself: that one process, after its pid and start time are checked again | [sidecar.md](sidecar.md) §2.6, §2.7, §6.5 |
| 89 (2026-12-01) | Recorded on the intent, confirmed after questions | An agent leaves `waiting_quota` by itself when its harness says the account may be used again: it is `idle` again, its sidecar takes, and waiting messages are handed by the ordinary rule. workriver sends no prompt of its own. Stated limit: the message whose turn hit the limit is not sent again | [sidecar.md](sidecar.md) §8.2; [runtime.md](runtime.md) §6 |
| 90 (2026-12-01) | Recorded on the intent | A restarted agent is told so by one system message in its place | [sidecar.md](sidecar.md) §9; [runtime.md](runtime.md) §7 |
| 91 (2026-12-01) | «不能转化成UI元素吗»; «先按拒绝做吧» | A model's question to the user is a card answered on the page; one marked secret is refused. An MCP server's form is refused for now | [sidecar.md](sidecar.md) §5.5; [inputs.md](inputs.md) §2.3 |
| 92 (2026-12-01) | Recorded on the intent | Codex keeps `ask` and `auto`. Under `auto` a denial by the automatic review is a card with one action, "approve one retry": it records consent only, the original command stays declined, a retry is reviewed again. A review that timed out is a notice. Stated limit: the card does not show what came of the retry | [sidecar.md](sidecar.md) §5.1, §5.5; [inputs.md](inputs.md) §2.3 |
| 93 (2026-12-01) | «不正常退出按进程树我能理解»; «进程树可以» | At a close the harness is first asked to exit the normal way; what is still there and is tied to the agent by the process tree read while the harness lived, or by its session, is ended, marker readable or not, each after its pid and start time are checked again. A crash goes by the marker | [sidecar.md](sidecar.md) §6.1, §6.4; [runtime.md](runtime.md) §5 |
| 94 (2026-12-01) | Recorded on the intent | When a dead agent is recovered, what its previous start left is ended before the new start, and the restart message says so | [sidecar.md](sidecar.md) §6.4, §9; [runtime.md](runtime.md) §7 |
| 95 (2026-12-01) | «死掉的时候显示个重启按钮不就行了» | After the user force-ends an agent that does not answer, it stays ended and its line shows a start button; it is not started again by itself. A manager or a teamlead that really crashed is still recovered | [sidecar.md](sidecar.md) §6.4; [runtime.md](runtime.md) §7 |
| 96 (2026-12-01) | «CODEX_THREAD_ID 这个环境变量呢»; «加上» | For Codex, `CODEX_THREAD_ID` equal to the agent's session is a second marker: an extra clue, within its stated limits. **Removed on 2026-12-06** | [sidecar.md](sidecar.md) §6.1 to §6.3, §10; [runtime.md](runtime.md) §5 |
| 97 (2026-12-01) | «codex的事件不是记录在sqllite里吗？»; «那就做办法1 办法二那个不要» | The recorded `tool` event keeps the command's process; a crash sweep also takes the session of each recorded command process. Nothing is listed by working directory; the page says what is left can be ended by hand or by restarting the machine | [sidecar.md](sidecar.md) §4.3, §6.3, §6.4 |
| 98 (2026-12-01) | «sqllite不要删字段 返回的全部都保存下来» | The sidecar's file keeps what the harness returns whole: each frame as received, beside the mapped fields | [sidecar.md](sidecar.md) §4.1, §4.3, §7 |
| 99 (2026-12-01) | «我要的就是完整的输出 结果上是完整的原始帧就可以» | What is kept whole is the complete output: the completed item's frame. A streamed delta keeps its mapped text and no raw frame | [sidecar.md](sidecar.md) §4.1, §7 |
| 100 (2026-12-01) | «他也应该走审批一条路吧 只不过是带有时限的审批 不然还得造一条单独的路径？»; «加个timeout 过期就自动作为拒绝记录» | The card of a denial goes the same path as every approval, with a time limit: unanswered at the limit it is settled as declined by the sidecar, and nothing is sent to the harness. **1 minute** in the first version, adjustable in one place. While it is open it is a pending approval like any other, so "needs you", no idle reminder for its agent, and the refusals of `team finish`, of closing a finished team's teamlead and of `intent done` last at most that minute. It never holds its agent | [sidecar.md](sidecar.md) §4.5, §5.5, §14.5; [inputs.md](inputs.md) §2.3 |
| 82 | «这种情况task drop掉 然后新建task的流程是不是更简单？» | A blind review is assigned once. To change reviewers, drop the task and make a new blind review with its own thread and a new worker | section 5.4; [permissions.md](permissions.md) T6a |
| 102 | «为什么要看agent空闲？？»; «sidecar里不是有queue？»; «实装暂停 fable完整查看设计 审查有没有不符合新的投递模型的旧设计残留» | The daemon does not wait for an agent to be idle and does not choose by an agent's state. That a message is given between turns is the sidecar's to state, when it asks (decisions 103 to 106; and 116: it is a condition, not a principle) | [delivery.md](delivery.md) §2; [runtime.md](runtime.md) §12.1, §12.5 |
| 103 | «整个消息投递没有明确的状态管理才是问题»; «我希望按照message的生命周期追溯整理，不要基于现在的系统设计是怎么样的» | Delivery gets explicit state management, built from one message's life traced from first principles, not from the design as it was. Who queues and who waits follows from the states | [delivery.md](delivery.md) §3, §4 |
| 104 | «一条一条，加个优先度 1、2、3 优先度高的先投送» | One at a time: what waits is in the database only; the sidecar asks for the next; the daemon stores `handed` first and then gives it. A message has a priority; the higher is handed first, then by arrival | [delivery.md](delivery.md) §2, §6; [sidecar.md](sidecar.md) §4.4, §15 |
| 105 | «1最高»; «不由谁定，写死了 人高于manager高于teamlead高于worker 就是sidecar要消息 主进程按优先度，时间排序投递»; «那就4级» | Four levels, fixed by who wrote the message and set by nobody: 1 the user, 2 a manager, 3 a teamlead, 4 a worker | [delivery.md](delivery.md) §6; [chat.md](chat.md) §2 |
| 106 | «我希望统一成一个机制» | Everything sent to an agent goes through one mechanism with one set of states: a message, a stop of the running turn, a close, the answer to an approval or a question | [delivery.md](delivery.md), whole |
| 107 | The page "a message's life", second draft, question 1 = a | A message "took effect" when the model gives its first output in the turn the message started, not at the turn's end. **Replaced on 2026-12-06** («现在的两步保留 条件改成or»): both kinds of evidence are kept and either is enough, the harness's echo of the message or the model's first output after it; one state, not two in sequence | [delivery.md](delivery.md) §5; [sidecar.md](sidecar.md) §5.2 |
| 108 | «a ；优先级的存储全部设计成数字» | A message written by the system has level 1, like the user's. The whole order is stored as one number (a close, a stop, an answer, then the message levels), not a kind that code maps to an order: smaller first, then the arrival number. The numbers are the design's: 100, 200, 300, 1000, 2000, 3000, 4000, with gaps | [delivery.md](delivery.md) §6; [data.md](data.md) §6.2 |
| 109 | Question 3 = a | Starvation of a lower level is not handled. The page shows each waiting message's place and how long it has waited | [delivery.md](delivery.md) §6; [chat.md](chat.md) §3.2 |
| 110 | «先按a做 简单» | After the user stops a running turn the agent takes the next waiting delivery by the ordinary rule; no "held by the user" mark and no "continue". Known: stopping and writing nothing makes the agent go on with what waits. For now | [delivery.md](delivery.md) §7 |
| 111 | Question 5 = a | The page offers "take back" for a waiting message only. A waiting stop or answer can be taken back by the mechanism and has no button now | [delivery.md](delivery.md) §4.2; [inputs.md](inputs.md) §1.5 |
| 112 | Question 6 = a | A message written to a role that still waits when the role's holder is closed or changes goes back to `unclaimed`, and the next holder gets it. One written to a named agent that is closed ends "not delivered: the agent is closed" | [delivery.md](delivery.md) rows 3, 9 |
| 113 | «先不做重发了»; «先不做» | Resending is not done for now: no transition, no button, no command, no word in a guide. What is built for it stays and is not offered, as with the merge queue. Sets decision 71 aside | [delivery.md](delivery.md) §11; [chat.md](chat.md) §4; [permissions.md](permissions.md) W31 |
| 114 | Question 8 = b | When a message an agent sent ends "did not take effect", "cannot be confirmed" or "not delivered" for good, the system tells that agent: one system message. Such a notice that itself fails causes no further notice. (As first recorded it also covered messages the system wrote; decision 117 says those have no sender) | [delivery.md](delivery.md) §10, row 24 |
| 115 | The last question of the page = a | **Replaced by decisions 117 and 118.** (It was: when the writer of a failed message cannot be told, the failed message appears under "needs you") | [delivery.md](delivery.md) §10 |
| 116 | «那就打断啊 当时为什么有这个rule？»; «以后设计整个这个规则都不要。 现在按照(一) 只针对刚才那个窄缝。做» | **A correction of the record**: "an @ never interrupts a running turn" (decision 33, recorded "as decided") was never the user's; it came from the manager's proposal of 2026-11-30 and the design rounds. Now: a message is given between turns in the ordinary case, because the sidecar asks when its agent is free; when the agent started a turn between the asking and the giving, the sidecar writes the message all the same (under Codex it joins the running turn): no refusal, no "not written", no notice. Later, not now: the condition goes and messages may be written into a running turn | [delivery.md](delivery.md) §8; [sidecar.md](sidecar.md) §4.4, §5.3 |
| 117 | «谁发的告诉谁啊» | One rule for what did not get through: whoever sent it is told, nobody else. A message the system wrote has no sender. A sender that can no longer be told: nothing further. Replaces 115 | [delivery.md](delivery.md) §10 |
| 118 | «人发的needs you ， anget发的告诉他不行了» | Completes 117: what the user sent and did not get through appears under "needs you", besides its state; what an agent sent: that agent is told by the one system message of 114 | [delivery.md](delivery.md) §10; section 5.2 |
| 119 | Confirmed 2026-12-02 | The base rule changes: an attempt is recorded before it is made, and a delivery has **at most one attempt that may have reached the object**. A delivery whose attempt provably was not made (the sidecar reports it wrote nothing, or a dead generation's readable file has no mark) goes back to `waiting` with its numbers and is taken again. Written with an outcome not known stays `unknown` and is never given again by itself. The resend button stays not done (113) | [delivery.md](delivery.md) §2 (B4), rows 14a and 17, §5.2 |
| 120 | Confirmed 2026-12-02 | **Replaced on 2026-12-06**: a stop is done when its interrupt has been written or the turn has ended, whichever comes first; nothing is concluded about why the turn ended. Before: a stop that was written while its turn ended another way ends `no_effect` (tried, and known not true), not `moot`. The page says "did not take effect: the turn ended another way" | [delivery.md](delivery.md) row 14, §5.1 |
| 121 | Confirmed 2026-12-02 | A stop may end `unknown`: it was written, and then the harness died or the outcome is in doubt. `unknown` is no longer for a message and an answer only | [delivery.md](delivery.md) rows 15, 17, 17a and 25, §5.1, §5.2 |
| 122 | Confirmed 2026-12-02 | The sidecar states in `hello`, from version 1 on, which kinds of request and which shapes of answer it can carry out. The daemon hands a sidecar only what it stated; anything else keeps waiting and the page says why ("this agent's running sidecar is older"; a message or a close is delivered after the agent's restart, an answer or a stop ends "not delivered" with that generation). The outcome "not written: not supported" is removed | [delivery.md](delivery.md) §2, row 7, §7; [sidecar.md](sidecar.md) §3.2, §3.3 |
| 123 | «不处理» | After a loss of power that loses the sidecar's "about to write" mark, one message that was written goes back to waiting and is written twice. Known and accepted: one duplicated message, nothing damaged, nothing lost. Not handled: no `fullfsync`, no measurement for it | [sidecar.md](sidecar.md) §4.1 |
| 124 | Confirmed 2026-12-02 | What the user sent and did not get through is under "needs you" with no condition by kind (a stop or an answer that ended `moot` too), and leaves when the user has read it, by the read record of a message that @s the user; nothing is deleted. That record (`chat_read`) could not carry the thing itself; settled by decision 125 | [delivery.md](delivery.md) §10; section 5.2 |
| 125 | Confirmed 2026-12-02 | A system message means "know it"; "needs you" means "do something". What the user sent and did not get through is told by one system message that @s the user, posted by the side that writes the end, in the same unit: the same act as for an agent sender. It is under "needs you" only as any unread message that @s the user, and leaves when read (`chat_read`, unchanged). "Needs you" has three kinds. Where the message is posted for an answer, a stop or a close is settled by decision 127 | [delivery.md](delivery.md) §2 (B7), row 24, §10; section 5.2 |
| 126 | «先不设上限» | The returns of a delivery to `waiting` across an agent's starts are not bounded for now. The row keeps the count, the page shows it, and a take-back ends it | [delivery.md](delivery.md) §4 |
| 127 | Confirmed 2026-12-02 | The notice that a delivery did not get through is posted where the sender did it, one rule for every kind: a message, in its own place (channel and thread); an answer, in the thread of the approval or question card it answers; a stop or a close, in the channel where its agent is (its intent's; the project's for a manager), in no thread | [delivery.md](delivery.md) §10 |
| 128 | «行»; «替换»; «可以»; «可以»; «行 先这么做» | The page's choices. A task's name is its intent's number and its own (`i14#5`). A task's thread replaces the channel in the right column. A third switch, "agents", in the middle. Code shows one line at a time. The other projects' needs-you count stands beside "← 所有项目" | The page's own design (N4) |
| 129 | «原来的backlog没啥用。 合并成待办吧。 左侧是已经开始了的（包含准备委派） 待办就是原来的roadmap»; «a» | The left column lists the intents that have started: drafts being prepared for delegation, and delegated ones. The project's to-dos are the ordered list of what has not started: the old roadmap, with the old backlog merged into it; the manager's own notes are rows of the same list. A to-do is a light record (a title, a few sentences, its place in the order). The user and the manager add one. "Start" turns it into an intent draft that carries its title and text, and the to-do is gone | Section 5.1; [data.md](data.md) §6.1 `todo`; [permissions.md](permissions.md) W18, W18a, R21 |
| 130 | «你把intent的size tag丢了»; «标签现在没用» | An intent's size (S, M, L) comes back: on a to-do, carried to the intent at its start, shown on the intent's row on the left. Tags are dropped | Section 5.1; [data.md](data.md) §6.1 |
| 131 | «种类主要用于确认分支的前缀 应该是绑到unit上的»; «有强制力吗»; «行 spike也要，现在经常用» | An intent has no kind. The kind of work is the prefix of a line's branch, and it is enforced as in the present version: a line that names a repository has a branch that is `feat/`, `fix/` or `chore/` and a name, never its base; a spike's is `spike/` and a name. A spike stays: an experiment whose code is never merged, closed with what was learned | Section 5.3, section 5.6; [permissions.md](permissions.md) T2, T12 |
| 132 | «行 ，不要叫丢弃 叫 aarchieve» | The three additions to the to-dos are confirmed: `intent add` stays; a to-do can leave the list without being started; an intent's size can be set on the intent. Leaving the list without starting is **archive**: `todo archive`, state `archived` (not "dropped", which stays the word of a task and a line) | Section 5.1; [data.md](data.md) §6.1; [permissions.md](permissions.md) W18 |
| 133 | «给agent的，和允许agent发的都长id only比较好吧？ 给agnet选择他会用哪个？»; «行 这都页面机器查表就行了 不会影响后台逻辑对吧» | Agents see and write full ids only: messages given to an agent, command output and arguments. A name such as `i14#5` exists only on the page, which draws ids as chips and turns names the user types into ids at sending; a lookup on the page machine, nothing in the daemon, chat's `post` or the command line changes | [page.md](page.md) section 3.4; [data.md](data.md) section 3 stays |
| 134 | «行» (to «让manager开始他的时候呢») | Whoever starts a to-do, the user or the manager, one record card is posted in the project channel in the same transaction: "mgr 开始了待办《…》→ i16". It has no recipient: no delivery, not under "needs you". The page picks the new draft only when the user started it | [chat.md](chat.md) section 7; [data.md](data.md) §6.1; [page.md](page.md) 6.1 |
| 135 | «行» (to the manager's amendment of PROPOSED 19 of page.md) | The archived to-dos are listed under the open ones, folded, "已归档 (N)", newest first; an archived to-do can be **restored**: `todo restore`, by the user or the manager with the rights of archive, `archived` → `open`, at the end of the order | [data.md](data.md) §6.1; [permissions.md](permissions.md) W18, R21; [page.md](page.md) 6.1 |
| 136 (2026-12-03) | «a» | The fix for a bare URL in rendered Markdown (the user's report: `https://www.sss.com(123)` became one link) is done with N4's page, not on the present system. From the research: the present CJK boundary rule stays, a library says where a bare URL ends, and the earlier of the two is taken; no URL pattern of our own; plain text that is not Markdown uses the same detector. **Not confirmed**: which library (the manager recommends linkify-it 6.1.0; the researcher, Autolinker 4.1.5) | [page.md](page.md) 2, 21.4; the library: decision 147 |
| 138 (2026-12-04) | «行，用 Tauri 2» | The desktop client's shell is Tauri 2. The page stays one web build, used by the client and by a remote browser. No Electron, no second user interface | [client.md](client.md) 1, 2 |
| 139 (2026-12-04) | «行» | The client's embedded terminal is xterm.js with a pty owned by the client's process: a plain login shell. The user pastes commands there himself; a remote machine is reached by typing `ssh` in it. Built with N4's page, not before | [client.md](client.md) 4 |
| 140 (2026-12-04) | «对 我希望是分开» | The page server and the UI application are separate. The daemon serves the page's files and the API from one origin, as now; the client is a window that loads the page from the daemon and carries only the window, the terminal and system abilities. A remote browser and the client see the same page | [client.md](client.md) 1; section 8 |
| 141 (2026-12-04) | «行» | The page gets its data only through `/api`, never by a shortcut inside the process, so that the page's files, and later the layer that serves its data, can be split out without changing the page. No split now | [page.md](page.md) 17 (P7), 21.1 |
| 142 (2026-12-04) | «这两条也可以» | When the daemon is not running, the client shows "service not running" and can start it. The local shell (the pty) can be called only by the client's own bundled terminal view; the page loaded from the daemon cannot call it | [client.md](client.md) 3, 4 |
| 143 (2026-12-04) | «brew分成2个，这样远程机器不需要客户端» | Two brew packages: the core (daemon, sidecar, command line, the page's files), on every machine; and the desktop client, optional, only where a window is wanted. **Not confirmed in detail** (the manager's reading): the core a formula, the client a cask that depends on it, in workriver's own tap | [client.md](client.md) 5 |
| 146 (2026-12-04) | «第一条 a，类似aws console的cloud console» | The terminal is a panel docked at the bottom of the client's window, as the AWS console's CloudShell: a button opens it, it collapses, its height is dragged, the page is above it. A separate window only if Tauri's several views in one window fail the client's first check. **Not confirmed** (the manager's reading): a maximize; no tabs for several shells in the first version | [client.md](client.md) 2 |
| 147 (2026-12-04) | «a» | Bare links in rendered text are found with the library linkify-it; the rule for CJK text directly after a link stays ours, on top of it. Completes decision 136 | [page.md](page.md) 21.4 |
| 148 (2026-12-04) | «a» | A blocking acceptance of N4: the new page left idle in WebKit (the client's engine) uses at most 1 % of one core; not met is not done. (The present page idles at about 33 % there, 4.7 % in Chrome) | [page.md](page.md) 21.4, 21.7 |
| 149 (2026-12-04) | «a» | A message written to the agent and not confirmed for more than 30 s shows an orange "may be stuck" hint beside it, pointing to stop and close; a hint only, nothing is done by itself. The unconfirmed state and its waiting time are shown always, a fact apart from the hint. 30 s is the manager's estimate, measured and adjusted when the real Codex is there | [page.md](page.md) 5.3, 21.9 |
| 150 (2026-12-04) | «a；另外这种情况应该开gate给我» | A command only the user can run gets no new kind of message: the agent writes it in a code block (every code block on the page has a copy button; the guide tells agents to write full paths), **and the agent opens a gate for the user for it** (the existing gate: under "needs you", holding what depends on it until the user decides). **Not confirmed in detail** (the manager's reading): the gate's text carries the command; the user runs it and then decides the gate; the agents' guide says to open such a gate instead of only naming the user | [page.md](page.md) 8.2, 21.9 |
| 151 (2026-12-04) | «a» | The daemon's memory is measured with and without a page connected and recorded in N4's acceptance report; no threshold for now | [page.md](page.md) 21.4 |
| 152 (2026-12-04) | The user, on signing the client | The first client is not signed with an Apple Developer ID: it comes from workriver's own brew tap, and the system's quarantine is handled at install. The user has a developer account, so the packaging leaves the place for signing and notarization. An agent never asks the user for credentials | [client.md](client.md) 5 |
| 153 (2026-12-04) | The user, on which systems | The first client is for macOS only: the user's decision, not a consequence of decision 143. On Linux the core alone is installed and the page is opened in a browser | [client.md](client.md) 2 |
| 137 (2026-12-03) | «sidecar接受停止 不应该是先扣下来 agent回复收到，sidercar执行停止吗»; «主服务扣住也一样，就是sidecar没收到回复的时候说我现在不接受吧？»; of a harness that never answers: «卡死了是别的问题？ 能检测到卡死吧，长时间没动静之类的» | **A stop is handed only when it can be carried out.** The sidecar's `take` states a turn that can be stopped only once the harness has named its turn (for Codex: the turn id is known, so the interrupt can be written). Given earlier, while a prompt is written and not yet answered, the stop waits in the daemon's database ("not delivered", waiting); the harness's answer changes the situation, the sidecar takes again and the stop is carried out. This replaces the merged behaviour (the stop read at once, nothing written, the turn ended, the stop "not delivered: that turn has ended") and the designer's reading of the same day (the stop "took effect"): in that window the harness most likely runs the prompt, so neither was true. Consequences: a stop settles no unconfirmed prompt, so decision 87's list loses "the user's stop"; if the harness never answers, the stop keeps waiting and the prompt stays in progress, and the way out is the close. A stuck harness is another matter: the time a prompt has been unconfirmed is known and shown, and nothing is settled by it (decision 87 stands). **Not confirmed, the manager's proposal for the page's build**: past a threshold (30 s unconfirmed, say) the agent's line says it may be stuck, with close beside it; display only | [delivery.md](delivery.md) §2, §7; [sidecar.md](sidecar.md) §3.3, §4.4, §4.5, §5.2, §12.2, §14.1.1, §15; [runtime.md](runtime.md) §12.1; [inputs.md](inputs.md) §4; [page.md](page.md) |
| — | The manager's decision from the base rules, 2026-12-03 (not the user's) | **No fence.** "A close of (agent, generation) arrived and was not withdrawn" is the keeper's own delivery rows: a close of it `waiting`, `handed` or `effect`. The agent row's `closed_by` and `closed_try` go: who closed is that row's sender (the user's first); `closed_generation` and `close_outcome` stay, written when the close is accounted for. A close is not taken back. What the daemon owes deliveries (every delivery that has not ended, `waiting` included, whose object the agent's row shows gone; a close of a dead or closed generation; a role's unclaimed messages, each in its own unit) is read in the pass from the same rows, and a new generation is claimed only when they show nothing of the old one unsettled. Nothing is remembered at a close's arrival: `project.manager_closed_try` and X24 go, and X12 reads the user's close of a manager from P's rows. A sidecar's position is one per stream it writes | [data.md](data.md) §6.2, §6.3; [permissions.md](permissions.md) X12; [inputs.md](inputs.md) §2.4; [runtime.md](runtime.md) §12.1, §12.4, §12.6; [delivery.md](delivery.md) rows 6, 8, 18, §9 |
| — | The manager's decisions in the fix rounds of the agents' daemon, 2026-12-03 (not the user's) | **A dead generation's file holds the next start.** The death is recorded with "its file is owed a read to its end" (`agent_unread`), on every path that learns of it, and no new generation of the agent is claimed until that read is done (or the file is found unreadable). **The report three bindings in a row ended on is passed over**, as read past with its fault logged (the binding's normal end breaks the count). **A position is in a file identity**: (generation, the file's identity, sequence number) per stream, so a copy put back or a file made again is read from its own start. **The wait of an unread dead file stays** (the manager's decision of 2026-12-03, told to the user): when an entry of the file waits for a stream (the sender's row is not in this copy yet), the read waits. It is short in practice: a team is on one machine, and the sender's row comes from the same machine as its message. A stream known lost for good is the emergency takeover's (N6), which will say how such a file is settled | [delivery.md](delivery.md) §5.2; [sidecar.md](sidecar.md) §3.5, §8.2; [runtime.md](runtime.md) §12.4; [data.md](data.md) §6.3 |
| — | The designer's readings from the base rules for slice N2.2, 2026-12-03 (not the user's) | ~~A stop carried out on a running turn with nothing to interrupt took effect~~: **withdrawn, wrong, replaced by decision 137.** The reading made the attempt and then called its having written nothing an effect; in that window the harness most likely runs the prompt. **Whatever answers "not known" for an agent owes the next look**: the runtime sends it, and the consumer keeps no timer for an agent the machine does not show dead. **A sweep that was started always reports its end, a failure included**; the consumer keeps no deadline for one. Left to the user: what the daemon's process does when its consumer's thread has ended | [sidecar.md](sidecar.md) 4.5, 2.6, 12.1, 12.2 |

**Decided by the user on 2026-12-06**, on what is sent to an agent and on the seam to a
harness. Where a row above says otherwise, these hold.

| The user | What it decides | Where |
|---|---|---|
| «为什么要去证实不证实？ 结束 把状态传过 画面上的agent页面能看到 teamlead也能看到交付物 不是吗？»; «去掉» | workriver does not verify what the harness did with an answer. An answer written is shown as answered; what follows is in the agent's output. The exact Codex version gate goes | [sidecar.md](sidecar.md) §5.5, §14.1.3 |
| «现在的两步保留 条件改成or»; «按照之前的or原则» | A message is delivered at the harness's echo or at the model's first output after it, whichever comes first: one state, for every harness, with no separate rule for one that has no echo. Replaces decision 107's two steps in sequence | [delivery.md](delivery.md) §5 |
| «可以» | A stop is done when the interrupt has been written to the harness or the turn has ended, whichever comes first. Nothing is concluded about why the turn ended. Replaces decisions 120 and 121 | [delivery.md](delivery.md) §5 |
| «可以» | An answer or a stop that its sidecar reports as not attempted ends `moot` at once with its reason; only a message goes back to waiting | [delivery.md](delivery.md) row 14a |
| «可以» | Only a waiting message can be taken back; an answer, a stop and a close cannot once sent. Decision 111's "by the mechanism" goes | [delivery.md](delivery.md) §4.2 |
| «这一版做成只支持auto» | This version supports the `auto` approval mode only: every agent is started and resumed under it, the mode is no choice of the user's and is never changed at a resume | [sidecar.md](sidecar.md) §5.1 |
| «我的意思是workriver启动的时候查一下本机的设置 然后通知user»; «workriver可以只读。 禁止sidecar发送给harness» | Whether Codex's question feature is on is read once, read-only, from Codex's configuration on the machine when workriver starts there, and the user is told when it is off. Nothing read from that file is sent by a sidecar to a harness | [sidecar.md](sidecar.md) §14.1.3 |
| «去掉» | `CODEX_THREAD_ID` as a second marker goes: leftover processes are found by workriver's own marker only. Replaces decision 96 | [sidecar.md](sidecar.md) §6.2 |
| «去掉，8b 8c可以» | "Read, not answered" is not tracked: an agent's post always names where it goes. The try counters reduce to "closed by the user" and as few counters as hold | [chat.md](chat.md) §3.2; [data.md](data.md) |
| «这个做»; «不需要» | Evidence records the commit at the time of delivery and shows it; no judgement of "stale", and no label "self-reported" | [page.md](page.md) |
| «本来acp就是正式的路径， codex和claude code不官方支持才做的单独适配啊»; «现在workriver用到的接口 都必须acp能实现»; «我说的是必须能通过acp实现 包括 使用acp的扩展» | ACP is the general path to a harness; Codex and Claude Code have adapters of their own because they do not support it officially. Everything workriver uses of a harness must be reachable through ACP, its extension points included | [sidecar.md](sidecar.md) §10.2 |

## 4. Architecture

```mermaid
flowchart TB
  human((User)) --> page[Browser page]

  subgraph hubm[Page machine H]
    direction TB
    page -- "HTTP + change stream" --> entryH
    subgraph nodeH[Daemon]
      direction TB
      entryH[Entry: token → principal → permission] --> modsH[projects / work / merges / inputs / chat / agents]
      modsH --> storeH[(Store: one write connection,<br/>a session per transaction;<br/>tables + packets of P and M_H)]
      storeH -. "change notices → reactions;<br/>for agents: one queue, one consumer" .-> modsH
      syncH[sync: pull, push, forward]
      storeH -.-> syncH
    end
    modsH -- "starts" --> scM[Sidecar] -- "pipe" --> mgr[Manager, one per project]
    scM == "WebSocket: take and notices in; owed, more, ask out" ==> entryH
    mgr -. "workriver commands" .-> entryH
  end

  subgraph bm[Machine B]
    direction TB
    subgraph nodeB[Daemon]
      direction TB
      entryB[Entry] --> modsB[work / inputs / chat / agents]
      modsB --> storeB[(Store: tables + packets of M_B)]
      storeB -. "change notices" .-> modsB
      syncB[sync: answers]
    end
    modsB -- "starts" --> scB1[Sidecar] -- "pipe" --> tlB[Teamlead]
    modsB -- "starts" --> scB2[Sidecar] -- "pipe" --> wB[Worker]
    scB1 == "WebSocket" ==> entryB
    scB2 == "WebSocket" ==> entryB
    tlB -. "workriver commands" .-> entryB
    wB -. "workriver commands" .-> entryB
    outB[(Output file per agent)]
    scB1 --> outB
  end

  subgraph cm[Machine C]
    nodeC[Daemon, sidecars, agents: as B]
  end

  syncH <== "one open connection (an ssh child):<br/>B says changed; H pulls M_B, pushes P and the others' streams" ==> syncB
  syncH <== "the same" ==> nodeC
  nodeH -- "other channels, on demand: attachments, output, diffs" --> nodeB
  tlB -- "git push" --> remote[(git remote)]
  tlB -- "git fetch, merge when the manager or the user says so" --> remote
```

| Line | Means |
|---|---|
| Thin, solid | A request, a command, a start; sidecar to agent is the child's pipe |
| Thick | A connection that stays open |
| Dotted | An agent's `workriver` command, to its own machine only; the store's change notices |
| Between B and C | Nothing. Their data goes through the page machine |
| "Browser page" | A browser, or the desktop client's window: the same files and the same `/api` from the daemon's one origin (decisions 140, 141). The client adds nothing to this picture but a window |

## 5. State machines

### 5.1 Intent (project stream)

```mermaid
stateDiagram-v2
  [*] --> draft: the user or the manager starts a to-do, or makes it directly
  draft --> delegated: delegated to a machine
  draft --> abandoned
  delegated --> done: intent done
  delegated --> abandoned: abandoned, or superseded
  done --> [*]
  abandoned --> [*]
```

- **What has not started is a to-do; what has started is an intent** (decision 129). A
  project's to-dos are its roadmap: an ordered list, each a title, a few sentences and a
  size. The user and the manager add, edit, order and archive them. **`todo start`** is one
  transaction on the page machine: an intent `draft` with the to-do's title, its text as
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
- Superseding is one transaction on the page machine: the old intent `abandoned`, the new
  one made with a new id and `supersedes` naming the old id. The new intent keeps the old
  display number. Its task numbers start at 1. A split gets its own display number.
- **`intent done`** — the manager or the user, on the page machine. Refused unless all hold,
  as synced here: the team row written by the machine the intent is delegated to is `finished`; its
  `handoff_message_id` names a message that is here, in this intent's channel, with its
  order row; every agent of the intent is `closed`; no approval of them is `pending`; and
  this copy of that machine's stream is based on the present schema. A draft cannot be done,
  only abandoned. Abandoning needs nothing.
- An intent's end state wins on the page whatever its team's row says.

### 5.2 Team (machine stream)

```mermaid
stateDiagram-v2
  [*] --> starting: the delegation arrives
  starting --> working: the teamlead is ready
  starting --> failed: it could not start; the reason is kept
  failed --> starting: start again
  working --> finished: team finish
  starting --> stopped: the intent is abandoned
  working --> stopped: the intent is abandoned
  failed --> stopped: the intent is abandoned
  finished --> [*]
  stopped --> [*]
```

**`workriver team finish --handoff-file F`** — the teamlead only, one transaction in its
machine's stream. Refused unless all hold:

1. Every task of the intent is `delivered`, `dropped` or `answered`. A gate `waiting` or
   `todo` refuses it.
2. Every line is `closed` or `dropped`.
3. No approval of the team's agents is `pending`.
4. Every worker of the intent is `closed`.
5. Every merge request of the intent has a result or is withdrawn. (The team merges, so a
   team that ended with a request still open could never merge it.)
6. The handoff text is not empty.

Then it writes the handoff as a message **in the intent's channel, to the manager**, with its
order row, stores its id in `team.handoff_message_id`, and sets `finished`: one transaction,
one stream. Afterwards the teamlead is closed when its turn ends and nothing waits or is in
progress for it, and nothing starts this
team again.

**`finished` is an end state because everything that adds work is fenced.** `agent start`,
`task add`, `task assign`, `task start`, `line add`, `line reopen`, `merge request` each
check `team.state = working` in their own transaction
([permissions.md](permissions.md) section 5). A launch writes the agent's row before it
spawns, so a launch under way counts as a live worker and refuses the finish; a finish that
committed first refuses the launch. `agent resume` is fenced the same way.
For a later second backend, T14 and `team finish` share a `Needs:` the team's row read
by either unit cannot change before it commits ([runtime.md](runtime.md) section 12.1).

**What still goes through after `finished` or `stopped`**, and nothing else:

- a sidecar's notices that settle what was open (a turn's end, a request settled, an agent
  closed);
- **a request opened by a turn that was already running when the team ended**: it is shown
  and answered as any other, and blocks `intent done` until it settles; the teamlead is
  closed only when it is idle with no request pending and no delivery waiting or in
  progress for it;
- a close and its delivery, a sweep and its receipt;
- **what carries no team state in the inventory, because it adds no work, no agent and no
  turn of its own making**: a stop of a turn, by the user or the teamlead (W28, T15); a post
  in the intent's channel or a thread of it (T18); adding a note or evidence to a task
  (T10); deciding a finding (T11); withdrawing a merge request (T13);
- for a `stopped` team: closing its agents.

A notice of a new request after the generation's close is accounted for is dropped.

`stopped` needs no condition and no handoff. Inputs that clean up (close, sweep) are still
taken for a stopped or finished team.

**Starting, starting again, stopping: what must happen is read from rows, never kept in a
return value** ([code.md](code.md) section 2, rule 6). A daemon that dies between a commit
and the effect it calls for finds the effect again at its next start, and so does a reaction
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
  again each time: at the daemon's start, and whenever the reaction runs. A run that finds
  the team already `stopped` writes nothing and names only the agents still not closed.
- **`intent start-again` is refused for a team that is `finished` or `stopped`**, as synced
  on the page machine: nothing starts such a team. A request that crosses a finish or a stop
  on its way is recorded and starts nothing; the page shows the team's end state. For a
  teamlead the user closed it is the user's alone, whatever the team's state (a `failed`
  team included). The user's request is its own fact, `intent.human_try`, which a later
  request by the manager does not replace: X1 starts such a teamlead only when `human_try`
  is above `team.tried`, which the close's arrival took up to the requests made before
  it, whoever raised `start_try` last. A
  request that may not start the team is taken up all the same: `tried` reaches it and
  nothing is claimed, so the team leaves the start list until a newer request.
- **"Closed by the user" is the fence**: a close that arrived for the teamlead's present
  generation, from the moment it arrives, whatever the row's state says meanwhile.
  **While that close is still being carried out, or the teamlead is `lost`, X1 neither
  claims nor takes `tried` up**: the request waits, and starts the teamlead once the close
  is accounted for. A new generation is never claimed beside one that may still run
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
| Version differs / Sync stopped | The connection to the team's machine failed the version check / a stream stopped |
| Offline | The connection to the team's machine is down; with the time of the last sync |
| Close in progress | A close arrived for the teamlead's present generation and is not yet accounted for, even if the row already says `closed` |
| Start failed | `team.failed`, with the reason and "start again" |
| Waiting to start | Delegated; no `team` row yet, or `starting` |
| **Needs you** | Three kinds: a gate `waiting`, an approval `pending`, an unread message that @s the user. (Something the user sent that did not get through is told by a system message that @s the user, so it is the third kind and no kind of its own: decision 125, [delivery.md](delivery.md) section 10) |
| Teamlead closed | The teamlead is `closed` while the team is `working`: by whom, and "start again" (the user's alone when the user closed it). Its workers go on |
| Stuck | The teamlead is `stopped` or `lost` while the team is `working`; with the reason when its last start failed (`team.fail_reason`), and "start again" only for `stopped` |
| Waiting for quota | The teamlead is `waiting_quota` |
| Finished, with the manager | `team.finished`, the intent still `delegated` |
| Under way | `team.working` |

"Offline" comes before "needs you": while offline an answer cannot arrive.

In N4 an abandoned intent's row also shows "closing N agents", counting the team's agents
still to close. The count is shown while it is above zero.

### 5.3 Line

`open` → `closed` or `dropped`; `closed` → `open` by `line reopen` (a returned merge).
**`line close --handoff-file F`** writes the handoff into the intent channel to the manager
and stores its id. A merge is not a state of the line.

**A line's branch is checked when it is written** (`line add`, and a `line edit` that
changes it; decision 131, the rule of the present version). A line that names a repository
names its branch, and that branch

- is not its base (`branch` is `base`, or `base` is `origin/` and `branch`): everyone's
  commits on the base would count as the line's. Refused with "a line's branch must not be
  its base (`<base>`): make the line's own branch from it (`git switch -c feat/<name>
  <base>`) and give that";
- is `feat/`, `fix/`, `chore/` or `spike/` and a name. Refused with "a line's branch starts
  with `feat/`, `fix/`, `chore/` or `spike/` and a name (`feat/<name>` for new work,
  `fix/<name>` for a fix, `chore/<name>` for the rest, `spike/<name>` for an experiment
  that is never merged); `<branch>` does not".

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
  findings (possibly none) and the commit it reviewed.
- A gate: `todo` → `waiting` (every task it comes after is delivered) → `answered` (the
  user's answer); the teamlead may drop it at any time. When a task it waits on was dropped,
  the workflow marks the gate "its predecessor was dropped"; the teamlead deals with it.
  **A gate is made to wait only while its intent is delegated to this machine and its team
  is `working`**, checked in the transaction that makes it wait: a gate of an intent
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

`open` → `accepted` (it may lead to a fix task) / `rejected` / `deferred`. Only the teamlead
decides. When unsure it @s the user in the task's thread and decides from the answer; when
it must block, it makes a gate.

### 5.6 Merge

```mermaid
stateDiagram-v2
  [*] --> requested: the teamlead, for one exact pushed commit of a closed line
  requested --> withdrawn: the teamlead
  requested --> queued: the manager gives it a place in the order
  queued --> turn: the manager says it is its turn
  queued --> returned: the manager sends it back, with what to take in first
  turn --> returned: the same
  turn --> merged: the team merged that commit, pushed, and recorded the result
  turn --> failed: the team could not, and recorded why
  returned --> turn: the manager gives the turn again
  merged --> [*]
  failed --> [*]
  returned --> [*]: or the team withdraws and makes a new request
  withdrawn --> [*]
```

**In this version the order and the turn are built and not offered** (decision 74). The
user never asked for a queue; the user's picture is a teamlead that says in the channel it
is ready, and a manager that sees the whole across intents and answers "wait" or "merge
now". So `merge queue`, `merge turn` and `merge return` are not in the command line, its
help or the built-in guides: no agent is told they exist. Their rows, rules and
authorization stay as written below and in [permissions.md](permissions.md) (W19–W21), and
are reached through the local API only. `merge request`, `merge withdraw`, `merge done` and
`merge failed` are the commands of this version: the request tells the manager, the manager
answers in the intent's channel, the team merges and records the result. **The page shows
the requests and their results; it shows neither the queue's order nor whether a merge had
a turn.** What follows describes what is built.

**The manager coordinates; the team merges.** The manager sees the merge requests of all its
project's intents **and all its repositories** as one queue and decides the order: intents
1 and 2 are both ready and may conflict, so intent 1 goes first and intent 2 waits and takes
the result into its line; or three repositories' CI/CD share one development environment,
so the manager orders the merges across all three and waits for the one before to finish
its CI/CD before giving the next turn. The order can matter across repositories, which is
why the queue is the project's and not a repository's. It never
fetches, merges or pushes, and it reads no code. The teamlead (or a worker it gives the
job) merges its line into the trunk on its own machine, pushes to the remote, and the
teamlead records what happened.

| What | Row | Stream | Written by |
|---|---|---|---|
| The request, for one candidate commit; its withdrawal | `merge_request` | The team's machine | The teamlead |
| Its place in the order, "your turn", "sent back" | `merge` | P | The manager (or the user) |
| The result: the resulting commit and how, or that it failed and why | `merge_result` | The team's machine | The teamlead |

The page reads the state above from the three rows. None copies another's state.
`with_turn` records what the team saw when it wrote the result.
**A result may also come without a turn**, from `requested`, `queued` or `returned`: it is
recorded all the same. **A result always shows over the `merge` row's state**: a turn or a
sending back that crossed a result changes nothing.

- **Whether a result had the turn is the team's observation, written with the result**:
  `merge_result.with_turn` says whether the `merge` row, as it was on the team's machine in
  the transaction that wrote the result, said `turn`. It is written once, in the team's
  stream, and nothing changes it. "Merged without a turn" is read from that column and never
  worked out from the `merge` row, which may change afterwards: a turn the manager gave
  before the result reached it, and that the team never saw, does not turn the record into
  "merged with the turn".
- **The order of the queue is the manager's, and it is stored**: `merge queue` gives the
  request the next number of the project stream (`merge.queue_no`, one above the highest
  there, taken in that transaction on the page machine). The project's queue is read in that
  order across intents and repositories, with ties broken by request id. A request sent
  back keeps its number. Requests the manager has not queued
  have no place: they are shown after the queue, as "not in the order yet", by their
  intent's rank and then as their team made them, which is by request id (a fixed
  tie-break, not an order that matters). Every list here is read in pages under one rule
  ([code.md](code.md) section 4.6).

- **`merge request`** is refused unless the line is `closed` (so it has a handoff), **names a
  repository** (a line that produces no code has nothing to merge), **is not a spike**
  (section 5.3; refused with "a spike is never merged: close the line with what was
  learned; work that is to be merged goes on a line whose branch is `feat/`, `fix/` or
  `chore/`"), and the team is working. Nothing else is required.
- **A merge request names an exact candidate commit** (`head_sha`). `merge.request_sha` is
  the candidate the manager saw; `merge_result.request_sha` is the one the team merged or
  tried; `merged_sha` and `how` are what resulted. A line that moved (after taking the new
  trunk in) is a new request.
- **Every step is one message with its one recipient**, written in the same transaction as
  its row: a request, and a result, to the manager; a turn, and a sending back, to the
  teamlead. All in the intent's channel.
- **On a conflict between intents** the manager sends the later request back, saying what
  to take in first; that team rebases or merges the new trunk into its line and makes a new
  request.
- **Two teams pushing to the trunk at once**: git refuses the later push. workriver has no
  mechanism for it; that team records `failed`, or takes the trunk in and tries again while
  it still has the turn.
- A withdrawal and a result are both the team's, so they cannot cross: a request with a
  result cannot be withdrawn. A turn given to a request that was withdrawn meanwhile is
  shown as that and changes nothing.
- `merge done` and `merge failed` are keyed by the request: run again after a crash, they
  record once. workriver does not look into git; it records what the teamlead reports.
- **Not enforced, as before; these are the project's rules**: whether only one request has
  the turn at a time; whether the user is asked before a turn is given; whether the team
  waits for CI before or after; whether a team merges without a turn (**a `merge done` without a turn is recorded
  as such**). The product records the queue, who has the turn,
  and each result; in this version it shows the requests and the results only.
- **The product refuses no merge request for lack of review.** The request shows, as they
  are: the review tasks **of this line** whose `reviewed_sha` is this commit; findings of
  this line by state (`open`, and `accepted` with no delivered task whose `cause` is that
  finding, count as unhandled: a fix that was dropped and replaced is handled by the
  replacement); what the implementation and each review were started with and what the
  harness reported it ran ("not reported" where it said nothing). **When the request's line
  is not in this copy, that entry shows "reviews not available"**, never "no review" and no
  zero counts: what is not here is not known to be absent. The rest of the entry and of the
  queue is shown.
- **Every request and result carries its repository**, taken from its line. The page shows
  the project's requests with the repository of each entry (in this version without an
  order of the queue), and an intent's merge requests together.
- **A change that spans repositories is not merged atomically.** The product does not solve
  that: it is several requests, each for one commit in one repository, each with its own
  turn and result; one can be merged while another fails. The manager coordinates.
- `intent done` does not look at merges: by then the team has finished, and a team cannot
  finish with a request still open (5.2).

## 6. Permissions

The inventory is [permissions.md](permissions.md): every command and route, every read,
every sidecar notice, every peer call and every reaction is one row with its action, its
canonical target, who may, the scope and the state it needs. Every row is a test case.

Its rules, in short: default deny for everyone, the user and the services included; the
token gives a principal at the entry; the target is resolved and authorized inside the
operation's own transaction; an id carries no right; containing gives no right; a blind
worker's scope is one thread, for every way of reading.

## 7. Flows

### 7.1 A request, to a merge

```mermaid
sequenceDiagram
  actor U as User
  participant M as Manager (page machine H)
  participant H as H's database
  participant B as B's database
  participant T as Teamlead (machine B)
  participant W as Worker (machine B)
  U->>H: says what is wanted, in the project channel
  H->>M: a delivery, handed when the manager's sidecar takes
  M->>H: makes the intent, delegates it to machine B (the note carries the project's rules)
  H-->>B: P is pushed
  B->>T: reaction: the team row, the teamlead starts with its guide, which tells it to run brief
  T->>B: lines, tasks, agent start, @worker in the task's thread
  W->>B: @teamlead with a question, task deliver --note
  T->>B: a review task, findings, decisions, a fix
  T->>B: a gate
  B-->>H: M(B) is pulled, the intent shows "needs you"
  U->>H: answers the gate (an input)
  H-->>B: pushed
  B->>T: taken up and applied in one transaction, the receipt, @teamlead in the thread
  T->>T: git push
  T->>B: line close --handoff-file, merge request (branch, commit)
  B-->>H: pulled
  M->>H: in the intent channel, @teamlead: merge now (or: wait)
  H-->>B: pushed
  T->>T: git fetch, merges that commit into the trunk, pushes
  T->>B: merge done (the resulting commit, @manager in the intent channel)
  B-->>H: pulled
  T->>B: team finish --handoff-file (in the intent channel, to the manager)
  B-->>H: pulled
  M->>H: intent done, tells the user in the project channel
```

A push that is held back (a hook of the project) is an
ordinary approval.

### 7.2 Other flows

- **Offline and back**: [inputs.md](inputs.md) sections 4.3 and 4.4.
- **Supersede**: one transaction abandons X and makes Y with a new id and X's display number.
  The sidebar has one entry for that number: Y, with X inside it as an abandoned earlier
  attempt. Y's tasks start from 1. Its brief has what had synced of X;
  when X's machine returns, project-level state is settled first, so X's team stops before
  any of its waiting inputs arrives, and those are then "not delivered: the intent is
  abandoned".
- **Split**: the new intent gets a new display number and names its source in `split_from`. That the old
  team should let go of the part before the new team starts is how the mechanism is used, written in the
  manager's guide as a consequence of the commands, not checked.
- **Stuck**: a worker stopped or idle → the idle reminders and the teamlead; a teamlead
  that died → recovered by workriver; one the user closed → stays closed until the user
  starts it again, its workers going on meanwhile; quota → shown, nothing done; a machine
  offline → shown, the user decides to wait or supersede.
- **Changing the page machine, upgrade**: [sync.md](sync.md) sections 5 and 6.

## 8. The page (direction, N4)

[page.md](page.md) has N4's detail; this section is its summary.

- **Three columns** (the user's decision 101 of 2026-12-02, with its correction): left,
  projects and the intents that have started (the one place the intents are listed);
  middle, the work (an intent's flow, one DAG drawn top to bottom with each node's line
  shown by its branch, never by a colour (a line is seen by picking it in the key), its code, its agents; a project's merges, to-dos and manager; the machines);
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
  approval, merge; every input with its state in the five words of [inputs.md](inputs.md)
  section 1.2 and "taken back" ([delivery.md](delivery.md)), no resend; long messages as
  summaries. The input box picks at most one recipient and starts empty.
- **A task**: its detail and its thread; code diff and attachments load when opened. A
  blind review names the worker made for it.
- **A blind worker** is marked as one wherever agents are listed and on its own view, with
  the review it was made for; after its delivery: "delivered; kept for questions until its
  teamlead closes it". A message that @s it outside its thread shows "not visible to it: it
  sees only its review's thread".
- **Merges**: the requests and their results. No order of a queue and no mark of a turn in
  this version (section 5.6).
- **An agent**: its live output, its state, what it really runs, "stop turn" (no question
  asked) and "close" (asked once). Close is not disabled while the agent is starting: the
  close waits ([inputs.md](inputs.md) §2.4).
- **Machine page**: machines and their versions (one that differs from the page machine's is
  marked and not synced); connection and sync state; per harness
  the executable, its version, the last version that passed the behaviour test, "not tested"
  or the failure; quota as last seen; load; "detect again"; leftover processes, and for each one ended its outcome in three kinds (ended, still alive, could not be checked); output files' sizes with a warning
  above about 10 GB; the page machine number and which machine holds it.
- Every object's id can be copied.
- **A bare URL** in a message ends where the present CJK boundary rule or a library says,
  whichever is earlier (decision 136).
- **The page gets its data only through `/api`** (decision 141), from the origin that
  serves its files; it has no mock inside it and does not know whether a browser or the
  client shows it.
- **The desktop client** (decisions 138 to 143; [client.md](client.md)): a Tauri 2 window
  that loads the page from the daemon. When the daemon is not running it says so and can
  start it. It has a terminal of its own, a plain login shell in a pty the client owns,
  which only the client's bundled terminal view can reach: the page cannot. Two packages:
  the core on every machine, the client where a window is wanted.
- **A browser on another computer** reaches the page through an ssh forward of the
  daemon's port and signs in by a one-time code; the daemon listens on this machine only.
  **The page's session is a token its origin holds and sends in a header, never a
  cookie**: a cookie is a host's, and other programs listen on that host
  ([page.md](page.md) 21.2 rule 2).
- **The client's first version** is for macOS, unsigned, from workriver's own brew tap
  (decisions 152, 153).

## 9. Segments

Each has its own branch and its own review, and runs on its own at its end. Reviews use
[code.md](code.md) section 5. Performance items are placed by [perf.md](perf.md) section 6.

### 9.1 N1 — the store, the domains, chat, inputs, permissions, the command line. FIXED

One machine. No agent runtime, no sync, no page. What stands in for them:

- **Agents are scripts** with real tokens issued through the real entry.
- **The runtime is a stand-in that plays the sidecar**, behind the interface of
  [runtime.md](runtime.md) section 12.8: frames are published to it and it gives notices
  back; nothing is called and waited for. **It holds no queue**: it sends `take` with its
  situation, writes what it is given at once, keeps the three states of an action id as a
  sidecar must, reports the echo and the first output, and
  **counts every write to its harness**. It can drop the connection with an outcome still
  undelivered after the effect; die before the mark, after the mark, after the write or
  after the outcome; reconnect while awaiting confirmation; lose its harness; stay silent
  before `hello` (the row stays `starting` in N1); or exit before reporting the harness up. Liveness has three answers; a harness that is busy makes its `take` say not free, and no message is handed.
  It is compiled for tests only: `node` has no default runtime
  ([code.md](code.md) section 4.3). The test is the daemon's one queue: it chooses the next
  event to go in (a connection's next notice, a commit's `Changed`, a deadline, a child's
  exit) and has the one consumer handle it. They check every delivery's state against a model of [delivery.md](delivery.md)'s table after each step, arrival in `ord` whatever any agent's state, handing by the two numbers, no new claim
  or consumed start while a close is not accounted for or the row is `lost`, and the manager's start try
  across a user's close, a failed launch and a daemon restart (runtime 12.8).
  Directed tests use the real thread and queue: send two first events for one agent at
  once and count one spawn; check the store's watch coalesces commits while queued and
  a commit during a pass wakes a second pass; fill one connection's share while another
  enqueues; let a timer deliver its deadline. Inject a panic in a unit and in `publish`
  separately: each time the loop starts again and the store can still write. N1 covers
  one daemon and crash followed by restart, of the daemon and of a stand-in. N2 takes the data directory's file
  lock to exclude a second daemon on that directory.
- **Merges are recorded only**: the script playing the teamlead calls `merge done` with a
  commit id it made up. workriver runs no git in any segment; a real team merging for real
  is N5's.
- **A second and third machine are data directories**, joined by a test helper that calls
  the store's build and apply functions and the gate; the connection is N5's.

Each item says how it is entered: **[store]** the store's own functions; **[api]** the real
binary through the command line or the local API; **[helper]** the two-directory helper.
Each asserts rows **and effects counted on the stand-in**, and, where the page is concerned,
what the page's read call returns.

**The storage boundary** ([code.md](code.md) section 4.5) is N1's from the first module and
is checked by the build and the review (checklist rows 9 and 16), not by a numbered case:
every owner's logic compiles against its port alone with one backend parameter; the store
crate exports the SQLite backend; each port method that leans on the backend has its
`Needs:` line; the store's own crate doc no longer says the layers above use `rusqlite`.

**Store** [store]

1. Sessions: two transactions in a row give two packets with one transaction's changes
   each; after a rollback the next packet is clean; the first local write after an apply
   holds only its own changes; a transaction with no net change makes no packet.
2. Opening: a database with a registered table missing, narrower, reordered, with a nullable
   key column, a foreign key, a trigger, a unique index that is neither `id` nor contains
   `owner`, or a key whose `owner` is not compared as exact text, is not opened. The
   `counter` row is keyed by its name and `owner`.
3. The check: a missing or narrower real table is **refused, not skipped**; a changeset with
   a `DELETE`, a changed `owner` or key, a row of another owner is refused whole; a composite
   key passes (the key flag is a place, not 1); an update's owner is read from the table.
4. An increment: a repeat with its packet retained is skipped; one below the retained floor
   is passed over and changes nothing; a gap is refused; the same `seq` with another `id`
   stops; a stale old value conflicts and aborts with the progress unmoved.
5. A whole content: validated before anything is deleted; updates in it refuse it; an empty
   one empties the copy; a conflict rolls everything back and leaves the other owners' rows;
   one below the receiver's progress is refused; one's own stream is refused; increments
   continue from the watermark; built while another connection writes, its rows and its
   watermark agree.
6. Migration [helper]. **The positive case uses a permitted migration** (each row converted
   from itself alone): with stale copies of another stream and rows the writer wrote while
   away, every stream is sent whole once from its writer through the page machine, and the
   copies are equal. Asserted on the way: an increment to a copy not yet based is refused;
   such a copy is not forwarded; `intent done`, accepting an input and starting a team from
   a delegation each wait on it; a team's own work on its own stream goes on; a whole content
   at the receiver's `seq` with another `id` is still refused. **A negative control, labelled
   as such**: a forbidden migration that derives a value from another stream leaves copies
   that are equal and stale.

**Writer matrix** [api]

7. One case per row of [data.md](data.md) section 2, asserting the packet's stream. Among
   them: the manager posting in the channel of an intent that runs on the page machine (P)
   and its order row (that machine's stream, a second transaction); a delivery to the
   manager (P); a delivery to a teamlead on the page machine (that machine's stream); the
   user as recipient (no delivery); two machines each writing a delivery row for the same
   thing: both streams apply, only the named side's is read.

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
   cannot be used here, and `.local/` at the project's level.
9. Mechanism refusals: a delivery without a note; a line's close and a team's finish without
   a handoff; a merge request on an open line; `team finish` with a waiting gate, an open
   task, a pending approval (the card of a denial under `auto` is one for at most its 1
   minute, decision 100), a live worker, a launch under way, a merge request with no
   result and not withdrawn; no command accepts an
   existing message's id as a handoff.
10. The fence: after `team finish`, `agent start`, `task add`, `task assign`, `task start`,
    `line add`, `line reopen`, `merge request` are each refused; a finish and a launch in
    both commit orders: exactly one wins; a late approval notice after finish settles and
    starts nothing; a finished team's dead teamlead is not recovered.
    Kill the daemon after `team.stopped` commits and before the closes. On restart it finds
    every agent still to close. After one closes, running X2 again names only the rest.
    Take up a start request, then another while the first launch is `starting`. `team.tried`
    reaches the second request and the stand-in counts one spawn for one generation.
    Let a teamlead's launch succeed after the team has stopped. The team stays `stopped`.
    Try to assign a blind review with the plain `task assign`, to the teamlead and then to
    a worker; then have the teamlead start the unassigned review. All are refused and the
    task stays `todo` and unassigned.
    Find a gate ready to wait, then abandon its intent before X17 writes. The gate stays
    `todo` and no message asks the user to answer it.
11. `intent done`: refused before the team is finished; before the handoff's message and
    order row are here; while an agent is not closed; while an approval is pending (the
    card of a denial: for at most its 1 minute, decision 100).
12. Merging. Who writes what: the request and the result are in the team's machine's
    stream, the order and the turn in P (asserted on the packets). **`merge queue`, `merge
    turn` and `merge return` are entered through the local API in every case here: the
    command line does not have them. Asserted: the binary's command tree, its help and every
    built-in guide contain none of the three names; the routes answer and authorize as
    W19–W21 say; a brief names no order and no turn.** The path of this version: request
    (the manager is prompted) → the manager's post in the intent channel to the teamlead →
    `merge done` (the manager is prompted) → the page's read shows merged with both commits.
    The built path: request →
    queue → turn (the teamlead is prompted) → `merge done` by the teamlead (the manager is
    prompted) → the page shows merged with both commits. Refused: `merge done`, `merge
    failed`, `merge request` by a manager; `merge queue`, `merge turn`, `merge return` by a
    teamlead; a manager reading a code diff; a withdrawal after a result; a second result.
    **Recorded, not refused**: two requests with the turn at once; a turn given without
    asking the user; a result recorded without a turn, shown as that; a turn given to a
    request withdrawn meanwhile, shown as that. **Across repositories**: the manager's queue lists
    requests of three repositories of one project, each with its repository; it gives the
    turn in an order of its own across them; an intent with requests in two repositories
    shows them together, and one merged while the other failed is shown as exactly that.
    Two intents: the manager gives intent 1 the
    turn, sends intent 2 back with "take the result in first", and intent 2 makes a new
    request for a new commit. `merge done` run twice records once. An intent that
    needs a repository with a local path is delegated to that repository's machine while
    another machine is the page machine, and its team merges there.
    Give a request the turn on the page machine and record `merge done` before that turn
    reaches the team. After both streams arrive, `with_turn` is still false and the read
    shows "merged without a turn". Make requests A then B in different intents of the same
    project. Queue B before A and read the project's queue: B then A.
    Also recorded, not refused: a merge request with no review shows "no review of this commit";
    a review on the implementer's model is accepted and shown; a review of another line with
    the same commit is not counted; the task shows what was asked for and what was reported,
    "not reported" when nothing was.
13. Harnesses: `agent start` with a harness that is not installed is refused **and lists
    what is installed**; with any model it starts, and the stand-in's error for an unknown
    model is returned as it is; the daemon's start writes the machine's harness rows; a
    start that failed for a missing harness updates the row.
13a. A blind review's worker. `task assign --new` on a blind review: one packet holds the
    agent's row (`starting`, `blind_task_id` the task), the task's agent and the "assigned
    to you" message; the stand-in counts one spawn; the message waits and is handed at the
    first `take` that says free. With a harness that is not installed: refused with the list, no row,
    the task unassigned. On a task that is not blind: refused. The worker then: starts and
    delivers its review; reads and posts in its thread only, to the teamlead or nobody;
    **after the delivery every read and post answers as before it**; a message that @s it in
    the intent's channel is `moot`, `not_visible`, before the delivery and after;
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
    - Kill the daemon after T6a commits. Restart and repeat the same command: “name in use”.
      Count one worker row and one spawn in all. A retry with a fresh name also spawns nothing.
    - On every path that writes either column, check both directions. An assigned blind
      review names the worker whose `blind_task_id` is that review. Every worker with
      `blind_task_id` is that task's `agent_id` and no other task's agent.

14. Superseding is one packet: the old intent is abandoned and its successor has a new id
    and the same display number. Its first task is numbered 1. One sidebar entry shows
    both attempts. A split from the present intent gets its own number.

**Chat** [api]

15. The one recipient: a message with two is refused; the user with none goes to the
    channel's owner; an agent with none prompts nobody; a name in the text prompts nobody;
    `@manager` in an intent channel is delivered on the page machine's side with its
    delivery row in P; a named agent is never replaced; the user as recipient counts as unread.
16. Threads: a reply's root is in the same channel and is not itself a reply; a task's thread
    is under its announcing message; an agent's post with no place goes to the place of the
    message that started its turn.
17. **Delivery, the state machine** ([delivery.md](delivery.md) section 4): one test per
    row of the transition table, 1 to 25 without 11, 22 and 23, with 6a, 6b, 6c, 14a, 17a and 18a (28 rows), each from every state the row
    names, and for every other state that the row does not apply. Among them: a `take`
    that says free → one message `handed`, committed before the `ask` (the daemon killed
    between the two: given in the next `owed`, one write); a turn running → the message
    stays `waiting` and nothing is given to the sidecar; the echo, or the model's first
    output after it → `effect`; a turn's end moves no message; a refusal →
    `no_effect`; the harness dying after the write → `unknown`, and a later echo or a later `used` →
    `effect`; **no arrow that is not in the table** (a model of the table is checked after
    every step of the invariants test). A post with no place is refused; a turn the harness started settles nothing; the recipient's scope
    checked at arrival (a blind worker @-ed outside its thread: `moot`, `not_visible`).
18. **The order** ([delivery.md](delivery.md) section 6): inputs of the four kinds written
    interleaved arrive in `ord`, whatever any agent's state. For one agent with a close, a
    stop, an answer and messages of the four levels waiting: handed in the order 100, 200,
    300, 1000, 2000, 3000, 4000, each only when it fits the `take`; equal numbers by
    arrival; a level-1 message that arrives after ten of level 4 is handed before them and
    never before the one in progress; the system's messages (a restart message, a
    reminder, a failure notice) are level 1; the number is the writer's role when written
    and does not follow a later change; a request that names an order number is ignored.
    The query plan of "the next for this agent that fits" is asserted on the partial
    index. A role's message with no holder is `unclaimed`, claimed when a holder is
    there, and back to `unclaimed` with its arrival number when that holder is closed
    while it waits. Publication is unchanged: a recipient elsewhere is served before the
    orderer placed the message; an order row whose message is gone is neither shown nor
    counted.
19. The interface: a message, its order row when the streams agree, and the pointer in the
    caller's row commit or roll back together; `post` writes the order number from the
    scope and takes none from the caller; `addressed` returns what names a side after a
    mark, in the order it came, and from the start after a whole-content replacement; a
    long message comes as a summary; a read or mark-read that names another page machine,
    by number or by machine, is refused. **Nothing calls `resend`**: no route, no
    command, no page.
20. Counts come from the indexes of [perf.md](perf.md) section 3 (query plans asserted),
    and are right at thread boundaries and for zero.

**Inputs** [api], [helper]

21. **Every cell of the case table**, 52 ([inputs.md](inputs.md) section 4): the delivery's
    state and reason (a gate answer's and a sweep's receipt), the page's word, the effects counted, and what the user can do
    next where the cell names it.
22. The gate: after a restart no input arrives and no team is started from an old
    delegation until project state is current; a failed apply of P closes it while the
    connection stays up (with the control: the literal "head at hello" hands a message into
    an abandoned intent); an intent gone after P was replaced stops its team; the team's own
    work, recovering a working team's teamlead, handing what has arrived and settling what
    is in progress do not wait.
23. The action record and a death at any moment: a kill of the daemon at each boundary
    (before arrival, after it, after `handed` and before `ask`, after `ask`, with a report
    in the queue), for each kind: one delivery row, the right state, **one effect**; a
    kill of the sidecar at each step of [sidecar.md](sidecar.md) section 4.2, for each
    kind: never a second effect, the delivery settled from the file by
    [delivery.md](delivery.md) section 5.2 **before the next generation is claimed**; a
    file that cannot be read or is gone: a message and an answer end `unknown`, and the
    agent is started all the same; a dead generation's waiting close is `handed` before
    the sweep starts; the
    control: writing a marked prompt again is a second effect; an unreachable sidecar
    leaves what waits "not delivered" and what was handed "in progress". No hold has a
    time limit: a message handed and never echoed keeps later messages waiting, the
    agent's line says so with the time and the count behind it, and the user's close
    releases it (a stop waits until the harness answers: decision 137).
24. Approvals: one answer in progress per request (the control: without it two are); a
    second answer waits and is `moot`, `already_answered`, when the request ends with the
    first written to it; a request stays pending until its sidecar reports it settled. An
    answer that does not fit is
    refused when written. Each with its own fixture: never marked and the request ended →
    `moot`, `request_ended`; written, its exchange with the harness complete (for a reply: the write done) →
    `effect`, **whatever the turn did between** (workriver does not verify what the
    harness did with an answer: decision 169); marked, no outcome, the generation dead →
    `unknown`; refused by the harness → `no_effect`. A stop is `effect` only when the turn's end names it or it was
    the only stop issued for that turn (two stops for one turn, an end that names
    neither: both `moot`). A `denied` card: a click is an answer delivery; at its 1 minute
    the request ends and a waiting answer is `moot`.
24a. Who learns that it did not get through (decisions 114, 117, 125): a delivery the user
    or an agent sent that ends `no_effect`, `unknown` or `moot` posts one system message
    to its sender, in the unit that writes the end, whatever its kind; for the user it is
    an unread message that @s the user, counted under "needs you" and gone from it when
    read; nothing else puts a failed thing under "needs you"; a notice that fails posts
    nothing; a system message that fails posts nothing; an `unknown` that becomes `effect`
    posts nothing more; nothing is deleted.
25. Exact targets: a stop without a turn, a close without a generation, an empty sweep are
    refused when written; a close for G does not close G+1 (the control: without the
    generation it does); a close that arrived keeps recovery away, also after its input was
    lost. Try a user's and a teamlead's close of a blind worker while its row is
    `starting` (decision 86): both wait as deliveries and set the fence; the close is handed at
    the binding, first in what is owed; the sidecar starts no harness and writes no
    prompt; with a sidecar that never connects the daemon carries the close out when the
    launch fails. A close that arrives while messages wait ends them in its own unit (a
    role's goes back to `unclaimed`), and nothing is handed after it. A start
    request saved before the close does not restart the agent, a newer one by the user does;
    a manager the user closed is not started by a restart of the page service or by a
    switch to another machine; `agent resume` on a finished or stopped team is refused; what
    the user closed the manager cannot start again; a sweep run again after a crash signals only what
    was named and still matches.
26. Take back: the button is on the user's own message while it is unclaimed, waiting or
    not arrived, and nowhere else; "take-back requested" until the row says which it was;
    both sides of the race (`taken_back`; or "came too late: it was already
    handed", with the real state); nothing but a message can be taken back.
27. Resending is not there: no route, no command, no button, no "resent from" mark, no
    word in a guide; the built functions are not reachable from any entry.

**The page machine number** [helper]

28. `workriver serve` on a machine whose newest `hub` row names another: refused while that
    one serves; with that one stopped and reachable, it takes that machine's final P (as
    increments, and whole when the packets are gone) and its own stream at one watermark,
    then takes the role with the next number; unreachable, it is refused without
    `--emergency`. A switch after a killed service keeps every existing row; a role's waiting message
    goes to the new manager; what the old manager had in progress ends `unknown`; a message to the old manager by name is
    never given to the new one.
29. **What is remembered governs.** A machine that remembers a higher page machine than the
    one in its applied P does not serve, **also after a restart, also when taking P whole
    failed**, and writes nothing to P and starts no manager. A machine refuses P from a
    lower number. A packet above the announced number or with a different holder at that
    number rolls back. Earlier packets may precede the announced row. A push that ends
    without the announced pair stops the stream and shows the reason.
    Two machines with the same number stop syncing with each other; **a third that sees
    both refuses P from both**; `--keep` is refused on a machine that saw no dispute and
    settles it on one that did.
30. After an emergency (no lookup, no list): the voided tail is not on the new page machine; a team machine that
    had it takes P whole; a message whose delivery row for the manager was in the tail is handed to the
    new manager again (asserted as the accepted cost: two effects); what a team machine had
    executed stays; a delivery that waited there for a thing that is gone ends `moot`,
    `input_lost`.

**Permissions** [api]

31. **One case per row of [permissions.md](permissions.md)**, sections 3 to 7: allowed, in
    its state; refused for every other principal; refused outside its scope; refused outside
    its state. And its section 8.
32. Tokens: an ended generation's token is refused with the reason; with an agent's token
    set and refused, the command line does not fall back to the user's.

**Brief and performance**

33. `workriver brief` [api] for the three roles holds what [runtime.md](runtime.md)
    section 7 lists; a blind worker's holds only its task and thread.
34. [perf.md](perf.md): the generator, a read-only fixture written through the store's write
    function with the stream of each row as the writer matrix says; the write workload of
    item 20, reported as an observation; section 3's query plans.

### 9.2 The later segments (direction)

Each gets its own detailed design and review before it starts.

| Segment | Builds | Its acceptance will at least cover |
|---|---|---|
| N2 | The sidecar and its protocol, the Codex adapter, close and sweep, recovery, the idle reminders, quota | [sidecar.md](sidecar.md) section 14 has the slices and which of these each makes real. The protocol's language-neutral tests; **per real harness, which branch of the action rule it gives** (an echo that names the action; deduplication by id; whether a restarted sidecar learns how a request or a turn ended; a certain turn for a post); the case table's sidecar cells for real, with kills on disk; connection lost against process dead; a daemon restart that stops no agent and applies no event twice; the close fence against a real spawn; leftovers in three kinds, checked again before a signal |
| N3 | The Claude adapter, the behaviour test, PATH | The same per-harness answers for Claude; what N0 did not test; the classifier's two forms; no MCP configuration in the arguments. **A probe ran ahead of it** (`claude` 2.1.336, an API key; [sidecar.md](sidecar.md) section 10.1): that section has what it measured, what it did not test (a quota's reset, two approvals held at once, a subscription login, a signal in a close) and the questions it leaves for this segment's design. It decides none of them |
| N4 | The local API, the page, the desktop client. **[page.md](page.md) section 21 has the slices** (A0 to A8 the API, with `inputs`, the generator and the routes N1 left; P0 to P7 the page; C1 to C3 the client; Z the acceptance), its four rules (a response authorized part by part; the one path of the user's standing; acceptance on what is merged; a paged read as a snapshot with a position), what is real before the real harnesses, and each slice's named tests | Every user action; the five words, a waiting message's place and wait, an agent's hold, "take back"; threads; first, the 10,000-message channel with `react-virtuoso`; its performance items; the client's terminal reachable by its own view alone |
| N5 | The connection, the exchange, fetching, registering machines | Send and apply a whole content in chunks to bring a new machine up to date. Measure peak memory on both sides as the stream grows. Check that local writes can proceed without a long wait. Refuse an absurd frame length. Verify P across a push whose announced `hub` row arrives last, and one where it never arrives ([sync.md](sync.md) §5.2). Three machines; version mismatch stops sync only; each kind of stop shows what it is; the abnormal disconnects; one connection for notices and data under load; pairing against a wrong target; real git for a merge; its performance items |
| N6 | Offline, supersede, split, changing the page machine, upgrade | The case table's offline, switch and emergency cells for real; `workriver serve` in each situation of [sync.md](sync.md) section 5.1; an old page machine returning; two with the same number; an upgrade with one machine offline across it; the hand-over case below; everything measured once more |

**Later, not designed: a sandbox agent.** The user (2026-12-02): «现在intent里的sandbox
agent也可以用同样的机制，sandbox是切断网络等隔离起来绝对防止信息外发». An agent of an intent that
is cut off from the network and otherwise isolated, so that information absolutely cannot
leave, can later be made the way a blind review's worker is: made for one purpose, with
properties fixed in its row from its creation (door 38). Nothing is designed or built for
it now, and no column is kept for it.

**N6: a role's messages after an emergency takeover.** The two page machines delegated
the same draft to different machines, G and X. In the copy of P that survives, X has the
team. G's still-live former teamlead has, on G, deliveries only G keeps: its own direct
messages go on there. A message written for the role `teamlead` names X's side and gets
its row on X only; G never claims it. An earlier machine-stream `@teamlead` message that
names G stays `unclaimed` or waiting on G and can remain visible as “not delivered”.
Test both live leads with a role message for X still unclaimed. Resolve role
candidates for the side asking, so G can take its direct message and the old role message
is found on the side it names.

**The end**: N6 passes — from a request to a delegation, the work, a gate and a merge on two
machines, with a machine going offline and returning.

## 10. Consequences that remain

These follow from the decisions and cannot be designed away.

1. The user's answer takes effect only when it has synced to the team's machine.
2. A team cut off stops at its first approval or gate until it is connected again.
3. An intent's channel is ordered by the team's machine: while that machine is offline what
   the user says there waits at the end. (It is still delivered to a manager, who is on the
   page machine's side.) Before delegation the channel cannot be used.
4. A message prompts at most one agent. To tell two, the user writes two messages.
5. Long-term rules live in the page machine's memriver and do not move with the page.
6. A repository with a remote URL can be worked on from any machine. A repository with a
   local path lives on one machine: an intent that needs it must be delegated there, and no
   intent can use local-path repositories of two machines. The product does not know at
   delegation which repositories an intent will need; a wrong machine shows at the first
   line. Which machine is the page machine does not matter.
6a. A change that spans repositories is several merges, not one: it can end half merged.
   The product shows the requests together and the manager coordinates; nothing more.
7. **Files that are not in git are not solved.** Dependencies, local configuration, secrets
   and caches of a project are the user's to put in place on each machine; `.local/` under
   the project's place is only where they are expected.
8. **An emergency voids, and nothing compensates.** A message the old page machine had
   handed to its manager is handed to the new manager again (its delivery row was in the
   voided tail). What a team machine did on a
   voided input stays done, with nothing to show why. If the old machine was in fact in use,
   two machines wrote and merged.
9. There is no handing over of the page while it runs: the user stops the service on one
   machine and starts it on another. While no page service runs, nobody can write an input,
   and no manager runs.
10. Every machine holds everything. Packets are trimmed, rows are not.
11. Commands and commit trailers use UUIDs.
12. A machine on another version does not sync; after an upgrade every stream is sent whole
    once.
13. After a remote machine reboots its team is gone until its daemon is started.
14. A Claude handshake that passes does not show that approvals, stop or resume work.
15. There is no history of a row.
16. Whether a message was answered is not tracked: an agent's post always names where
    it goes, and the conversation shows what was written.
17. An approval answer that was possibly given to a harness whose agent then restarted is
    shown as "did not take effect", because that is what became of the old request. Whether
    the harness had taken it is not known and is not claimed.

18. **Every blind review costs a new agent**: a launch, and its memory until the teamlead
    closes it. A worker that has delivered a blind review is never used again for other
    work; the reminder for an idle worker with no task tells the teamlead it is there.

## 11. Objections

What I find wrong, contradictory or unverified in this correction's inputs, and where two of
the eleven fixes interact, how they were reconciled. Nothing is changed silently.

1. **Withdrawn by decision 56**: revision 3.2's objection that a project with a local path
   could be merged only while its machine was the page machine. It came from "the manager
   merges", which was never the user's decision. The team merges on its own machine, so the
   objection and its open question are gone.
1a. **Decision 56 moves a hazard that it does not name.** Since the team merges, a team that
   ended with a merge request still waiting could never merge it. So `team finish` has one
   more condition: every merge request of the intent has a result or is withdrawn (5.2).
   This is mechanism, like the other conditions of a finish, not a rule about workflow.
1b. **A `merge done` without a turn is recorded as such.** This was my
   reading of "not enforced" in revision 3.3; the manager relayed it and the user did not
   object, so it stands as the rule.
1c. **Decision 57 asks what a local-path repository means for delegating.** The product
   cannot check it at delegation: which repositories an intent will touch is the teamlead's
   to find out. So the rule sits where it can be checked, at `line add`; delegation checks
   nothing about repositories. A wrong delegation costs one refused `line add` and a
   supersede. I did not add a declaration of an intent's repositories at delegation: it
   would be a second place to keep in step with the lines.
2. **Fix 2 and decision 52 pull apart, and both are kept.** Decision 52 says an approval
   answer whose agent restarted reads "did not take effect". Fix 2 says a request that
   disappeared is not proof the answer had no effect. Reconciled: the *stored* row keeps
   the facts apart (never written: `moot`, `request_ended`; marked, and the agent gone before its exchange was complete:
   `unknown`, which claims nothing about the old write), and the *page* shows the first as
   "not delivered" and the second as "cannot be confirmed". (Revision 3.5: before, both
   were one receipt code shown as "did not take effect".) The one thing that
   moves such an answer to "took effect" afterwards is its own recorded outcome, `done`,
   answered, reported late (replayed from the sidecar's file: [delivery.md](delivery.md)
   row 25). Nothing read of the agent's output does: no later tool result or item is
   evidence about an answer (decision 169).
3. **Fix 3 and fix 1 meet at a manager the user closed.** Fix 3 says a known close by the
   user must survive a switch; fix 1 says the new page machine must not guess the old
   manager's state. Reconciled by both of fix 3's options at once, each where it is cheap:
   the user's close of a manager is its delivery row in the project stream (P keeps a
   manager's deliveries), so it survives a switch and an emergency; and at a switch
   the new page machine takes the old one's own stream too, so every other fact about the
   old machine's agents is read, not guessed.
4. **Fix 4 and fix 5 are one rule, written once.** Both come down to: a machine compares
   what it has applied with what it remembers, number and machine, before it serves, before
   it writes P, before it starts a manager, and before it accepts P. So there is no separate
   "not serving" state and no separate rule for a whole content of P: the first row of the
   table in [sync.md](sync.md) section 5.1 and rule 1 of 5.2 say it.
5. **Fix 5's "refuse an equal-height whole content" and decision 40's "every stream is sent
   whole once after an upgrade".** Reconciled: being re-based does not excuse a disagreement;
   a whole content at the receiver's own `seq` with another `id` is refused in every case but
   the user's explicit repair and P from a higher page machine.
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
   the behaviour test each have their own rows (W33, W34, P9, P10, X13, X22).
9. **My objection 5 of revision 3.1 is withdrawn as the verifier asked**: after an
   emergency a waiting delivery whose input is gone ends `input_lost`, with no lookup.
10. **Unverified, as before**: that a real harness gives any of the conditions under which a
    possibly issued action may be issued again; that it can name an action in its echo or in
    a turn's end; that a sidecar can state it saw a turn's posts completely; one connection
    for notices and data under load. Where a harness gives none, the safe branch holds:
    nothing is issued twice, and nothing is claimed.

## 12. Open questions for the user

Answered on 2026-12-02 (section 3.4) and gone from here: how often a message may be resent
and whose; a manager whose launch failed; how a review round is counted (it is not);
moving a request within the queue (there is no queue in this version's command line); an
idle worker with a task assigned and not started (it is reminded); changing reviewers on
a blind task (drop it and make a new review). The question of a
delivery accepted but still unwritten when its recipient was given a blind review cannot
arise any more.

N2's choices for the user are answered by decisions 87 to 100 (the time limits; who ends a
process that stands in the way; leaving `waiting_quota`; the message to a restarted agent;
a model's question and an MCP server's form; what `auto` means for Codex and the
one retry after a denial; processes at a close, at a recovery and after the user's sweep;
a command's recorded process at a crash sweep;
the harness's frames kept whole, a streamed delta's excepted; the 1 minute after which an
unanswered card of a denial is settled as declined). [sidecar.md](sidecar.md) section 14.4 lists each
with where it is written. One is left there: what an upgrade that changes the sidecar
protocol does to running agents (not to be decided now).

Revision 3.2's question (a project with a local path when the page machine is
elsewhere) is gone with decision 56: the team merges on its own machine.

Revision 3.1's questions are answered: the site check disappears with decision 54; "read,
not answered" is accepted; there is no decision 47 for the design.

## 13. Changes

[changes.md](changes.md): revision 3.4 first (several repositories), then revisions 3.3, 3.2
and 3.1, then revision 3's ledger.
