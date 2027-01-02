# next: a request's path, reactions, the division of the code

The main document is [README.md](README.md).

- **FIXED NOW**: sections 1, 2 and 4 for what N1 builds (`workriver-unit`,
  `workriver-chat`, and the modules `store`, `access`, `projects`, `work`, `merges`,
  `inputs`, the API, the command line).
- **DIRECTION**: section 4 for the other modules; section 3 (what of the present code is
  material). The division itself is **[two-way]**: moving code between modules is cheap. The
  one-way doors are the rules of section 4.1 and the boundary of section 4.5 (storage
  behind ports, all SQL in the store: [services.md](services.md) U6).

## 1. A request's path

```text
application        agent's command line            sidecar
   │ HTTP             │ HTTP (127.0.0.1)              │ as built
   ▼                  ▼                               ▼
page service       its machine's machine service ◄────┘
   │ calls            │ /api/v1: HTTP; one WebSocket (services.md 4.1)
   ▼                  ▼
the data service's entry: a session or a token → principal
   ▼
the owning module: authorize(principal, action, object) and the state check,
                   in the unit of work that writes
   ▼
the module's storage port (section 4.5), a trait the backend implements
   ▼
the store (store/): all SQL; the one write connection of each file — commit
   ▼
change notices, by kind → each module's reactions (section 2)
                        → page service: tell the page the kind
```

Reads go through the owning module's read functions, which call its port with a view; the
store uses read-only connections for them.

## 2. Reactions **[one-way]** as a principle

"A row changed, so something is to be done" is written one way.

1. **A reaction reads the present state and brings the world in line with it.** It is not
   "on this event, do that". The change notice only says where to look.
2. So a reaction can run at any time and any number of times: after a write, at the data
   service's start. Running it again changes nothing.
3. **What a machine sends late is applied as things are then.** A kept command or a
   sidecar's notice that comes after its machine was cut off is applied in its order, by
   the rules as they are when it is applied, and the reactions run on what is there then
   ([services.md](services.md) sections 5.3 and 7).
4. A reaction that writes uses its own module's write, in its own unit of work. **One that wants something done by an agent writes the thing as a row and
   stops there**: no reaction calls a sidecar and waits, and none has a second step that
   acts on what a first one read. The thing is a delivery; the agent's sidecar
   is given it and carries it out when it can; what became of it comes back as an `entry`
   ([delivery.md](delivery.md); [runtime.md](runtime.md) section 12.1).
5. **A reaction calls its own module's write and is not authorized at run time**: it is
   no principal and borrows nobody's rights. The rows of
   [permissions.md](permissions.md) section 7.3 describe what each reaction does, on what
   target, each with its test (checklist item 14, section 5).
6. What waits is a row, not memory: a thing sent to an agent that waits is a `delivery` row `waiting` (no queue in the data service's memory). **The same holds for an
   effect outside the database**: a process to spawn is "an agent row `starting` with no
   spawn made for it"; an agent to close is "not `closed`, in a team that is `stopped`".
   What a write returns to its caller (the teamlead it claimed, the agents it found) only
   says where to look, like a change notice; a reaction run again after that return was
   lost finds the same work in the rows. `work` finds what follows from a team's state.
   `agents` finds what follows from an agent's row.
7. **A pass decides on each target in the unit that acts on it.** In `work`, X1,
   X2's first step (stopping teams) and X17 list only ids and read each target in
   its own unit. A row that cannot be decoded then fails only that target. In
   `agents`, X10, X12 and X14 list whole agent rows, so a decoding failure can
   stop the reaction before it reaches any target. Once listed, a fault or refusal
   on one target leaves it for the next run and the pass continues with the others.
   The pass alone logs failures under the reaction's name. Two runs of a
   reaction cannot act twice on an agent: each only writes a row in a unit that
   reads what it needs; a delivery may be given any number of times and its sidecar keeps it once, by its id ([delivery.md](delivery.md) R3). **`agents`' own reactions never run twice
   at once**: they are the pass of the data service's one consumer, which takes "rows
   changed" from its one queue (12.1 item 4). **No reaction looks for an idle agent or walks
   waiting messages**: when a delivery is done, and which first, is its sidecar's alone
   ([delivery.md](delivery.md) R4).

| Module | Looks at | Does |
|---|---|---|
| `work` | Also at the data service's start: an intent delegated with no team, or with `start_try` above `team.tried`. **Not while a close of the teamlead is owed or its row is `lost`: then nothing, and `tried` is left** ([runtime.md](runtime.md) section 12.4) | Writes `team`; writes the teamlead's row `starting` (the launch's claim) through `agents`, in the same unit. **It spawns nothing: the claim is found by `agents`** (below). While the teamlead's row is already `starting` it only takes `tried` up: no second claim |
| | A live team whose intent is abandoned | `team.stopped`, and nothing else in that unit |
| | A gate whose predecessors are all delivered, its intent delegated and its team `working` | Makes it wait and posts its card in the task's thread |
| `inputs` | The approvals of an agent that closed or started again | Marks them gone |
| `agents` | Also at the data service's start: an agent that is not `closed` of a `stopped` team (the team read through `work`) | Writes workriver's own close of each (X2's second target). Run again it closes none twice |
| | A finished team's teamlead that is idle, has no request pending and has no delivery waiting or in progress (the team read through `work`) | Writes workriver's own close of it (X3). The unit that accounts a teamlead's close (S7: its `closed`, or the sweep of a start known dead) writes, only when its team is `finished` and its intent is still delegated to this machine, the notice to the manager that the intent can be done ([agents-cli.md](agents-cli.md) 5.2) |
| | `Give`: a delivery written or voided, naming its thing and its agent as the unit that wrote it raised them, that agent's sidecar bound (the consumer; [runtime.md](runtime.md) 12.1 item 4) | Sends `give`. Nothing is written |
| | A `hello` that binds (the consumer) | After S1's unit, `give`: every delivery of that agent that is not ended, to that agent's connection alone |
| | An agent row `starting` whose start has no sidecar yet. Its team, if any, is not `stopped`; no close of that start was written | Issues the tokens in that unit. The order to start a sidecar is owed to the agent's machine from that row, given at every connection and acted on once per agent and start number ([services.md](services.md) 6.2) |
| | For a row `starting`, the first report after the binding that the harness is up; a spawn error, `state stopped` or the child's exit before that report | Completes or fails the launch (X11). A teamlead's success moves only a `starting` team to `working`. A teamlead's failure makes a `starting` team `failed`; a `working` team stays `working` and keeps the reason |
| | A start observed known dead (the consumer) | Nothing is written of its deliveries ([delivery.md](delivery.md) R6, R7). For a close of it that is not ended: orders its machine service's marker sweep once under the close's id; on `Swept`, writes `closed` with its outcome, and the close is `effect` ([delivery.md](delivery.md) R8); an end that names no such close changes nothing. While death is unknown the close stays as it is |
| | A manager or teamlead whose row is `stopped` (known dead; never `lost`), and a worker whose sidecar its machine service's restart ended, for which no close was written | Starts it again, after a wait where it ended by itself ([runtime.md](runtime.md) section 7), unless its last launch failed; X10 leaves that to start-again |
| | An agent not closed whose start has no binding, at a connection's opening | Asks its machine service to look; the observation that comes up writes `stopped` when known dead, `lost` when not known, nothing when alive ([runtime.md](runtime.md) section 12.2; services.md 5.2) |
| | What a machine service sends up the WebSocket (the data service's one consumer, from its one queue, in the order the machine service sent it: services.md 4.1) | Writes `agent`, `machine_harness`, each notice as far as [runtime.md](runtime.md) section 12.3 lets it; gives approvals to `inputs`; gives every `entry` to `delivery`, which records what it states |
| | A schedule of an open project that is due, its last run ended or none (the consumer, once a pass and for no machine; [runtime.md](runtime.md) 6.1) | Writes the run, a system message to the project's manager, with the schedule's next time (X27) |
| page service | Any change | Tells subscribed pages the kind |

Every reaction, its target, the state it needs and what it may write is a row of
[permissions.md](permissions.md) section 7.3. **The pass is tied to that table by the
compiler**: it goes over the reactions in inventory order with a `match` that
has no wildcard, an arm that runs each of the pass's own (X1, X2, X3, X10, X12, X17, X14)
and one arm that names the others and where each runs. A reaction added to the table does
not compile until it is placed. The `match` runs for each connected machine. X27 is no
machine's: its arm names it only, and the pass calls `send_runs` once, after the machines, also
with none connected. Each reaction's function is crate-private under
`#[deny(dead_code)]`, so the pass is its one caller: no test or seed keeps a reaction alive
that the product does not run, and the seed, which writes with no daemon, calls the same
functions over all their targets. The pass names the machine it runs for (`ag.me()`); the
reactions of `work` take it from there and hold none of their own.

## 3. The present code: material, and what goes (direction)

Redo it thoroughly: no old structure is kept to save old code, no old mechanism runs beside
a new one. "Material" means the reasoning or content still holds and may be carried into the
new structure; where it does not fit, it is rewritten.

Both tables are the plan as it was made, and their paths are the old system's. What there is
now is section 4. Of the material, the page performance log was not carried over
([perf.md](perf.md) section 5), and the page's `code/`, `attachments/` and `session/` were
written anew under `frontend/web/src/next/` (4.4).

**Material**

| Present path | For |
|---|---|
| `crates/workriver-scan/` (the whole crate) | As it is, and the mirror's git operations beside it (`mirror.rs`, [machines.md](machines.md) 5) |
| `crates/workriver/src/runtime/acp/host/{mod,close,instance}.rs`, `journal/reader.rs`'s paging | The sidecar: holding the process, the `WNOWAIT` close, the instance directory and lock, bounded paging |
| `runtime/acp/codex/` | The sidecar's Codex adapter |
| `server/hosted/leftovers.rs`, the marker scan and signals of `common/process.rs` | Leftover processes |
| `crates/workriver/tests/hosted.rs`, `tests/__fixtures__/hosted_app_server.rs` | The sidecar protocol's tests |
| `runtime/ssh.rs`'s back-off and wake detection | The connection |
| `server/delivery/quote.rs` | **Not carried over as it is.** Only its removal of characters that hide text or reverse its display order is material, for the one form a message is given in ([chat.md](chat.md) section 3.2). Its quote marks, its folding into one line and its replacing of quote characters go |
| **`server/delivery/reminders.rs`** | **The idle reminders** ([runtime.md](runtime.md) section 6): its reasoning and thresholds |
| `workriver-core/src/work/{tasks,findings,gates}.rs`, `access/blind.rs` | The rules themselves, rewritten over tables |
| `server/files/store.rs` | Attachments on disk: a file written whole under a temporary name and renamed into place. `target.rs` is the old attachment rule's (moving files) and is not carried over: no rule removes or moves an attachment (data.md section 1) |
| `server/http/{guard,assets,error,drain}.rs`, `access/auth.rs` | The entry and the page service |
| `server/machines/metrics/`, the page's load views | The machine load module, kept as a module of its own. **Its probe is not carried over** (A4): `metrics` reads this machine in its own process (sysinfo, `statvfs`), so no child is spawned every few seconds; the probe's alerts and history file are not kept (the user, 2026-12-10) |
| `server/http/page_load.rs`, `api/initial-requests.ts`, `common/diagnostics/`, `workriver perf` | The page performance log ([perf.md](perf.md) section 5) |
| `cli/{client,guide}.rs`, the old recipes | The command line's client and the guides embedded from `crates/workriver/guides/` |
| `frontend/web/src/{ui,content,lib,i18n,theme.ts}`, `code/`, `attachments/`, `session/` | As they are, with new read calls |
| `frontend/web/src/work/{Activity,Nodes,layout}.tsx`, `TaskDetail`, `Findings`, `GateForm` | The workflow and the task detail |
| `frontend/web/src/conversations/` (`Box`, the bubbles, `Step`) | Channels |

**Goes**

| Present path | Why |
|---|---|
| `workriver-core/src/records/`, `workriver-data/`, `ports/` | Tables replace the event log. The present port (`WorkStore`: one for everything, in terms of events and the whole state) goes with it; the idea of a port does not: section 4.5 has one per owner |
| `runtime/herdr/`, `runtime/composite.rs`, `workriver-core/src/screens/`, `server/terminals/`, the page's terminal views | No Herdr, no terminal |
| `server/access/{caller,pins}.rs`, the process-chain rules, `runtime/acp/host/peer.rs`, `host.key` | Identity is the token |
| `runtime/follow.rs`, the tunnels and `publish` of `ssh.rs`, `machine_router`, `x-workriver-pid` | One connection per machine ([services.md](services.md) 4.1) |
| Workspaces, seats, units, the template library | Not in the new model |
| `server/app/` (`App` and its 51 fields, the poll, `progress.rs`'s merge reminder) | Rows and each module's reactions replace them. The merge reminder is workflow ([runtime.md](runtime.md) section 6) |
| `workriver ask`, threads of questions, discussions, ratings, `choices/` | Not in this version; chat is channels |
| `server/commands/`, the page's `commands/` | No "Run a command" |
| `work/chores.rs`, backlog findings, the backlog import skill | An agent asks the user by @; a finding not done is `deferred` |
| `server/views/cache.rs`'s whole-database snapshot, `/api/workspace` | Each view reads its own tables |
| `runtime/acp/journal.rs` (the JSONL journal) | The output log is a SQLite file |
| The spike `spikes/n1-proto` (branch `spike/n1-proto`) | Evidence for rules of this design, not a base to build on: its code is not carried over |

## 4. The division

The rule: a crate where there is a clear outward interface **and** the code must not know
the other layers; a module otherwise. Each says what state it owns and who may call it.

### 4.1 The rules that are one-way doors

1. **Every piece of mutable state has one owner.** Other code uses the owner's functions; it
   does not read or write the owner's tables, files or memory.
2. **The store owns the mechanism and all SQL; the domains own their records.** All SQL
   of the binary is in the store, `store/`, a module tree of the binary (the store package
   of [services.md](services.md) U6). It holds every port's SQLite implementation,
   chat's included (section 4.5). For the data service's two files it registers and checks
   each table's columns and key per `schema_version`. The machine service's `Record`
   creates missing tables in `machine.sqlite` at open (data.md 6.3). An owner's records
   are reached only through its port. The store holds no business rule.
3. **Reads go through the owner too.** A module gets another's data from that module's read
   functions, not from a read connection of its own on the other's tables.
   In the store, each owner's adapter is its own file, and no adapter's SQL names a table
   another creates: where a read needs another owner's record, the owner reads it through
   that one's port, or keeps a value that never changes on its own row (a merge request its
   intent's project, a gate its card's message). A test of the tree holds it
   (`tests/boundaries.rs`, `no_adapter_names_another_owners_table`).
4. **Chat's records are reachable only through the chat crate's functions**: it exports no
   table name and its port's methods are called only inside it (its witness, section 4.5
   item 2). Its SQLite implementation is in the store (item 2).
5. **One module settles approvals**: `inputs` owns `approval`. The agent
   runtime hands it the harness's events and does not write those rows.
5a. **One module writes a delivery's state**: `delivery` owns the `delivery` table. Nobody
   else writes it, and after the unit that writes the row `delivery` changes it only by
   what an `entry` states ([delivery.md](delivery.md) R6) or, for a close of a start whose
   sidecar is dead, the machine service's report (R8), in one function.
6. **Storage is behind ports** (section 4.5). An owner's logic depends on its own port
   only, and names no backend. `rusqlite`, SQL, the table names of the data service's two
   files and of `machine.sqlite`, and the store's API are seen only by the store, and by
   `node` where the backend is put together. A unit of work crosses owners as an opaque
   handle. **The one other place with SQL is
   `workriver-sidecar`**: an agent's own file, one SQLite file per agent, is that crate's
   state behind its writer and reader ([services.md](services.md) U6, «a»;
   [runtime.md](runtime.md) section 3).

**A dependency before hand-written code** (the user's decision of 2026-12-02:
«依赖有必要的话就加，依赖许可证和维护没问题就行，不加的情况是指显著影响体积或内存使用等»,
«在满足基准的情况下 有依赖就不要尽量手写»). Where a maintained crate does what is needed,
it is used and the same thing is not written by hand. The conditions: it is needed; its
licence and its maintenance are fine; it does not notably add to the binary's size or to
memory. Whoever adds one says which, its licence, how it is maintained and why it is
needed; the manager decides, without asking the user each time. It is a rule of working, not a one-way
door; the review checks it (section 5 row 17). The first use: the
`uuid` crate for ids (MIT or Apache-2.0), in place of three hand-written generators
([data.md](data.md) section 3).

### 4.2 Crates

| Crate | Why a crate | State it owns | Outward | Called by |
|---|---|---|---|---|
| `workriver-unit` | Chat's port and the binary's store must name the same unit of work, and the chat crate cannot depend on the binary | None | `Backend` with its `Unit` and `View`, `Fault` and the reason `Why` a writer can give (section 4.5); and the ids two crates name, one type each: `MachineId`, `AgentId`, `MessageId`, `ProjectId`, `IntentId` (parsed, never a bare string, so the chat crate and the binary need no conversion between them). No row, no query | Every owner's port and logic; the store |
| `workriver-chat` | The user's decision: its own module, nobody touches its tables; it must not know tasks, agents or the page | Its records: `message`, `chat_read` | [chat.md](chat.md) section 4, generic over the backend | The page service, the entry for agents' commands, `work`, `merges`, `inputs`, `delivery` |
| `workriver-sidecar` | Another process with one protocol; it must not know the data service's files | The instance directory, the agent's file and its SQL, the harness child | The protocol's types; the `host` entry; a read-only reader of an agent's file | The binary's `host` entry; the machine service |
| `workriver-scan` | It exists and is independent | None | As today | The page's code view, in the data service's copy; a machine's looks and pushes ([machines.md](machines.md) section 5) |

`workriver-unit` depends on nothing. `workriver-chat` depends on `workriver-unit`.
`workriver-sidecar` and `workriver-scan` depend on none of ours. The binary depends on all
four.

### 4.3 Modules of the binary `workriver`

The binary runs as two processes ([services.md](services.md) U14): the data service with
the page service, and the machine service on every machine. Every module below but
`machine` is the data service's; `store` serves both.

| Module | State it owns | Outward | Called by |
|---|---|---|---|
| `store` | The data service's main and output files ([data.md](data.md) section 1), `meta` in each, and the machine service's unversioned `machine.sqlite` (data.md section 6.3). One place holds the write rule and all SQL ([services.md](services.md) U6) | The data files open with the registered shape checks of [data.md](data.md) section 4 item 4. The machine record creates missing tables at open. The store holds every port's SQLite implementation, chat's included, and the SQLite backend `Sqlite`, its unit, its view and its `on_commit` hook (section 4.5 item 3) | The owners through their ports and `node` (section 4.5) |
| `access` | `token`, `account`, `session` | A session or a token → principal: the user is whoever holds a session of the page ([services.md](services.md) 4.2); an agent by its token (a blind worker from `agent.blind_task_id`, never from a task's state); a machine by its id. `authorize` over the inventory of [permissions.md](permissions.md); builds chat's `Scope` and the routing (`Routed`); the one function that says what a blind worker may reach | The entry; every module's write and read |
| `projects` | `machine`, `project`, `repository`, `todo`, `project_rules`, `schedule` | The project-level commands; a schedule's rule and its times ([runtime.md](runtime.md) 6.1), for which it has jiff; the machines: joined, removed, last heard, the start of a machine service last handled, how far its kept commands are applied and their one outcome ([services.md](services.md) 5.1); reads for the sidebar and the machine page | The entry |
| `work` | `intent`, `team`, `line`, `task`, `task_dep`, `evidence`, `finding`, `note`, `commit_link` | One function per command; the reads of the workflow and a task's detail; its reactions X1, X2's first target and X17, for the machine the caller names | The entry; `agents`' consumer (its pass runs the reactions) |
| `merges` | `merge_request`, `merge_result` | Request, withdraw, result (the team's); what a merge request shows | The entry; `work` (a team's finish; whether a request is outstanding, before a merge gate is made) |
| `inputs` | `gate_answer` and `sweep` (each with its receipt), `approval`, `approval_answer`, `question` | Write an input: the user's post, a gate answer, an approval answer and its delivery, a sweep; ask the user a question, settle it, and say whether it waits; request a take-back; the gate predicate; settle an approval from the runtime's events | The entry; its own reactions; `agents`; `delivery` |
| `delivery` | `delivery`; `counter` (the written number) | **Everything sent to an agent** ([delivery.md](delivery.md)): the row written in the thing's unit; what to give an agent (its rows that are not ended); recording what an `entry` states; the failure notice (through chat's `post`); the reads the page needs (a thing's state, a waiting message's place and wait, an agent's hold); a teamlead's stop and close. It names no harness and no connection | `agents` (the consumer); the entry (T15, T16; the page's reads) |
| `brief` | None | Assembles a role's brief from the read functions of `work`, `merges`, `inputs`, `projects` and chat | The entry |
| `agents` | `agent`, `manager_move`, `agent_position`, `machine_harness`, `reminder`; the output file's tables; the data service's one queue of what machine services send up and its one consumer, the only writer of what a sidecar says is so, with the dispatch as its step ([runtime.md](runtime.md) section 12.1) | Start, resume (the orders to the machine, [services.md](services.md) 6.2); the stops and closes written, the user's with them (the delivery rows; W28, W29); `give` to the agent's sidecar and applying its notices; an agent's facts for `work` (state, the close that was written, whether its close is accounted for); store and read output (services.md section 8); leftovers; the reminders; the making of a role's row and a manager's machine ([runtime.md](runtime.md) 12.1, "what is asked") | `work` (also a teamlead's row, with its intent), `projects` (a manager's row, with its project; W2a), `inputs`, `delivery`, the entry (the machines' WebSocket; output reads), `metrics` |
| `machine` | The machine service's process ([services.md](services.md) S2): its own record, `machine.sqlite` ([data.md](data.md) section 6.3); its sidecars, their children and connections; the listener on `127.0.0.1` that agents' commands and sidecars reach | The connection to the data service under `/api/v1/` (services.md 4.1); an agent's commands kept and sent in order (services.md section 7); the orders acted on once per id and their reports (6.2); looks and observations (5.2); output read and sent (8.1); the reads of 6.4. It decides nothing | Its process's entry |
| `code` | Nothing stored: it reads `work`'s lines and `projects`' repositories, and the mirrors | The list of lines each machine is to copy ([machines.md](machines.md) 5.2); the directory of the mirrors | The machines' WebSocket |
| `metrics` | Nothing stored: this machine's samples of the last hour, in memory | Sampling (no alerts, no thresholds, no history file: the user, 2026-12-10) | The entry |
| `views` (N4; [page.md](page.md) 21.2) | None | What one view of the page reads from several owners, assembled in one read view from their read functions: the left column with its counts, a page of a conversation with its states and names, "needs you", an agent's line with what waits, a line's diff. The page's words of [inputs.md](inputs.md) 1.2 are one function here | The entry |
| `files` (N4) | `attachment`; the bytes on disk | Attach in the unit of the record it is given with (a message, evidence, a finding, a note); its row and bytes. `views` asks that record's right (R16) | The entry; `work`; `inputs`; `views` |
| `jobs` | `job`, `job_run`; the folder of a backup | What the user does to the backup and a folder tried for one; its reads, and its failure for `views`; its own threads, which carry the runs out ([runtime.md](runtime.md) 6.2). The time rule is `projects`' | The entry; `views`; `node` |
| `http` | The page service: its listener; the sign-in form and its library ([services.md](services.md) 4.2), whose rows are `access`'s; the subscribers of change notices | The routes; the static page | — |
| `cli` | None | The command tree; an agent's command goes to its machine's service (services.md section 7); prints | — |
| `node` | None | Assembly only: opens the store, wires the modules, starts them and closes both writers on stop | `main` |

- `cli` speaks only to the API: an agent's command to its machine's service, and
  `workriver account password` to the data service's socket file `api.sock`
  ([services.md](services.md) 4.2). The `host` entry is excepted.
- `node` assembles and holds no business decision and no recovery logic.
- A route handler does three things: takes the parameters, calls one module function, turns
  the result into an answer.
- `brief` is a module of its own so that no domain module grows into "everything else".
- **`task assign --new`** ([permissions.md](permissions.md) T6a) is one function of `work`
  that writes two owners' rows in one unit: it calls `agents`' claim of a worker, the same
  one `agent start` calls, given the task the worker is made for, and then writes the
  task's agent and its message. `agents` writes `blind_task_id` with the row and has no
  function that changes it.
- `node` is given its agent runtime by its caller and has no default. The tests' runtime
  (the sidecar crate's rig with the fake harness, [runtime.md](runtime.md) section 12.8)
  is compiled for tests only, behind a cargo feature the test targets turn on.
- Each module that owns records has the shape `mod.rs` (the outward functions and rules,
  generic over the backend) and `store.rs` (its port and its change notice); the port's
  SQLite implementation is in `store/` (section 4.5). `node` is the one place
  that names a backend, and hands it to the modules. (Not yet so: `http/`, `views/` and
  `dev/user.rs` name `Sqlite`; open for step 5.)

### 4.4 The page (direction, N4)

`app/`, `api/`, `projects/` (the sidebar), `intents/` (the workflow, a task's detail),
`chat/`, `agents/` (output, state, leftovers), `code/`, `attachments/`, `machines/`,
`attention/`, `content/`, `ui/`, `i18n/`. `app/` → domains → `content/`, `ui/`, `lib/`; only
`api/` talks. Each view reads its own calls: a list with a natural bound whole, a channel
or a thread and an agent's output in pages ([services.md](services.md) U8). A change
notice says the kind of what changed, and each view that cares about that kind reads again
(U21).

**The page is `frontend/web/src/next/`**, with the entry `next.html`. What it is built on
(`ui/`, `content/`, `lib/`, `i18n/`, `theme.ts`, `index.css`, the mark in `agents/`, the
sound and the notification in `attention/`) is beside it in `frontend/web/src/`. The old
page, which stood in the other folders, is removed; moving `src/next/*` up one level was not
made with the removal ([page.md](page.md) 21.4).

**`frontend/desktop/`** is the client ([client.md](client.md)): a window given the page
service's URL in its settings, which runs no workriver command (U20). It has its own Cargo
workspace (`src-tauri/`) and its own pnpm lockfile, and depends on none of the crates of 4.2.

### 4.5 Storage behind ports **[one-way]**

The ports came from the user's decisions 67 and 70: «按adapter模式做。 我想的是以后更容易拓展到cloud，那时候用一个共同的aurora，然后把同步机制扔掉就行了»
(Do it in the adapter pattern. Later it extends to the cloud more easily: then one shared
Aurora is used and the sync mechanism is simply thrown away.) And, deciding between
traits and concrete types (decision 70): «我考虑的是sqlite和云原生两种模式同时存在» (SQLite
and a cloud-native mode exist at the same time). They are not a requirement now:
[services.md](services.md) U6 settles SQLite only, with nothing reserved for another
database. What holds of them is the port, as the way all SQL stays in the store.

**The boundary, which is the one-way door:**

- **What an owner's logic may not see**: `rusqlite`, SQL, a table or a column, the store's
  API, a connection; the name of the backend.
- **All SQL is in the store** (rule 2 of 4.1), each owner's behind that owner's port.

The Rust below is how N1 holds that boundary. The shapes that are costly to change once N1
is built on them are marked; the rest is two-way.

**1. One port per owner.** Each owner of records (`access`, `projects`, `work`, `merges`,
`inputs`, `delivery`, `agents`, and the chat crate) defines its own storage port: a trait whose methods
are that owner's reads and writes, in that owner's terms (`task(id)`, `put_finding(…)`,
`next_no()`, `receipt_of(input)`). The owner's rules, state checks and reactions call the
port and nothing else of storage. There is no shared port, no generic layer of rows, queries
or key-value, and no port that serves two owners: rule 1 of 4.1 holds for ports as for
tables. (`counter` holds the deliveries' written number and nothing else, so it is
`delivery`'s.)

**2. A port is a trait on the backend, implemented in the store.**
`trait InputsStore: Backend` (item 3), in the owner's `store.rs` and visible in the crate;
chat's `ChatStore` is public, so that the binary's store can implement it. The
implementation, `impl InputsStore for Sqlite`, is in `store/` with every other: the one
code that names `rusqlite`, SQL, a table or a column, the store's
`Schema`/`Table`/`Version`, `WriteTx` or `ReadHandle` ([services.md](services.md) U6). It
creates and registers the owner's tables (rule 2 of 4.1) and writes their migrations.

**Each port method takes its owner's witness**, a value only the owner can make:
`pub struct Own(pub(in crate::inputs) ());` for an owner in the binary,
`pub struct Own(pub(super) ());` in the chat crate. The store's implementation receives it
and never makes one, so a call of a port method compiles only inside its owner: a port
method writes the owner's records without the owner's rules (no scope, no state check, no
receipt rule). Every owner has one. The visibility of a port is a static constraint too,
kept where it compiles simply; where it would keep the SQL from being gathered into the
store (chat's port is implemented in the store, outside its crate), it gives way, and
nothing is added to keep it. The witness never gives way: it is what holds the port to its
owner wherever the port's implementation is. An owner's tests go through its functions, not
its port.

So an owner's logic has one type parameter and holds no port object: `fn answer<B:
InputsStore + ChatStore>(b: &B, …)`, `Chat<B: ChatStore>` holding the backend and nothing
else of storage. Whoever has the backend has every port it implements; nothing is wired.

**3. A unit of work, without `rusqlite`.** Two owners must still write in one transaction
(an input handler writes its row and posts chat's message: [data.md](data.md) section 4
item 3). Two opaque handles express that:

```rust
// crate workriver-unit: no dependency. Nothing here reads or writes a row.
pub trait Backend: Send + Sync + 'static {
    type Unit<'a>;   // one atomic write: all of it commits, or none
    type View<'a>;   // one consistent read
    /// `f` has no effect outside the unit (the rule below).
    fn write<T, E: From<Fault>>(&self,
        f: impl Fn(&mut Self::Unit<'_>) -> Result<T, E>) -> Result<T, E>;
    fn read<T, E: From<Fault>>(&self,
        f: impl Fn(&Self::View<'_>) -> Result<T, E>) -> Result<T, E>;
    /// A unit reads its own writes: the state check runs in the unit that writes.
    fn view<'u>(unit: &'u Self::Unit<'_>) -> &'u Self::View<'u>;
}
pub struct Fault { pub kind: FaultKind, pub detail: String, reason: Option<Box<Why>> }   // no backend's type in it
pub enum FaultKind {
    /// It did not happen and nothing was written; the same call may succeed later.
    Unavailable,
    /// The storage itself is wrong: damaged, of a schema this code does not know, or
    /// holding a row that is not its record. Trying again does not help.
    Broken,
    /// The store refused the operation the caller attempted.
    Refused,
}

// inputs/store.rs: the owner's port and its notice. Each method also takes the owner's
// witness `Own` (item 2), left out here for reading.
pub(crate) trait InputsStore: Backend {
    fn put_gate_answer(&self, unit: &mut Self::Unit<'_>, answer: &GateAnswer) -> Result<(), Fault>;
    fn gate_answer(&self, view: &Self::View<'_>, input: &InputId) -> Result<Option<GateAnswer>, Fault>;
    fn watch(&self, f: Box<dyn Fn(InputsChanged) + Send + Sync>);
}

// in store/:
impl InputsStore for Sqlite { … }
```

- **A closure has no effect outside its unit [one-way].** A unit that fails is rolled back
  whole, so a closure sends nothing, starts nothing, and changes nothing it captured; what
  it returns from the unit that committed is the result. The bound is `Fn`, not `FnOnce`,
  so the compiler holds the last of these. This is [data.md](data.md) section 4 item 2
  said for the closure. The closure uses the unit or view it was given and opens no other.
  The SQLite backend runs a closure once: its writes are serial.
- **`Fault` has kinds and no backend's type.** A rule can distinguish a temporary failure
  (`Unavailable`), damaged or incompatible storage (`Broken`) and a refused operation
  (`Refused`). None of these faults is replaced by a value. When work is paused
  ([machines.md](machines.md) 7.3), the writer gives the reason with `Unavailable`.
  Only this explicit reason may go to the caller. Storage diagnostics stay in the log.
  If SQLite rolls back the transaction while the closure runs and the
  closure returns success, the store reports `TransactionLost`. The
  manager classified it as `Unavailable` because nothing was committed
  and the same call can succeed later.
- **Ports are synchronous [one-way].** Every port method and both closures are plain
  functions; none is `async`, and no port may become so alone. A module function that opens
  a unit or a view is synchronous too; the entry and the reactions, which are asynchronous,
  call it on the runtime's blocking threads, and nothing awaits inside a unit (checklist
  rows 5 and 7).
- **Where the SQLite backend's types live: in `store/`**, which exports `Sqlite` (the
  `Backend`: the store behind a lock, since its connection is not `Sync`), its unit (a
  `WriteTx`) and its view; there because the backend must take what each commit changed,
  which is inside the store. `Sqlite::write` returns `T` and keeps the tables the unit
  changed for the notices; `node` never sees them. `Sqlite::read` opens a
  reader through `ReadHandle::reader()` and builds the view inside a read transaction,
  so a consistent read can run alongside a write.
- **Each of the data service's two files has one write connection.** For each, the store
  runs the migrations of the registered schema and checks columns, keys and the absence
  of `WITHOUT ROWID` at open ([data.md](data.md) section 4 item 4). The machine service
  opens its own file through `Record::open`, outside this registry. What a unit
  changed is noted, table by table, from SQLite's update hook. Nothing else of a write is
  captured or checked: there are no streams, no packets and no changesets.
- An owner's logic can do nothing with a `B::Unit` or a `B::View` but hand it to a port's
  method, so the compiler, not a convention, keeps SQL out of it.
- One write across two owners: the first owner opens the unit (`backend.write`), calls its
  own port, and passes the same `&mut B::Unit` to the other owner's function (chat's `post`),
  which calls its own port with it. Neither sees the other's port or tables.
- A read across owners (`brief`) opens one view and passes it to each owner's read
  functions.
- A unit carries no principal. Who acts reaches a port as an argument where a record stores
  it, as chat's `Scope` does. (The store built in N1 already takes none.)
- Why generics and not a `dyn` handle that the adapter casts back: the store's transaction
  borrows its connection and is not `'static`, so it cannot be cast back from `Any`; and a
  wrong backend would fail at run time instead of failing to compile.
- **What a method needs of the backend is on the port.** A port method that is correct only
  because of something the backend does carries a `Needs:` line in its doc: `delivery`'s
  `next_no` (serial with the other takers), a post's `pos` (serial with the other posts in
  the channel), every "check the state, then write" (the state read
  cannot change before the unit commits). Under SQLite all hold because writes are serial;
  the line says what a change to how writes are made must keep.

**Change notices: the backend's obligation.**

- Each owner defines its notice type beside its port (`InputsChanged`), in its own terms.
  No reaction and no page subscription names a table.
- **Every committed change to an owner's records yields that owner's notice** to every
  watcher, after the commit and never from inside the unit. Several may arrive as one; a
  notice never says less than changed. That is enough because a notice only says where to
  look (section 2 rule 1).
- **A notice says the kind of what changed, and nothing of where** ([services.md](services.md)
  U21). A view that cares about that kind reads again: what only grows after its last id,
  a bounded list whole; at most once per 0.2 s, the first time at once (services.md 4.3).
  The store captures nothing of a write to find where its rows are.
- The backend delivers, through the port's `watch`; `node` calls `watch` once per owner when
  it assembles, to connect the owner's reactions and the page service. Nothing else
  subscribes to storage.
- Under SQLite each port's `watch` registers a listener with `Sqlite::on_commit`, which
  reports the tables a unit changed, and what the unit raised (`Unit::raise`, a value whose
  type is its kind, handed on as that type only after the commit); one function maps them to the owner's notice kinds.
  There is no table-to-notice registry. After commit and outside the lock, the watcher runs
  on the committing thread and only passes the notice on through a channel.

**4. What appears in no port's signature and no owner's logic**:

| Never in a port | Whose it is |
|---|---|
| `rusqlite` types, SQL, table and column names, `schema_version`, a table's registered shape, a migration | The store |
| The write connection, the read-only connections, what a commit changed | The store |

What stays in ports because it is a fact of the model, not of the storage: ids (UUIDv7,
made by the writer), a machine's id where the record is about a machine (a project's, an
intent's, an agent's), `pos`, states, `(agent, start, turn)`.

**5. Tests.** Behaviour is tested through the real entry over the SQLite backend
(checklist row 14). No backend is written as a stand-in for tests, in memory or otherwise:
SQLite is the one backend.

### 4.6 Paged reads **[one-way]** as a rule

**Only a channel or a thread and an agent's output are read in pages**
([services.md](services.md) U8). Every other list has a natural bound and is returned
whole, in one read. A page is `{ items, next }`; a reading is the first page and those
after it, each from the `next` of the one before.

1. **Order.** The rows are in a total order of keys, each given when its row is written
   and never changed: a message's place and `pos` ([chat.md](chat.md) section 3.1); an
   output row's file, in the order of the agent's files, and its `seq`
   ([data.md](data.md) section 6.2). `next` is the key of the last row returned, made by
   the read and passed back as it is: never a count of rows, and never something the
   caller works out.
2. **More.** `next` is set exactly when a further page, read now, would return a row the
   reader may see.
3. **Exactly once.** Rows only grow at the end and never move, so a reading gives each
   row once, in order.
4. **Visibility first.** What the reader may not see is left out before the limit, and never
   makes `next` set.
5. **Each page seeks.** A page starts at its position by an index: its cost does not grow
   with the rows read before it or with how deep it is in the reading.

## 5. Review checklist

Every implementation task's review goes through this. It looks at ownership and behaviour.

| # | Check |
|---|---|
| 1 | Each mutable state has exactly one owner (section 4); other code goes through its functions. One port per owner; no port serves two |
| 2 | State that can be read from the database is not kept a second time, in memory or in another table. Where a bound seems to need it, measurements show first why an index or a different query cannot meet that bound |
| 3 | No structure that holds everything: a structure's fields belong to one state. The present `App` with 51 fields is the counter-example |
| 4 | To wait for something, subscribe to it. A timer is a deadline that something owns, never a way to look again. **Nothing in the data service calls a sidecar and waits**: what is sent to an agent is a delivery row, the sidecar is given it and carries it out when it can, and what became of it is an `entry` ([delivery.md](delivery.md); [runtime.md](runtime.md) section 12.1). **Nothing in the data service waits for an agent to be idle either** |
| 5 | A lock where single ownership with a channel will not do, with the state it guards named; never held across an await. **No step is decided in one unit and carried out after a wait.** What a sidecar says is so is written by the data service's one consumer, from its one queue; a command or a reaction writes a request and its receipt, never that. No handling of the consumer waits for another process, and there is no task per agent |
| 6 | Every write is in a unit of work and goes through its owner's port. In the store: only on the file's one write connection |
| 7 | No write transaction across an external wait: accept, act, record |
| 8 | Who the caller is, is decided once at the entry; every route and command goes through `authorize`; a reaction calls its own module's write, with no run-time authorization |
| 9 | Code that knows a harness only in the sidecar's `adapter/`; code that knows ssh only in the machine service's connection and scan's runner. **Code that knows SQLite (`rusqlite`, SQL, a table or column name, the store's API) only in the store (`store/`) and `node`.** An agent's own file is `workriver-sidecar`'s, written and read by that crate alone |
| 10 | A reaction reads present state and is safe to run again; nothing is triggered by a row arriving as history |
| 11 | No limit, cut or budget against a runaway agent. No workflow rule made a product rule (recorded and shown only). Idle reminders are not workflow |
| 12 | No two mechanisms side by side; nothing for the old system's data; no switch kept for later |
| 13 | A task's `agent_id` is a row of `agent`. A blind review's is a worker made for it; no code reads a task's state to decide what an agent may reach |
| 14 | Behaviour is tested through the real entry: one case per row of the permission inventory; a kill at each boundary (before commit, after commit, after the external write, before the record) leaves a correct state after restart. **Tests of an external effect count the effects on the stand-in, not the ids.** No test that greps the source for names, but the tree's boundary tests (`tests/boundaries.rs`): what a module or crate may not name where the types cannot hold it |
| 15 | UI text through the i18n dictionaries; three languages in step |
| 16 | The storage boundary (section 4.5). An owner's logic names no backend and nothing a backend is made of. A port's signature is in its owner's terms: nothing of item 4 in it (a machine is a named field), and no general query (no SQL fragment, no filter built by the caller, no row type shared by two owners). A closure uses only the unit or view it was given and has no effect outside it. A watcher only hands on the notice, after commit and outside the lock. No port method is `async`. A method that leans on the backend says so in a `Needs:` line. A port method takes its owner's witness, so a call from outside the owner does not compile (4.5 item 2). No backend written as a stand-in for tests |
| 17 | Dependencies (section 4.1). Nothing is written by hand that a maintained crate with a fine licence does without notably adding size or memory; each new dependency is named in the delivery with its licence, its maintenance and why it is needed. Ids come from the `uuid` crate, through one function |

## 6. Verification in CI

The whole suite runs on GitHub Actions (`.github/workflows/suite.yml`), on Linux and macOS,
on pull requests to `main` or a `release/x.y` (section 7) and on pushes to either. An implementer
runs only the tests of what it changes. Nobody runs the whole suite on a developer's machine.

A push to a pull request ends its older run. On `main` and a `release/x.y` a run that began goes on
to its end and one more waits; a later push takes the waiting one's place. **A commit without a run
of its own is unknown, not green.**

Only pushes to `main` save the mise and Rust caches, on macOS `macos-rust` alone. Two sets of builds
would compete for the repository's 10 GB. Other runs can still restore existing caches.

| Job | What it runs |
|---|---|
| `rust` | `cargo check --workspace --all-targets --features dev`, `cargo test --workspace --no-fail-fast`, the page's typecheck and vitest, the tests of the client's bundled documents |
| `product` | The isolated release, the product-path case on it, and its installer (`packaging/test/run.sh`) |
| `pages` | The Playwright specs on Chromium and WebKit, in shards, each a share of the tests (`fullyParallel`) |
| `macos-rust` | On macOS: `cargo test`, the client's own `cargo test`, the isolated release and the product-path case |
| `macos-webkit` | On macOS: the Playwright specs on WebKit |
| `macos-chromium` | On macOS: the Playwright specs on Chromium, on pushes and manual runs only |
| `macos-*-again` | The steps of `macos-*`, on a machine asked for once more; only when GitHub gave that part none (below). `no-machine-*`, a short job on Linux, finds that out, and `no-machine-*-again` the same of `macos-*-again` |
| `result` | The page tests' reports of all shards and systems merged (it fails when one is missing), and one answer for the jobs that were to run: on a draft, those of Linux |
| `whole-suite` | **The one check to read before a merge.** Green only when every job above ran and passed, on both systems; of each part on macOS, the one of its two jobs that got a machine. It fails on a draft, a fork and a cancelled run, and when any other job was skipped, but for `macos-chromium` on a pull request |

On both systems, the [acceptance machine](accept-ec2.md)'s own offline tests
(`accept_machine`, feature `rig-tests`) run only when its `tests/accept/machine/` directory,
`tests/accept_machine.rs`, the sidecar's `Cargo.toml`, `mise.toml` or `suite.yml` changes.
CI compares the tested merge to the PR base, or the pushed tree to the previous tip of
the same branch. It includes these tests on manual runs and whenever the comparison fails, as at
the first push of a branch.

The macOS half is there because the product is used on a Mac: a caller's process, the process
tests and WebKit are the system's own. Its parts run at the same time, so a run takes as long as its
longest part: as one job it took about an hour for a pull request and an hour and a half for a push.
GitHub does not always have a machine to give: a job that gets none in 15 minutes is ended. On
2026-12-26 this half was two jobs, in 10 of 20 runs one of them got no machine and nothing asked for
a second, so they were made one; now each part asks a second time for itself. An account has 5 macOS
jobs at once in all its repositories: a pull request takes two, a push or a manual run three, a
draft none. **Open a pull request as a draft, and mark it ready when the work is done**: a push to a
ready one takes two macOS jobs each time.
A pull request from a fork runs nothing: whoever takes it reads it first and pushes it to a branch
here. A new target or an edit of the text gives a pull request no run. The perf suite
(`perf/perf.config.ts`) is not in CI.

**A machine is asked for once more; no test is run again.** Each part P (`rust`, `webkit`,
`chromium`) has its own chain, `macos-P`, `no-machine-P`, `macos-P-again`, `no-machine-P-again`: one
that waits for its second machine holds up no other. The first step of `macos-P` writes the output
`began`. What follows is decided by it, not by the word GitHub has for the result:

| `needs.macos-P.result` | `began` | What it was | What follows |
|---|---|---|---|
| `success` | there | It passed | `macos-P-again` is skipped |
| `failure` | there or not | A step failed, or the machine was lost | Red; `macos-P-again` is skipped |
| `skipped` | not there | A draft, a fork; for Chromium, any pull request | `macos-P-again` is skipped |
| any other (`cancelled`, `abandoned`) | there | It began and was stopped, by its limit for one | Red; `macos-P-again` is skipped |
| any other | not there | No machine, or a job that was killed before it handed `began` on | `no-machine-P` reads GitHub's record of the job. It proves that there was no machine: `macos-P-again` runs. Else: red, and `macos-P-again` is skipped |

A job that got no machine has had the result `abandoned`, which GitHub does not document, and no
outputs. The record is read because a missing `began` is no proof: a job's outputs are evaluated
"on the runner at the end of each job"
([GitHub](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#jobsjob_idoutputs)),
and a job that is stopped and has not finished five minutes later is killed
([GitHub](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-cancellation)).

The record proves it only when it is final and whole: the full list of this attempt's jobs, with one
of that name, `status` `completed`, `conclusion` `cancelled`, `runner_id` the number 0 and `steps` an
empty list. That is how GitHub recorded such jobs on 2026-12-26. A job still in the queue showed a
`runner_id` of 0 as well, or null, so those two fields alone prove nothing. The record is read up to
six times, 15 seconds apart. A field that is missing, a contradiction, two jobs of the name or a
record that stays unfinished is no proof. Only the `no-machine` jobs may read the runs
(`actions: read`), and they check nothing out; `result` has their verdicts and asks GitHub nothing.

When a part got no machine twice the run is red, and the first lines of `result`'s summary, and an
error on the run's page, say so for each such part: `no macOS machine was given for macos-webkit, no
test failed`, and which job to start again (or, when another job did not pass, that none of that
part's tests ran). When it is not proven, the line gives the reason. When `macos-P-again` passed,
`macos-P` stays cancelled in the list of jobs and GitHub shows the run as failed: `whole-suite` is
what counts.

**A part that got no machine twice is started again, alone.** None of its tests ran, so this is no
second try of a test. Whoever waits for the run looks that `result` says that no test failed, and
starts the part's first job, `macos-P`: `gh run rerun --job DATABASE_ID`, with the id from
`gh run view ID --json jobs --jq '.jobs[] | {name, databaseId}'`. The jobs that hang on it come
along: its second ask, `result` and `whole-suite`. Never `gh run rerun ID --failed`: GitHub counts a
first job without a machine as failed also when the part's second passed, and would run that part's
tests again. A run started again keeps its commit and its concurrency group: an old one would cancel
the newer run of its pull request, and on `main` or a `release/x.y` take the place of a run that
waits. So a part is started again only in the newest run of its pull request or branch, for its
present head, and while no other run of it is under way or waiting; an older run is left as it is.
Several such parts are started one after the other, each when the run has ended and after another
look at all this, and none once a test has failed. It needs the page tests' reports of the first
attempt, which are kept 3 days: after that a new run is needed.

**Merge only when green, and only what the user said yes to** (README section 5.6). This
repository's own steps:

1. Open the pull request as a draft. When the work is done, take `main` in (for a `release/x.y`,
   that branch and never `main`) and mark it ready.
2. Ask with a merge gate for that commit and that target once `whole-suite` is green in its last run.
3. After the yes, request the merge. On "merge now", look that the pull request still goes to that
   target, then `gh pr merge --merge --match-head-commit SHA`, which merges nothing but that commit.

It is merged as it is, also when the target has moved. The target is taken in again only for a
conflict, and the user is then asked again.

A pull request that gets another target, by hand or from GitHub when its base is deleted, is a new
line with a new gate. Before the gate it needs a run for that target, also when GitHub still shows
the old green: close it and open it again, or push.

Who wants the same commit tested with a newer `main`, which no merge asks for, closes the pull
request and opens it again, then looks that the parents of `refs/pull/N/merge` are the newest `main`
and the head. That this makes a new test merge was seen, GitHub does not promise it. Draft and back
runs the suite too, but on the old one:
[GitHub makes another](https://github.blog/changelog/2026-02-19-changes-to-test-merge-commit-generation-for-pull-requests/)
only after a push to the branch, when the merge base changes, or when the old one is over 12 hours old.

A change under `.github/` or `packaging/` has a security review, and its gate says what it changes
in what is checked and in the jobs' rights: whoever changes the workflow changes what the check
means.

**GitHub holds the check** for `main` and `release/**`, by a ruleset nobody bypasses: only a pull
request, by a merge commit, with a green `whole-suite` from GitHub Actions; no approval counted, no
push forced. No other job is asked for: GitHub takes a skipped check for a passed one, and a draft's
`result` is green. A new `release/x.y` is pushed without it (not tried yet). The merge deletes the
head branch. An older protection of `main` also keeps it from being deleted and lists who may push to
it, which holds for the merge of a pull request too: the owner alone.

A branch need not be up to date with its base: each merge before it would make a new commit to ask
the user for. So two changes git joins by itself are first tested together by the run on the push.

**When that run is red**, the team whose merge it was finds the cause at once and reads every
failure in the log. Other merges go on only when it is shown that the fault is a test's own, with no
part of the merged change and no fault of the product: the mend then follows in a small pull request
of its own. While the cause is not known, or it is the product's, nothing else is merged until it is
mended or the merge is taken back (the user, 2027-01-02).

Agents have the owner's sign-in, which can change these settings, push a tag and delete a
`release/` branch. And GitHub does not know whether the user said yes.

**The seven tests macOS in CI skips.** GitHub's macOS runs with SIP off, so a system program's
environment is not withheld there. The seven tests about a withheld one are skipped on it, by
exact name, in `macos-rust`'s step; on Linux they run. Before each merge into `main` or a
`release/x.y` the team that wants it runs them on a Mac with SIP on, on the very commit to merge, and
puts the result in the merge request's thread:

```sh
cargo test -p workriver-sidecar -p workriver --lib --test process --no-fail-fast -- --exact \
  process::tests::one_variable_has_four_answers \
  t1_a_child_in_a_session_of_its_own_with_no_marker_is_ended_by_the_tree \
  t4_a_close_after_the_harness_was_reaped_goes_by_the_markers_alone \
  t6_a_close_while_the_leader_is_held_ties_by_the_session_not_the_parent v1 w2 w4
```

*Not built*, the better way: the fixture itself tries, with a process of its own and not with the
reader under test, whether this system withholds an environment, and a case that needs it says
"this system withholds nothing" where it does not; what those seven check besides is split into
cases of their own, which then run everywhere.

Classify tests by level (unit, integration or end-to-end) and by what they check
(a correct result or a performance target such as completing within a given time).
These are separate from the CI jobs above (the user, 2026-12-09 and 14).

**Correctness tests must pass on fast and slow machines alike** (the user,
2026-12-14). Use the product step's deadline plus a small margin. Fail as soon
as the product reports failure. Where a step has no deadline of its own, use
only the outer limit of the whole test. See [sidecar.md](sidecar.md) 14.1.1
for the limits in the close tests.

**The client's window tests are not in CI** (`frontend/desktop/src-tauri/tests/window.rs` and
`terminal.rs`): they drive the packaged application's window. Who changes the client runs them on
a Mac ([client.md](client.md) section 4). Its other tests are steps of `rust` and `macos-rust`.

**The deadlines of a close, in real time.** One test holds a close to its 3 s and 5 s on the
machine's own clock, with a real harness (`host::tests::in_real_time_a_close_on_a_slow_table_keeps_its_deadlines`,
macOS). A machine that stalls across a deadline makes it red though the close is right, so it is
not in the suite: `macos-rust` runs it in a step of its own. What a close does and says is tested
without the machine's clock (`process/tests.rs`).

**A test that fails now and then.** In CI, and only there, a failed page test is run once more
(Playwright's `retries`). One that passes then is flaky: the run stays green, `result` names it
in its summary and in a warning, and its trace is in the report. The manager records each as
something to cure. What fails twice fails the run, and a run is not started again to turn it
green. The Rust tests are not run again. The product path is run once more in the same way, but
`result` does not have its report: **look for the word "flaky" in the summaries of `product` and
`macos-rust` (or `macos-rust-again`)**, on a green run too.
For each fix, identify and remove the cause (the user, 2026-12-13). A retry,
a longer timeout, an added wait or a weaker assertion does not count as a fix.

After the page and development build, `bash crates/workriver/tests/product.sh`
builds `workriver` in its own empty target with no default features. `no-dev-code.sh` beside it
then checks the development symbols as a control, the product's dependency tree and
the unstripped file's symbols and strings. `product.sh` runs that file by absolute path.
The internal restart case supplies a scripted Claude program and a worker
claim through the owners' functions. It sets the password on a pseudo-terminal
and uses the page API for sign-in, project creation, delegation and the agents'
states. With a path as argument it leaves the checked file there: the `product` job then runs the
product-path case on it, on Linux in the image below (product-path.md section 7).

`packaging/test/run.sh PROGRAM` installs that file as a user does, on two containers with systemd:
the always-on machine, and one that joins it over ssh. It holds what the installer refuses, the
restart of a machine and of a service, the upgrade, and an agent that is back after it and was sent
no TERM (its control: a unit without `KillSignal=SIGKILL`). It also holds the question before the
format of the data changes, with the copy that the printed commands make, which commits
`release.yml` builds (`commit.sh`), and the text a run ends with (`pack.sh`). It needs docker and
`jq` and nothing else, so it also runs on a Mac with a program built for Linux. Its image has the
Ubuntu of the job's `runs-on`.

On Linux the Playwright specs and the product-path case run in one image,
`.github/e2e/Dockerfile`: Playwright's own image, pinned by version and
digest, with the fonts GitHub's runner has beside it. `.github/e2e/image.sh TAG` builds it. It
refuses a base without a full digest and one whose Playwright, by its tag or by the image's own
record, is not the lockfile's. A new Playwright is three changes together: `pnpm-lock.yaml`, the tag,
and the digest of the index of all architectures; a new Ubuntu release also the job's
`runs-on`, since the daemon is built on the runner. A spec judges the page's
rule and not one font's widths: what fits by a pixel in one font is cut in another.

Reading a run with `gh`:

- One look at one run at most every three minutes, `gh run view <id>`; never `gh run watch` and
  never a loop. All agents and tools of the account share 5,000 API requests an hour, and a watch
  has used them up. Read a failed log once, into a file.
- `gh pr checks <number>` gives a pull request's jobs; `whole-suite` is the answer.
  `gh run list --workflow suite.yml --branch <branch>` gives the runs and their ids.
- `gh run view <id>` gives each job's result and its summary as a notice. For Rust: the totals
  (each test's own line counted: passed, failed, ignored), each failed test and each target whose
  tests failed by name (a target that did not build is not named there: read `--log-failed`).
  For the page tests, in `result`: the totals, each failed and each flaky test, with its browser
  and system. `gh run view <id> --log-failed` gives the failed steps' output.
- The page tests' report, with the traces of what was run again and the failed tests'
  attachments: `gh run download <id> -n pages-report -D <dir>`, then
  `pnpm exec playwright show-report <dir>`. The other jobs' whole output:
  `-n rust-output`, `macos-rust-output` (or `macos-rust-again-output`), `product-output`.

## 7. Branches and releases

**Branches.** `main` is the one long-lived branch. It changes only by pull request, and a merge is
not a release. Work is done on `feat/`, `fix/` and `chore/` branches, one for each pull request,
deleted after the merge. A `spike/` branch is never merged, and is deleted when done. A `release/x.y`
is there only while a version is mended apart from `main` (below).

**The number.** On `main`, `version` in the root `Cargo.toml` is the next release's, higher than
every tag. A tag uses its number up from the moment it is pushed. If `main`'s is not higher already,
it then goes to the next last number (0.3.1), or to the next middle one (0.4.0) when `main` holds a
change of the database that the release has not. The next pull request that is not ready yet raises
it, or one of its own if there is none; one that is ready goes in as it is. A pull request that
changes the database raises the middle number, unless that is done since the last release.
`cargo check` writes the number to `Cargo.lock`: the builds are `--locked`.

**Before the first release** the user turns on Enable release immutability, in the repository's
settings under Releases: it holds for later releases only, and without it a published package can be
exchanged. `gh api repos/OWNER/REPO/immutable-releases` must say `"enabled":true`.

A release is made only on the user's word. Its page, and the address in the command that installs
it, are there only when the user presses Publish. The package itself can be had before: anyone
signed in to GitHub can download a run's artifacts for the one day they are kept (a trial's: seven).

1. Choose the commit: one of `main` whose own run has a green `whole-suite` (section 6), whose
   number has no tag, and which has `packaging/commit.sh`: GitHub takes the workflow of the tagged
   commit, and an older one refuses nothing. The one exception is a mend of 0.2.1, looked at by hand
   (below). What is merged after the commit does not disturb the release.
2. Ask with a gate that names the commit, that run, the number, what is new, and whether the
   database or the sidecar's protocol changes. If the database does, the gate says what the
   installer will: the older version cannot open the data then, and the only way back is a copy made
   before, which loses all that is recorded after it.
3. After the yes, tag the commit and push the tag: `git tag v0.3.0 <commit>`,
   `git push origin v0.3.0`.
4. `.github/workflows/release.yml` refuses a tag that is not `v` and that version, a commit without
   a green `whole-suite` of its own, and one whose installer does not ask before the format of the
   data changes (`packaging/commit.sh`). It builds the page and the three programs, checks them, and
   leaves a draft with `workriver-0.3.0.tar.gz` and the text of the release: the command that
   installs it, and whether the sidecar's protocol differs from that of the release published last.
5. The user reads the draft and presses Publish. Until then the command in it does not work. A
   release marked as a pre-release is not `releases/latest`, so `workriver-install` does not take it,
   and stops when there is no other.

**A `release/x.y`** is made in two cases only:

- *A released version needs a mend, and `main` holds what must not go out with it.* The branch is
  cut from the tag, and the mend takes the next last number. If `main` has that very number, the
  pull request that brings the mend to `main` raises it.
- *The commit chosen for a release needs a mend, and `main` has gone on.* The branch is cut from
  that commit. The number stays, as no tag has it.

The mend is merged into `main` first. Then a pull request from a branch that starts at the
`release/x.y` brings a copy of it, and nothing else but the number. If the fault is not in `main` any
more, that pull request says so. The checks, the gate and the steps above are the same, with the tag
on the `release/x.y`. `main` is never taken into it, and no change of the database goes on it: the
next number of the schema is taken on `main`, and the same number with another content would break
data for good. The branch is deleted after Publish and once its lines are closed, both.

The first mend of 0.2.1 also brings the `suite.yml` of `main`: GitHub reads the workflow of the
commit itself, and the one of 0.2.1 knows only `next` and `main`, so nothing would run. Its
`release.yml` refuses no commit either: for a mend of 0.2.1 the teamlead looks by hand that the
commit, its green run, the tag and the draft belong together.

A pull request that changes the workflow or `packaging/` builds the package too, once it is marked
ready, and makes no release; the package is the artifact `package` of its run.

When a tag's run failed, the same workflow can be run again for the same tag and commit without a
new yes. Deleting a draft (an upload that failed leaves one without its package) and then its tag
needs the user's yes. A tag on another commit or with another number is another release, from step 1
with a gate of its own: with `main`'s number if that has gone up by then, or on a `release/x.y`. The
run makes no draft when the tag is another commit by then, or has a draft or a release already. A
published version is never used again.

**A trial** is a package made from a commit of `main`, to install and work with before there is a
release. It makes no tag and no release. Like a release it is made only on the user's word.

1. Find the newest candidate, and say which commit it is and what `main` has beyond it:
   `gh run list --workflow suite.yml --branch main --event push --status success --limit 1 --json headSha`.
   It asks for a run that is green as a whole, so it can miss a commit whose `whole-suite` is green.
   The run of step 3 decides.
2. Ask with a gate that names the commit, what is new, and whether the database or the sidecar's
   protocol changes.
3. After the yes: `gh workflow run release.yml --ref main -f commit=SHA`, with the full id. It
   refuses what it refuses for a release, a commit that had no run of its own on `main`, and a
   number that is tagged.
4. The run's page prints the command that installs it. It needs `gh`, signed in.

Its version is `0.3.0-main.12.g4512a80b`: the number of `main`, the run's number and the commit. A
package that a pull request builds has `pr` in the place of `main`. Nothing removes old versions,
about 100 MB each. Any folder in `~/workriver` may be deleted by hand but the one that
`readlink ~/workriver/bin` names and the one to go back to.

`packaging/build.sh VERSION` writes that version into `Cargo.toml` and `Cargo.lock` and builds the
program for the machine it runs on, `packaging/pack.sh` makes the package. The Linux programs are
linked in AlmaLinux 8, so they run on glibc 2.28 and newer. Not linked statically with musl: there
the allocator was 15 to 20 times slower under four threads.
