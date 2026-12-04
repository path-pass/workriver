# next, revision 3.5: a request's path, reactions, the division of the code

The main document is [README.md](README.md).

- **FIXED NOW**: sections 1, 2 and 4 for what N1 builds (`workriver-store`,
  `workriver-unit`, `workriver-chat`, and the modules `access`, `projects`, `work`,
  `merges`, `inputs`, the local API, the command line).
- **DIRECTION**: section 4 for the other modules; section 3 (what of the present code is
  material). The division itself is **[two-way]**: moving code between modules is cheap. The
  one-way doors are the rules of section 4.1 and the boundary of section 4.5 (the user's
  decisions 67 and 70: storage behind ports, SQLite one backend, a second able to stand
  beside it).

## 1. A request's path

```text
command line / page / sidecar / peer
   │  HTTP, or a WebSocket on it (127.0.0.1)
   ▼
entry: token → principal
   ▼
the owning module: authorize(principal, action, object) and the state check,
                   in the unit of work that writes
   ▼
the module's storage port (section 4.5), a trait the backend implements
   ▼
the module's SQLite adapter, the only code of the module with SQL
   ▼
store: the one write connection — a session for this transaction, the changes,
       the check, the packet — commit
   ▼
change notices → each module's reactions (section 2)
               → sync: push, or tell the page machine "changed"
               → page service: tell the page what changed
```

Reads go through the owning module's read functions, which call its port with a view; the
SQLite adapter uses read-only connections.

## 2. Reactions **[one-way]** as a principle

"A row changed, so something is to be done" is written one way.

1. **A reaction reads the present state and brings the world in line with it.** It is not
   "on this event, do that". The change notice only says where to look.
2. So a reaction can run at any time and any number of times: after a local write, after a
   received packet, after a whole content, at the daemon's start. Running it again changes
   nothing.
3. **Rows that arrive as history trigger nothing by arriving.** While a backlog or a whole
   content of the project stream is being applied, the reactions that depend on the project
   stream wait (the arrival of an input, starting a team from a delegation); when the machine is
   in step they run once against what is there now. Reactions on the machine's own work do
   not wait.
4. A reaction that writes uses its own module's write, in its own unit of work, in its own
   stream. **One that wants something done by an agent writes the thing as a row and
   stops there**: no reaction calls a sidecar and waits, and none has a second step that
   acts on what a first one read. The thing arrives as a delivery; the agent's sidecar
   takes it when it fits and carries it out; the outcome comes back as a notice
   ([delivery.md](delivery.md); [runtime.md](runtime.md) section 12.1).
5. **The principal of a reaction is "workriver itself"**, with its own rows in the
   permission inventory ([permissions.md](permissions.md) section 7.3). It borrows nobody's
   rights.
6. What waits is a row, not memory: a thing that has not arrived is "mine, without a row
   of mine"; a thing sent to an agent that waits is a `delivery` row `waiting`, **in the
   database and nowhere else** (no queue in the daemon's memory, none in the sidecar). **The same holds for an
   effect outside the database**: a process to spawn is "an agent row `starting` with no
   spawn made for it"; an agent to close is "not `closed`, in a team that is `stopped`".
   What a write returns to its caller (the teamlead it claimed, the agents it found) only
   says where to look, like a change notice; a reaction run again after that return was
   lost finds the same work in the rows. `work` finds what follows from a team's state.
   `agents` finds what follows from an agent's row.
7. **A pass treats each target on its own.** A reaction that goes over several rows (the
   claims to spawn, the things that arrived, the agents to remind) decides for each from that row as
   read in the unit that acts on it, never from the list. A fault or a refusal for one is
   logged and leaves that one for the next run; the others are still done. Two runs of a
   reaction cannot act twice on an agent: each only writes a row in a unit that
   reads what it needs; a delivery is handed once (its `handed` is committed before it is
   given) and its sidecar acts once per action id ([runtime.md](runtime.md) section 12.1). **`agents`' own reactions never run twice
   at once**: they are the pass of the daemon's one consumer, which takes "rows changed"
   from the daemon's one queue (12.1 item 4). **No reaction looks for an idle agent to hand a delivery, or walks
   waiting messages**: which delivery an agent gets is decided when its sidecar takes
   ([delivery.md](delivery.md) section 2).

| Module | Looks at | Does |
|---|---|---|
| `work` | **With project state current**, also at the daemon's start: an intent delegated to this machine with no team, or with `start_try` above `team.tried` (and, when the user closed the teamlead, which the close row of its present generation says, the user's first, `human_try` above its `closed_try`). **Not while a close of the teamlead is owed or its row is `lost`: then nothing, and `tried` is left** ([runtime.md](runtime.md) section 12.4) | Writes `team`; writes the teamlead's row `starting` (the launch's claim) through `agents`, in the same unit. **It spawns nothing: the claim is found by `agents`** (below). While the teamlead's row is already `starting` it only takes `tried` up: no second claim |
| | **With project state current**: a live team whose intent is abandoned, or is no longer in P | `team.stopped`, and nothing else in that unit |
| | Also at the daemon's start, with no condition on project state: a `stopped` team with an agent that is not `closed` | Asks `agents` to close each; writes nothing. Run again it names only those still not closed |
| | A finished team whose teamlead is idle, has no request pending and has no delivery waiting or in progress | Closes the teamlead |
| | A gate whose predecessors are all delivered, its intent delegated here and its team `working` | Makes it wait and posts to the user |
| `inputs` | **With project state current and settled**: gate answers and sweeps that name this side and have no receipt | Takes them up in `ord` ([inputs.md](inputs.md) 1.6) |
| | The approvals of an agent that closed or changed generation | Marks them gone |
| `workriver-chat` | Messages of another stream in a channel this machine orders, with no order row | Writes the order row, in `ord` order |
| `delivery` | **Arrival.** With project state current and settled: a message, an answer, a stop or a close written in P that names this side and has no delivery row, in `ord`. With no condition: a message of a machine stream that names this side and has none | Gives it its row and its arrival number, one unit each: `waiting`, `unclaimed`, `moot` or `taken_back`; for a close that row, which is all that says it arrived, and the end of what waits for that agent ([delivery.md](delivery.md) section 4.1). It asks nothing about any agent's state |
| | A role that got a holder with `unclaimed` messages; a holder closed or replaced with role messages still `waiting`; a waiting answer or stop whose request or turn ended; a take-back on something that still waits ("rows changed" of a table of things: the things with `void_at` set, by their partial index) | Rows 3, 9, 4 and 8 of delivery.md, each in the unit that records the fact it follows from |
| `agents` | A delivery that became `waiting` for an agent whose sidecar is bound (the consumer, after the unit) | Sends `more`. Nothing is written |
| | A `take` from a bound sidecar (the consumer) | Asks `delivery` to hand at most one that fits, in one unit; sends `ask` after the commit (12.1 item 3) |
| | A `hello` that binds (the consumer) | In S1's unit a waiting close of that generation is handed; after it, `owed`: what was handed to that generation and has not ended, close first, to that agent's connection alone |
| | An agent row `starting` for a generation for which the consumer has spawned none in its life (no child held, exit kept or spawn under way). Its team, if any, is not `stopped`; no close of that generation arrived (its close row on the keeper's side; the consumer's pass) | Issues the tokens and, after the unit commits, starts the sidecar child (12.1 item 5). After a daemon restart it observes first (12.2) |
| | For a row `starting`, the first report after `owed` that the harness is up; a spawn error, `state stopped` or the present child's exit before that report | Completes or fails the launch (X11). A teamlead's success moves only a `starting` team to `working`. A teamlead's failure makes a `starting` team `failed`; a `working` team stays `working` and keeps the reason |
| | A generation observed known dead (the consumer) | Has `delivery` settle from the agent's file what was handed to it (row 17; a file that cannot be read: `unknown`). A close of it that waits: `handed` is committed first, the daemon's own hand (row 18). Then, for a close of it that is `handed`: starts the marker sweep once under the close's action id; on `Swept`, only while the close the sweep's action id names is still handed to that generation, reads the row again and writes `closed` with its outcome, and the close takes effect (row 18a); an end that names no such close changes nothing. While death is unknown the close stays as it is |
| | A manager or teamlead whose row is `stopped` (known dead; never `lost`), for which no close has arrived and whose handed deliveries are settled | Recovers it unless its last launch failed; X10 leaves that to start-again |
| | An agent recorded as running, at the daemon's start and when its connection ends (the consumer) | Observes: `stopped` when known dead, `lost` when not known, nothing when alive ([runtime.md](runtime.md) section 12.2) |
| | A sidecar's notices (the daemon's one consumer, from its one queue, each connection's in the order they arrive; never the connection's thread) | Writes `agent`, `machine_harness`, each notice as far as [runtime.md](runtime.md) section 12.3 lets it; gives approvals to `inputs`; gives every report about an action to `delivery`, which writes the state and asks chat for a turn's `reply` |
| | This machine's harnesses, at the daemon's start | Writes `machine_harness` |
| `sync` | New packets | Pushes, or sends "changed" |
| | A higher page machine seen in a `hello` or an applied `hub` row | Remembers it first; stops this machine's page service if it was serving |
| page service | Any change | Tells subscribed pages |

Every reaction, its target, the state it needs and what it may write is a row of
[permissions.md](permissions.md) section 7.3. "Project state is current" is one predicate
([inputs.md](inputs.md) section 1.6); it holds back the arrival of an input and starting a team
from a delegation, and nothing else.

## 3. The present code: material, and what goes (direction)

Redo it thoroughly: no old structure is kept to save old code, no old mechanism runs beside
a new one. "Material" means the reasoning or content still holds and may be carried into the
new structure; where it does not fit, it is rewritten.

**Material**

| Present path | For |
|---|---|
| `crates/workriver-scan/` (the whole crate) | As it is |
| `crates/workriver/src/runtime/acp/host/{mod,close,instance}.rs`, `journal/reader.rs`'s paging | The sidecar: holding the process, the `WNOWAIT` close, the instance directory and lock, bounded paging |
| `runtime/acp/codex/` | The sidecar's Codex adapter |
| `server/hosted/leftovers.rs`, the marker scan and signals of `common/process.rs` | Leftover processes |
| `crates/workriver/tests/hosted.rs`, `tests/__fixtures__/hosted_app_server.rs` | The sidecar protocol's tests |
| `runtime/ssh.rs`'s back-off and wake detection | The connection |
| `server/delivery/quote.rs` | **Not carried over as it is.** Only its removal of characters that hide text or reverse its display order is material, for the one form a message is given in ([chat.md](chat.md) section 3.2). Its quote marks, its folding into one line and its replacing of quote characters go |
| **`server/delivery/reminders.rs`** | **The idle reminders** ([runtime.md](runtime.md) section 6): its reasoning and thresholds. Revision 2 was wrong to retire it |
| `workriver-core/src/work/{tasks,findings,gates}.rs`, `access/blind.rs` | The rules themselves, rewritten over tables |
| `server/files/{store,target}.rs` | Attachments on disk |
| `server/http/{guard,assets,error,drain}.rs`, `access/auth.rs` | The entry and the page service |
| `server/machines/metrics/`, the page's load views | The machine load module, kept as a module of its own |
| `server/http/page_load.rs`, `api/initial-requests.ts`, `common/diagnostics/`, `workriver perf` | The page performance log ([perf.md](perf.md) section 5) |
| `cli/{client,guide}.rs`, `skills/`'s structure | The command line's client and embedded guides |
| `frontend/web/src/{ui,content,lib,i18n,theme.ts}`, `code/`, `attachments/`, `session/` | As they are, with new read calls |
| `frontend/web/src/work/{Activity,Nodes,layout}.tsx`, `TaskDetail`, `Findings`, `GateForm` | The workflow and the task detail |
| `frontend/web/src/conversations/` (`Box`, the bubbles, `Step`) | Channels |

**Goes**

| Present path | Why |
|---|---|
| `workriver-core/src/records/`, `workriver-data/`, `ports/` | Tables and packets replace the event log. The present port (`WorkStore`: one for everything, in terms of events and the whole state) goes with it; the idea of a port does not: section 4.5 has one per owner |
| `runtime/herdr/`, `runtime/composite.rs`, `workriver-core/src/screens/`, `server/terminals/`, the page's terminal views | No Herdr, no terminal |
| `server/access/{caller,pins}.rs`, the process-chain rules, `runtime/acp/host/peer.rs`, `host.key` | Identity is the token |
| `runtime/follow.rs`, the tunnels and `publish` of `ssh.rs`, `machine_router`, `x-workriver-pid` | One connection; agents' commands stay on their machine |
| Workspaces, seats, units, the template library | Not in the new model |
| `server/app/` (`App` and its 51 fields, the poll, `progress.rs`'s merge reminder) | Rows and each module's reactions replace them. The merge reminder is workflow ([runtime.md](runtime.md) section 6) |
| `workriver ask`, threads of questions, discussions, ratings, `choices/` | Not in this version; chat is channels |
| `server/commands/`, the page's `commands/` | No "Run a command" |
| `work/chores.rs`, backlog findings, `skills/workriver-backlog-import/` | An agent asks the user by @; a finding not done is `deferred` |
| `server/views/cache.rs`'s whole-database snapshot, `/api/workspace` | Each view reads its own tables |
| `runtime/acp/journal.rs` (the JSONL journal) | The output log is a SQLite file |
| The spike `spikes/n1-proto` (branch `spike/n1-proto`) | Evidence for the rules of revision 3.1, not a base to build on: its code is not carried over |

## 4. The division

The rule: a crate where there is a clear outward interface **and** the code must not know
the other layers; a module otherwise. Each says what state it owns and who may call it.

### 4.1 The rules that are one-way doors

1. **Every piece of mutable state has one owner.** Other code uses the owner's functions; it
   does not read or write the owner's tables, files or memory.
2. **The store owns the mechanism, the domains own the tables.** A domain's SQLite adapter
   (section 4.5) registers its tables with the store: columns, key, the stream rule, per
   `schema_version`. The store checks and syncs from that registry and holds no business
   rule.
3. **Reads go through the owner too.** A module gets another's data from that module's read
   functions, not from a read connection of its own on the other's tables.
4. **Chat's tables are reachable only through the chat crate**: it exports no table name.
   Its port and the port's adapters are the crate's own; nobody outside implements it.
5. **One module settles approvals**: `inputs` owns `approval`. The agent
   runtime hands it the harness's events and does not write those rows.
5a. **One module writes a delivery's state**: `delivery` owns the `delivery` table. Nobody
   else writes it, and `delivery` writes it only by a row of
   [delivery.md](delivery.md) section 4: its one function that changes a state takes the
   row's number, and a test holds the table against the document.
6. **Storage is behind ports** (section 4.5; the user's decisions 67 and 70). An owner's
   logic depends on its own port only, and names no backend. `rusqlite`, SQL, the main
   database's table names and the store's API are seen only by the owners' `sqlite`
   submodules, by `sync`, and by `node` where the backend is put together. A unit of work
   crosses owners as an opaque handle. A second backend can be added beside SQLite without
   editing an owner's rules or a port's signature. (The rule is about the main database.
   The sidecar's output file, one SQLite file per agent, is `workriver-sidecar`'s own state
   behind that crate's writer and reader: [runtime.md](runtime.md) section 3.)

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
| `workriver-store` | The write rule must exist once and be unavoidable | The database file; `meta`, `packet`, `stream_progress` | Open, with the checks of [data.md](data.md) section 4 item 8; register a synced table's shape and, through `Schema::with_derived`, the local tables every whole-content apply empties, a step run at every open, after the migrations, that brings a part's local tables up to date (`Part::at_open`, data.md 5.5), and a derive step the store runs in every unit that changes synced rows (`Part::derive`, data.md 5.4); the content epoch, which only a whole content advances (`View::content_epoch`); `write(stream, f)` giving a `WriteTx`; a read handle; what each commit changed; build and apply an increment or a whole content; trim packets. **And the SQLite backend** over these: `Sqlite`, its unit, its view and its `on_commit` hook (section 4.5 item 3) | **Only** the `sqlite` submodules of the owners and of `workriver-chat`, `sync`, and `node` (section 4.5) |
| `workriver-unit` | Every owner's port and every backend must name the same unit of work, and a backend must not need another backend's crate | None | `Backend` with its `Unit` and `View`, `Side`, `Fault` (section 4.5); and the ids two crates name, one type each: `MachineId`, `AgentId`, `MessageId`, `ProjectId`, `IntentId` (parsed, never a bare string, so the chat crate and the binary need no conversion between them). No row, no query | Every owner's port and logic; every backend and adapter |
| `workriver-chat` | The user's decision: its own module, nobody touches its tables; it must not know tasks, agents or the page | Its three synced tables: `message`, `chat_order`, `chat_read` | [chat.md](chat.md) section 4, generic over the backend | The page service, the local API, `work`, `merges`, `inputs`, `delivery` |
| `workriver-sidecar` | Another process with one protocol; it must not know the main database | The instance directory, the output file, the harness child | The protocol's types; the `host` entry; a read-only reader of an output file | The binary's `host` entry; `agents` |
| `workriver-scan` | It exists and is independent | None | As today | The page's code view |

`workriver-unit` depends on nothing. `workriver-store` depends on `workriver-unit` and on no
other of ours. `workriver-chat` depends on `workriver-unit`, and on `workriver-store` in its
module `sqlite` alone. `workriver-sidecar` and `workriver-scan` depend on none of ours. The
binary depends on all five.

### 4.3 Modules of the binary `workriver`

| Module | State it owns | Outward | Called by |
|---|---|---|---|
| `access` | `token` | Token → principal (a blind worker from `agent.blind_task_id`, never from a task's state); `authorize` over the inventory of [permissions.md](permissions.md); builds chat's `Scope` and `Routing`; the one function that says what a blind worker may reach | The entry; every module's write and read |
| `projects` | `hub`, `machine`, `project`, `repository`, `project_machine`, `todo`, `route` | The project-level commands; reads for the sidebar and the machine page | The entry; `sync` (who the page machine is); `access` (the page machine, for a chat scope's `hub`) |
| `work` | `intent`, `team`, `line`, `task`, `task_dep`, `evidence`, `finding`, `note` (`commit_link` is not in N1) | One function per command; the reads of the workflow and a task's detail | The entry; its own reactions |
| `merges` | `merge_request`, `merge`, `merge_result` | Request, withdraw, result (the team's); queue, turn, return (the manager's; built, and not in the command line in this version); what a merge request shows | The entry; `work` (a team's finish) |
| `inputs` | `counter` (the inputs' `ord`), `gate_answer`, `gate_receipt`, `approval`, `approval_answer`, `agent_order`, `order_receipt` (a sweep's) | Write an input (taking its `ord`, and its order number for an answer, a stop and a close); request a take-back; the gate predicate; take up gate answers and sweeps in order; settle an approval from the runtime's events; for `delivery`: the answers, stops and closes that name a side, in `ord` | The entry; its own reactions; `agents`; `delivery` |
| `delivery` | `delivery`; `counter` (`arrival`); the local `delivery_seen` | **Everything sent to an agent** ([delivery.md](delivery.md)): arrival; the claim of a role's message; hand one to a `take`; write the state a report gives; settle a dead generation from its file; the failure notice (through chat's `post`); the reads the page needs (a thing's state, a waiting message's place and wait, an agent's hold); a teamlead's local stop and close. It names no harness and no connection | `agents` (the consumer); the entry (T15, T16; the page's reads); its own reactions |
| `brief` | None | Assembles a role's brief from the read functions of `work`, `merges`, `inputs`, `projects` and chat | The entry |
| `agents` | `agent`, `machine_harness`, `reminder`; the connections to sidecars; the sidecar children; the daemon's one queue of events and its one consumer, the only writer of what a sidecar says is so, with the dispatch as its step ([runtime.md](runtime.md) section 12.1) | Start, resume; the closes that arrived (the keeper's delivery rows); `owed`, `more` and `ask` to the agent's sidecar and applying its notices; an agent's facts for `work` (state, the close that arrived, whether its close is accounted for); read output; leftovers; the reminders | `work`, `inputs`, `delivery`, the entry (the sidecar's WebSocket; output reads), `metrics` |
| `sync` | `sync_state`; the sessions with peers; `meta.seen_hub_n`, `seen_hub_machine` | The page machine's pull and push; a peer's answers; the page machine number and what `workriver serve` checks | The entry (`/api/peer`), `link`, the user's commands |
| `link` | The ssh children | Open the connection to a machine; open a fetch channel | `sync`; the entry's fetches |
| `metrics` | Its own sample files | Sampling, alerts, history | The entry |
| `views` (N4; [page.md](page.md) 21.2) | None | What one view of the page reads from several owners, assembled in one read view from their read functions: the left column with its counts, a page of a conversation with its states and names, "needs you", an agent's line with what waits, a line's diff. The five words of [inputs.md](inputs.md) 1.2 are one function here | The entry |
| `files` (N4) | `attachment`; the bytes on disk | Attach in a post's unit; an attachment's row and bytes by its message's right | The entry |
| `http` | The listening port; sign-in sessions; the change stream's subscribers | The routes; the static page | — |
| `cli` | None | The command tree; calls the local API; prints. **`merge queue`, `merge turn` and `merge return` are not in the tree, in its help or in the embedded guides in this version** (the user's decision of 2026-12-02): their code in `cli` is commented out, not removed, and the local API routes stay | — |
| `node` | None | Assembly only: opens the store, wires the modules, starts them | `main` |

- `cli` speaks only through the local API (the `host`, `node`, `link` and `fetch` entries
  excepted).
- `node` assembles and holds no business decision and no recovery logic.
- A route handler does three things: takes the parameters, calls one module function, turns
  the result into an answer.
- `brief` is a module of its own so that no domain module grows into "everything else".
- **`task assign --new`** ([permissions.md](permissions.md) T6a) is one function of `work`
  that writes two owners' rows in one unit: it calls `agents`' claim of a worker, the same
  one `agent start` calls, given the task the worker is made for, and then writes the
  task's agent and its message. `agents` writes `blind_task_id` with the row and has no
  function that changes it.
- `access` reads `projects` for the page machine when it builds a chat scope, and every
  command of `work` and `merges` builds one. So each of them needs a `hub` row here, also
  one that posts nothing; without it the command is refused ("no page machine is on record
  here"). That does not arise in use: a project's rows come with the stream that carries
  the `hub` row.
- `node` is given its agent runtime by its caller and has no default. N1's stand-in
  ([README.md](README.md) section 9.1) is compiled for tests only, behind a cargo feature
  the test targets turn on.
- Each module that owns tables has the shape `mod.rs` (the outward functions and rules,
  generic over the backend), `store.rs` (its port and its change notice) and `sqlite.rs`
  (the port implemented for the SQLite backend); section 4.5. `work` and `merges` add
  `posts.rs`: their `Posts` written through the chat crate. `sync` has no port: it is the
  SQLite backend's own. `link` has no port either, and is no backend's: it is the transport
  between machines, which the entry's fetches use whatever the database is. `node` is the
  one place that names a backend, and hands it to the modules.

### 4.4 The page (direction, N4)

`app/`, `api/`, `projects/` (the sidebar), `intents/` (the workflow, a task's detail),
`chat/`, `agents/` (output, state, leftovers), `code/`, `attachments/`, `machines/`,
`session/`, `content/`, `ui/`, `i18n/`. `app/` → domains → `content/`, `ui/`, `lib/`; only
`api/` talks. Each view reads its own calls, in pages; the change stream says what changed
and the page re-reads only that.

**Until the cutover the new page is `frontend/web/src/next/`**, in the same package as the
old one, with an entry of its own; what both use (`ui/`, `content/`, `lib/`, `i18n/`,
`attachments/`, `session/`) is one copy. At the cutover the old folders go and `src/next/*`
moves up one level ([page.md](page.md) 21.4). **The desktop client is `frontend/desktop/`**,
a Tauri 2 application in a Cargo workspace of its own: the repository's workspace does not
build it, and it depends on none of the crates of 4.2 ([client.md](client.md)).

### 4.5 Storage behind ports **[one-way]** (the user's decisions 67 and 70)

The user's words: «按adapter模式做。 我想的是以后更容易拓展到cloud，那时候用一个共同的aurora，然后把同步机制扔掉就行了»
(Do it in the adapter pattern. Later it extends to the cloud more easily: then one shared
Aurora is used and the sync mechanism is simply thrown away.) On what is thrown away:
«页面机器拉取并同步各个机器的sqllite-》相当于手写分布式的这部分» (the page machine pulling and
syncing each machine's SQLite: the hand-written distributed part). And, deciding between
traits and concrete types (decision 70): «我考虑的是sqlite和云原生两种模式同时存在» (SQLite
and a cloud-native mode exist at the same time).

**The boundary, which is the one-way door:**

- **What an owner's logic may not see**: `rusqlite`, SQL, a table or a column, the store's
  API, a connection; a stream, a packet, a watermark, `owner`; the exchange between
  machines; the name of any backend.
- **Two backends can stand in one codebase.** A second one is added by writing its unit of
  work and one implementation of each port, and by editing `node`. No owner's rule and no
  port's signature is edited for it, and SQLite stays beside it.

The Rust below is how N1 holds that boundary. The shapes that are costly to change once N1
is built on them are marked; the rest is two-way. Only the SQLite backend is designed.

**1. One port per owner.** Each owner of tables (`access`, `projects`, `work`, `merges`,
`inputs`, `agents`, and the chat crate) defines its own storage port: a trait whose methods
are that owner's reads and writes, in that owner's terms (`task(id)`, `put_finding(…)`,
`next_ord()`, `receipt_of(input)`). The owner's rules, state checks and reactions call the
port and nothing else of storage. There is no shared port, no generic layer of rows, queries
or key-value, and no port that serves two owners: rule 1 of 4.1 holds for ports as for
tables. (`counter` holds the inputs' `ord` and nothing else, so it is `inputs`'.)

**2. A port is a trait on the backend, implemented once per backend.**
`trait InputsStore: Backend` (item 3). For SQLite the implementation is
`impl InputsStore for Sqlite` in `inputs/sqlite.rs` (a folder when it grows; in the chat
crate, its module `sqlite`); the orphan rule allows it there, since the trait is the
owner's. That file is the owner's adapter and the only code of the owner that names
`rusqlite`, SQL, a table or a column, the store's `Schema`/`Table`/`Version`, `WriteTx`,
`ReadHandle`, or anything of the store's stream API. It creates and registers the owner's
tables (rule 2 of 4.1) and writes its migrations.

**A port's methods are the owner's alone [one-way]**: no code outside the owner can call
one or implement the port. The methods sit in a trait only the owner can name (a `pub`
trait in a private module, which its rules and its adapters reach), and the public name is
a bound with no methods of its own, held by every backend that implements the port:
`pub trait InputsStore: port::Port {}`. Each port method also takes a witness that only the
owner can make: `pub struct Own(pub(super) ());` in the private module (for an owner in the binary, the
constructor is visible only within that owner, e.g. `pub(in crate::inputs)`). Other owners
still write `B: InputsStore + ChatStore`. Even though generic code with that bound can
see a supertrait's methods, it cannot supply their witness. Why: a port method writes the owner's records
without the owner's rules (no scope, no state check, no receipt rule), so a caller that could reach it would go around
them; and once other modules are written against a public port, narrowing it is an edit in
every one of them. An owner's tests go through its functions, not its port.

So an owner's logic has one type parameter and holds no port object: `fn answer<B:
InputsStore + ChatStore>(b: &B, …)`, `Chat<B: ChatStore>` holding the backend and nothing
else of storage. Whoever has the backend has every port it implements; nothing is wired.

**3. A unit of work, without `rusqlite`.** Two owners must still write in one transaction
(an input handler writes its row and posts chat's message: [data.md](data.md) section 4
item 7). Two opaque handles express that:

```rust
// crate workriver-unit: no dependency. Nothing here reads or writes a row.
pub trait Backend: Send + Sync + 'static {
    type Unit<'a>;   // one atomic write: all of it commits, or none
    type View<'a>;   // one consistent read
    /// `f` may be run more than once (the rule below).
    fn write<T, E: From<Fault>>(&self, side: &Side,
        f: impl Fn(&mut Self::Unit<'_>) -> Result<T, E>) -> Result<T, E>;
    fn read<T, E: From<Fault>>(&self,
        f: impl Fn(&Self::View<'_>) -> Result<T, E>) -> Result<T, E>;
    /// A unit reads its own writes: the state check runs in the unit that writes.
    fn view<'u>(unit: &'u Self::Unit<'_>) -> &'u Self::View<'u>;
}
pub enum Side { Project, Machine(MachineId) }
pub struct Fault { pub kind: FaultKind, pub detail: String }   // no backend's type in it
pub enum FaultKind {
    /// It did not happen and nothing was written; the same call may succeed later.
    Unavailable,
    /// The storage itself is wrong: damaged, of a schema this code does not know, or
    /// holding a row that is not its record. Trying again does not help.
    Broken,
    /// The store refused the operation the caller attempted.
    Refused,
}

// inputs/store.rs: the owner's port and its notice. The methods are in the trait the owner
// alone can name (item 2); they are written under the public name here for reading.
pub trait InputsStore: Backend {
    /// Needs: serial with every other `next_ord` of the project.
    fn next_ord(&self, unit: &mut Self::Unit<'_>) -> Result<Ord, Fault>;
    fn put_gate_answer(&self, unit: &mut Self::Unit<'_>, answer: &GateAnswer) -> Result<(), Fault>;
    /// The responsible side's receipt, never another side's row.
    fn receipt_of(&self, view: &Self::View<'_>, input: InputId) -> Result<Option<Receipt>, Fault>;
    fn watch(&self, f: Box<dyn Fn(InputsChanged) + Send + Sync>);
}

// inputs/sqlite.rs, the one file of `inputs` that names the store:
impl InputsStore for Sqlite { … }
```

- **The closure may run again [one-way].** The bound is `Fn`, not `FnOnce`: a backend may
  run a unit's or a read's closure more than once, each time on a fresh unit after the one
  before was rolled back whole (a serialization failure or a deadlock on a database that
  several daemons write). So a closure has no effect outside its unit: it sends nothing,
  starts nothing, and changes nothing it captured; what it returns from the run that
  committed is the result. This is [data.md](data.md) section 4 item 6 said for the
  closure. The backend knows from its own unit whether the run was lost. It reruns a lost
  run whatever the closure returned. For a run it did not lose, it returns the result
  without retrying and rolls back on error. The closure uses the unit or view it was
  given and opens no other.
  The SQLite backend runs a closure once: its writes are serial.
- **`Fault` has kinds and no backend's type.** A rule can distinguish a temporary failure
  (`Unavailable`), damaged or incompatible storage (`Broken`) and a refused operation
  (`Refused`). None of these faults is replaced by a value.
  A backend that gave up running a unit again answers `Unavailable`.
- **Ports are synchronous [one-way].** Every port method and both closures are plain
  functions; none is `async`, and no port may become so alone. A module function that opens
  a unit or a view is synchronous too; the entry and the reactions, which are asynchronous,
  call it on the runtime's blocking threads, and nothing awaits inside a unit (checklist
  rows 5 and 7). A backend whose database client is asynchronous sits behind the same
  ports: it keeps its own handle to a runtime and, on the blocking thread a unit runs on,
  waits for each call of its client to finish; each port call is then one round trip inside
  the open transaction. That is that backend's cost to weigh, not a reason to change a port.
- **Where the SQLite backend's types live [one-way]: in `workriver-store`**, which depends
  on `workriver-unit` and exports `Sqlite` (the `Backend`: the store behind a lock, since
  its connection is not `Sync`), its unit (a `WriteTx` with the side it was opened for) and
  its view. Chosen over a sixth crate because the backend must take each `Commit` and make
  a view from an apply's connection, both of which are inside the store; and a second
  backend depends on `workriver-unit` alone either way, so nothing of it reaches
  `rusqlite`. `Sqlite::write` takes the store's `(T, Option<Commit>)`, returns `T`, and
  keeps the `Commit` for the notices; `node` never sees one. `Sqlite::read` opens a
  reader through `ReadHandle::reader()` and builds the view inside a read transaction,
  so a consistent read can run alongside a write.
- An owner's logic can do nothing with a `B::Unit` or a `B::View` but hand it to a port's
  method, so the compiler, not a convention, keeps SQL out of it.
- One write across two owners: the first owner opens the unit (`backend.write`), calls its
  own port, and passes the same `&mut B::Unit` to the other owner's function (chat's `post`),
  which calls its own port with it. Neither sees the other's port or tables.
- A read across owners (`brief`) opens one view and passes it to each owner's read
  functions.
- **`Side`** is what a unit is opened for: whose records it writes (item 5). Under SQLite it
  is the stream, said in the model's words; a backend with one shared database accepts any
  side. A unit that writes only local records opens for `Machine(this machine)`. `node`
  gives this machine's id to `access` and `projects` for those writes. The trait has no
  accessor for the side: the function that opened the unit knows it, and an adapter reads
  it from its own unit.
- A unit carries no principal. Who acts reaches a port as an argument where a record stores
  it, as chat's `Scope` does. (The store built in N1 already takes none.)
- Why generics and not a `dyn` handle that the adapter casts back: the store's transaction
  borrows its connection and is not `'static`, so it cannot be cast back from `Any`; and a
  wrong backend would fail at run time instead of failing to compile.
- **What a method needs of the backend is on the port.** A port method that is correct only
  because of something the backend does carries a `Needs:` line in its doc: `next_ord`
  (serial with the other takers), every "check the state, then write" (the state read
  cannot change before the unit commits), `receipt_of` (never another side's row). Under
  SQLite all hold because writes are serial; the line is what the author of a second
  backend reads instead of learning it from a bug.

**Change notices: the backend's obligation.**

- Each owner defines its notice type beside its port (`InputsChanged`), in its own terms.
  No reaction and no page subscription names a table.
- **Every committed change to an owner's records, made by this process or not, yields that
  owner's notice** to every watcher, after the commit and never from inside the unit. Under
  SQLite "or not" is an applied increment and a replaced whole content; another backend
  states its own. A notice may say more than changed, and several may arrive as one; it
  never says less. That is enough because a notice only says where to look (section 2
  rule 1).
- The backend delivers, through the port's `watch`; `node` calls `watch` once per owner when
  it assembles, to connect the owner's reactions and the page service. Nothing else
  subscribes to storage.
- Each SQLite adapter's `watch` registers a listener with `Sqlite::on_commit`. One
  function in that adapter maps the changed tables, and where their rows are (below), to
  its owner's notices. The hook reports both synced tables from the `Commit` and changed
  local tables, including `token` and `route`, even when the unit made no packet. There is
  no table-to-notice registry. After commit and outside the lock, the watcher runs on the
  committing thread and only passes the notice on through a channel.

**Notices that say where** (page.md 21.2 item 2; built by N4's slice A7).

- **The contract [one-way]**: an owner's notice says what kind of record changed, and
  **where: a bounded set of places, or "everywhere"**. **A place is a container, never the
  changed row**: a project, or a project and an intent of it, or those and one
  conversation (a thread, by its root) or agent in it. A notice may say more than changed,
  never fewer; "everywhere" is always right. A row that moved says the place it left and
  the place it came to; a row removed, the place it was in. **A change that is shown
  outside its own place names the widest place that holds every showing of it** (its
  project, or everywhere). Past 32 places **[two-way]**,
  for a whole content, and for a local table: "everywhere". Notices that join (several
  commits while a subscriber is slow) join their places by union, to "everywhere" past
  the bound. The place and "everywhere" are one type of the model, `workriver-unit`'s
  `Place` and `Where`, which every owner's notice carries: an id of a project, an intent,
  a message or an agent is already that crate's.
- **The page's rule**: a view has a place too (level one: everything; a project's page and
  level two: the project; an intent's views: the project and the intent; an agent's
  output, a conversation: those and the one). **A view reads again when a notice's kind
  concerns it and one of the notice's places contains the view's place or lies inside
  it.** So a project with no intent reads when its first intent is made (the notice's
  place is in the project), and level one's numbers read on any gate, approval or mention
  anywhere; a task's change in another intent reads nothing of the open one. The entry
  sent "everywhere" from its first day, so no page code changes when the places come.
- **How [two-way]**: a table whose rows carry their place registers those columns with its
  shape (`Table::places`), and the store reports their values among the changed rows from
  the transaction's changeset, old and new (a write's and an apply's alike), each distinct
  list of values once, past 32 of a table "anywhere". A column the changeset leaves out of
  an update (it did not change) is read from the row by its key in the same transaction.
  A table whose rows do not carry the whole place (`evidence` has its task, `merge_result`
  its request) is mapped by its owner's adapter with a lookup in the same unit, which the
  store runs after the change and before the commit, on the owner's own tables only; **or
  it says "everywhere"**: the fallback is always allowed and is where each owner starts.
  A lookup that finds nothing, or fails, says "anywhere" for that table: a notice says
  more, and the commit is not refused for it. A lookup reads, of another table, only its
  key and the columns that table registers as its place; when a row of another table
  moved in the same commit, the lookup's table says "anywhere" (it reads the rows as the
  commit left them, and where the changed row was before is not known). **A read made only
  for the report never fails a write or an apply**: a place value that cannot be decoded
  (not text, not UTF-8) says "anywhere" for its table, as a failed lookup does; the owner
  and the query stay the write check's. A whole content and a local table report
  "anywhere". `inputs`' tables, made after A7, come under the same contract in A2.
- **What is shown outside its own place [two-way]** is declared where the places are,
  column by column (`Places::Shown`): an update of the columns named, and inserts (all, or
  those that arrive by an increment: a record written here is written before its id can be
  shown, one that arrives may be shown already as "not here"), keep only the first values
  of the place, none being "anywhere"; any other change names its own place. `task`: its
  title, and a task that arrives, everywhere (its id is drawn as its name and title in any
  conversation of any project, page.md 3.4); its state stays in its intent. `intent`: its
  title and its state (its end, which a supersede is part of: the attempt the name shows),
  and an intent that arrives, everywhere. `delivery`: a new delivery, and a change of its
  state, agent or order, its project, since an agent's line spans the intents of its
  project (its manager is addressed in each) and the place in it of every other delivery
  is shown in that delivery's conversation and in the agent's view; its reply or reason
  stays in its intent. `agent`: its name and its mark are drawn as a chip in any
  conversation too; its declaration (its name and state, an arrived agent: everywhere)
  comes with the next slice that edits `agents/sqlite.rs` (N2.3 holds that file during A7).

**What the first slice changes in `workriver-store`.** It keeps `Store::write`,
`WriteTx`, the write check, the session, the packet format and the existing tests.

1. Depend on `workriver-unit`. Move `MachineId` there, give it its own parse error,
   map that error in the store and re-export the id from the store.
2. Add `Sqlite` with the store behind a lock and its `ReadHandle`. Implement `Backend`.
   In `write`, map `Side::Project` to `Stream::PROJECT` and `Side::Machine(id)` to
   `Stream::machine(id)`. Use an internal error type to carry the closure's `E` through
   the store's `From<Error>` bound and keep the returned `Commit` for the hook.
3. Give the unit its `WriteTx`, side and view of the same connection. Adapters can reach
   the connection, `owner()` and the side. Build the same view over a `&Connection` in
   three places: a write unit, a reader's read transaction and an apply's transaction.
4. Map store `Error` to `Fault`: busy, locked and `NotBased` to `Unavailable`, schema
   and row faults to `Broken`, and `NotOwnStream`, `Change` and `TransactionLost` to
   `Refused`. A query that finds no row where one is expected is `Broken`. An adapter uses
   `.optional()` when the record may be absent. Constraint failures are `Refused`.
   SQLite's generic `SQLITE_ERROR` is always `Broken` because the adapter owns its SQL.
   The remaining mappings are in [the store's NOTES, item 14](../../../crates/workriver-store/NOTES.md).
5. Expose the stream API through `Sqlite` so `sync` uses it for every apply and each
   applied commit reaches the hook: `open`, `apply`, `apply_verified`, `apply_whole`,
   `apply_whole_verified`, `trim`, `rebase_own_project`, the read handle, `machine`
   and `schema_version`. Verification receives the transaction's view.
6. Add the `on_commit` hook described above. Its listeners are `Send + Sync` and receive
   the changed table names after commit and outside the lock, including local-only writes
   (and, since A7, where each table's changed rows are: "Notices that say where").
7. Update the crate documentation in `lib.rs` and keep `pub use rusqlite` for the adapters.

**4. What appears in no port's signature and no owner's logic** (with item 5):

| Never in a port | Whose it is |
|---|---|
| `rusqlite` types, SQL, table and column names, `schema_version`, a table's registered shape, a migration | The owner's adapter |
| The write connection, the session, the read-only connections, a `Commit` | `workriver-store` |
| Streams, packets and watermarks, the one-writing-machine rule (`owner`) | The adapters and `workriver-store` (item 5) |
| The exchange between machines: the page machine's pull and push, a peer's answers, forwarding a stream, building and applying an increment or a whole content, trimming packets, the peers' progress, `sync_state` | `sync` over the store's stream API |
| The connection to a machine | `link` |

`sync` is the hand-written distribution. It is not a domain and has no port: it belongs to
the SQLite backend, calls `workriver-store` directly, and is removed whole with it. Where
the exchange must check domain state (the verified apply of a push of P,
[data.md](data.md) section 5.2), the backend gives it a view of that transaction and it
calls the owners' read functions with it; it reads no domain table itself.

**`link` does not go with the SQLite backend.** Only `sync`'s use of it does. Diffs,
attachments and agents' output are not in the database; the entry fetches them from the
machine that has them, over `link`, whatever the database is (4.3).

What stays in ports because it is a fact of the model, not of the storage: ids (UUIDv7,
made by the writer), a machine's id where the record is about a machine (an agent's, a
team's), `ord` and `pos`, states, `(agent, generation, turn)`, and that a referred record
may be absent (`Option`).

**5. Streams, packets and watermarks, and the one-writing-machine rule are the adapter's.**
(The user confirmed this reading.) In the cloud one shared database replaces the
per-machine SQLite files and the exchange between them; these three exist only for that
exchange, so they are in the SQLite adapters and in no port's signature.

What a port keeps is the fact of the model under them: **who is responsible for a record**,
said in the model's terms. The team that took an intent writes its results; the side an
input names writes its delivery or its receipt; the page machine's side (the user and the managers) writes
the project's decisions. [data.md](data.md) section 2 is that table; its "Stream" column is
how the SQLite adapter stores the answer.

| In the SQLite adapter | In the port instead |
|---|---|
| The stream a transaction writes (P, M(machine)) | `Side` is `Project` (the page machine's side) or `Machine(id)` (a team's machine). A local-only unit opens for `Machine(this machine)`, using the id `node` gives to `access` and `projects`. The SQLite backend maps the side to the stream and refuses a machine other than this one |
| A row's `owner`; that it never changes; its exact-text comparison; keys that contain it | Not a field of a port's record. Where the model needs the machine (an agent's, a team's, who receipted), the record has a field named for that fact; the adapter may back it by `owner` |
| A receipt's key (the input's id and `owner`), read only from the side the input names ([data.md](data.md) section 1) | `receipt_of(input)` returns the receipt of the responsible side, or none. A row written by another side is never returned. `delivery`'s port reads a delivery the same way, by its thing |
| A stream's progress and watermark, `base_schema`, a copy "not based" ([data.md](data.md) section 5.5) | One predicate, "project state is current", which `sync` answers and `node` hands to `work` and `inputs` ([inputs.md](inputs.md) section 1.6), and "this record's side is stale" for the page. No number in either |
| A packet, a changeset, `seq`, `Commit` | Nothing. The owner's change notice (item 3) |
| The streams a table allows (`Project`, `Machine`, `Either`) | Nothing: the port's method says which records a side writes; the adapter registers the rule |

Three things of the exchange reach domain logic today and no port hides them. They stay as
they are and are listed, not solved:

- **A unit writes for one side; a write that needs both is two units, the second a
  reaction** ([data.md](data.md) section 4 items 3 and 5). The domain draws its transaction
  borders by this.
- **The page machine: its number and its machine.** Chat's `read` and `mark_read` take it
  ([chat.md](chat.md) sections 3.3 and 4); `sync` decides by it whether to serve; a manager
  runs on it.
- **History triggers nothing** (section 2 rule 3): reactions wait while a backlog is
  applied.

**6. Tests.** Behaviour is tested through the real entry over the SQLite backend
(checklist row 14). No backend is written as a stand-in for tests, in memory or otherwise:
a backend exists because a deployment runs on it. (A backend for another deployment is not
"two mechanisms side by side" in row 12's sense: one running daemon has one.)

### 4.6 Paged reads **[one-way]** as a rule

Every list is read in pages, and every paged read of every module keeps the same promise.
A page is `{ items, next }`; a reading is the first page and those after it, each from the
`next` of the one before.

1. **Order.** The rows are in a total order of keys, each read's own. `next` is a position
   in that order, the key of the last row returned, made by the read and passed back as it
   is: never a count of rows, and never something the caller works out. A page goes on from
   the position itself, not from where the row it names stands now.
2. **More.** `next` is set exactly when a further page, read now, would return a row the
   reader may see.
3. **Exactly once** for a row that stays at the same key, visible, for the whole reading.
   **At most once** for a row that moves, appears or disappears between pages: at its old
   place, at its new one, or not at all; never twice.
4. **Visibility first.** What the reader may not see is left out before the limit, and never
   makes `next` set (a blind worker's notes: none, and no `next`).
5. **Each page seeks.** A page starts at its position by an index: its cost does not grow
   with the rows read before it or with how deep it is in the reading.

The keys that can change, and what a reading does about them:

- **An intent's rank** (R4; the tail of the merge queue). A reading in rank order leaves out
  the intents ranked or made after it began (`intent.ranked_no` above the highest there was
  then): an intent ranked anew during a reading is left out of the rest of it, with its
  requests in the tail. **A to-do's rank** (R21) is read the same way, by `todo.ranked_no`.
- **A request's place in the queue** (R9). A request queued while the queue is read is seen
  at the end of the queue while the reading is there, and may be missed once the reading is
  in the tail. One sent back keeps its number and its place; a turn, a withdrawal or a
  result moves nothing.

**The one read that also walks: the tail of the merge queue** (the requests not queued,
by their intent's rank). "A request with no `merge` row" cannot be indexed across two
tables that different machines write, so a page of the tail costs in proportion to the
requests of the intents it passes over (the queued ones, which the tail leaves out,
included), never to the rows read before it. Measured: about 27,000 SQLite VM steps for a
page that passes over 2,000 requests; a page inside one intent costs the same at 20 and at
2,000. That is the accepted ceiling. If it ever matters: the store runs an owner's derive
step inside an apply, and `merges` keeps a local table of the tail.

## 5. Review checklist

Every implementation task's review goes through this. It looks at ownership and behaviour.

| # | Check |
|---|---|
| 1 | Each mutable state has exactly one owner (section 4); other code goes through its functions. One port per owner; no port serves two |
| 2 | State that can be read from the database is not kept a second time in memory. A derived table in the database belongs to the same owner, behind its port. It is local, registered as derived and listed in [data.md](data.md) section 6.3. It decides nothing and is written in the unit that writes the record it follows. A stated invariant holds under increments and local writes. Emptying it costs only time. Measurements show why an index or a different query cannot meet the same bound |
| 3 | No structure that holds everything: a structure's fields belong to one state. The present `App` with 51 fields is the counter-example |
| 4 | To wait for something, subscribe to it. A timer is a deadline that something owns, never a way to look again. **Nothing in the daemon calls a sidecar and waits**: what is sent to an agent is a delivery row, the sidecar takes it when it fits, and the outcome is a notice ([delivery.md](delivery.md); [runtime.md](runtime.md) section 12.1). **Nothing in the daemon waits for an agent to be idle either** |
| 5 | A lock where single ownership with a channel will not do, with the state it guards named; never held across an await. **No step is decided in one unit and carried out after a wait.** What a sidecar says is so is written by the daemon's one consumer, from the daemon's one queue; a command or a reaction writes a request and its receipt, never that. No handling of the consumer waits for another process, and there is no task per agent |
| 6 | Every write is in a unit of work and goes through its owner's port. In the SQLite adapters: only on the store's write connection; a session per transaction; one stream per transaction |
| 7 | No write transaction across an external wait: accept, act, record |
| 8 | Who the caller is, is decided once at the entry; every route and command goes through `authorize`; reactions run as "workriver itself" |
| 9 | Code that knows a harness only in the sidecar's `adapter/`; code that knows ssh only in `link` and scan's runner. **Code that knows the main database's SQLite (`rusqlite`, SQL, a table or column name, the store's API) only in an owner's `sqlite` submodule, `sync` and `node`.** The sidecar's output file is `workriver-sidecar`'s own, written and read by that crate alone |
| 10 | A reaction reads present state and is safe to run again; nothing is triggered by a row arriving as history |
| 11 | No limit, cut or budget against a runaway agent. No workflow rule made a product rule (recorded and shown only). Idle reminders are not workflow |
| 12 | No two mechanisms side by side; nothing for the old system's data; no switch kept for later |
| 13 | A task's `agent_id` is a row of `agent`. A blind review's is a worker made for it; no code reads a task's state to decide what an agent may reach |
| 14 | Behaviour is tested through the real entry: one case per row of the permission inventory; a kill at each boundary (before commit, after commit, after the external write, before the record) leaves a correct state after restart. **Tests of an external effect count the effects on the stand-in, not the action ids.** No test that greps the source for names |
| 15 | UI text through the i18n dictionaries; three languages in step |
| 16 | The storage boundary (section 4.5). An owner's logic names no backend and nothing a backend is made of; a second backend could be added beside SQLite without editing this code or a port's signature. A port's signature is in its owner's terms: nothing of items 4 and 5 in it (no stream, packet, watermark or `owner`; who is responsible is a `Side` or a named field), and no general query (no SQL fragment, no filter built by the caller, no row type shared by two owners). A closure uses only the unit or view it was given and has no effect outside it. A watcher only hands on the notice, after commit and outside the lock. No port method is `async`. A method that leans on the backend says so in a `Needs:` line. A port's methods can be called and implemented only inside its owner (4.5 item 2). Check that a generic caller outside the owner with the public bound cannot compile a call with a witness, including from a sibling module in the binary. No backend written as a stand-in for tests |
| 17 | Dependencies (section 4.1). Nothing is written by hand that a maintained crate with a fine licence does without notably adding size or memory; each new dependency is named in the delivery with its licence, its maintenance and why it is needed. Ids come from the `uuid` crate, through one function |
