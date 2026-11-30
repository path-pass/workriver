# next, revision 3.4: a request's path, reactions, the division of the code

The main document is [README.md](README.md).

- **FIXED NOW**: sections 1, 2 and 4 for what N1 builds (`workriver-store`,
  `workriver-chat`, and the modules `access`, `projects`, `work`, `merges`, `inputs`, the
  local API, the command line).
- **DIRECTION**: section 4 for the other modules; section 3 (what of the present code is
  material). The division itself is **[two-way]**: moving code between modules is cheap. The
  one-way doors are the rules of section 4.1.

## 1. A request's path

```text
command line / page / sidecar / peer
   │  HTTP, or a WebSocket on it (127.0.0.1)
   ▼
entry: token → principal
   ▼
the owning module: authorize(principal, action, object) and the state check,
                   in the transaction that writes
   ▼
store: the one write connection — a session for this transaction, the changes,
       the check, the packet — commit
   ▼
change notices → each module's reactions (section 2)
               → sync: push, or tell the page machine "changed"
               → page service: tell the page what changed
```

Reads use read-only connections and go through the owning module's read functions.

## 2. Reactions **[one-way]** as a principle

"A row changed, so something is to be done" is written one way.

1. **A reaction reads the present state and brings the world in line with it.** It is not
   "on this event, do that". The change notice only says where to look.
2. So a reaction can run at any time and any number of times: after a local write, after a
   received packet, after a whole content, at the daemon's start. Running it again changes
   nothing.
3. **Rows that arrive as history trigger nothing by arriving.** While a backlog or a whole
   content of the project stream is being applied, the reactions that depend on the project
   stream wait (accepting an input, starting a team from a delegation); when the machine is
   in step they run once against what is there now. Reactions on the machine's own work do
   not wait.
4. A reaction that writes uses its own module's write, in its own transaction, in its own
   stream; one that acts outside calls the agent runtime.
5. **The principal of a reaction is "workriver itself"**, with its own rows in the
   permission inventory ([permissions.md](permissions.md) section 7.3). It borrows nobody's
   rights.
6. What waits is a row, not memory: a message to deliver is "a recipient without a
   delivery"; an input to take up is "mine, without a receipt".

| Module | Looks at | Does |
|---|---|---|
| `work` | **With project state current**, also at the daemon's start: an intent delegated to this machine with no team, or with `start_try` above `team.tried` (and above the teamlead's `closed_try` when the user closed it) | Writes `team`; writes the teamlead's row `starting` (the launch's claim); asks the runtime to start it; a failure is `team.failed` |
| | **With project state current**: a live team whose intent is abandoned, or is no longer in P | Asks the runtime to close its agents; `team.stopped` |
| | A finished team whose teamlead is idle and has no request pending | Closes the teamlead |
| | A gate whose predecessors are all delivered | Makes it wait and posts to the user |
| `inputs` | **With project state current and settled**: inputs that name this side and have no receipt (a message written in P included) | Accepts in `ord` ([inputs.md](inputs.md) 1.6) |
| | Receipts `accepted`, or `unconfirmed` without a reason | Dispatches if the exact target still matches; reconciles |
| | The approvals of an agent that closed or changed generation | Marks them gone |
| `workriver-chat` | Messages of another stream in a channel this machine orders, with no order row | Writes the order row, in `ord` order |
| `agents` | An agent idle with a waiting message on this side, and no earlier delivery to it accepted and unissued | Hands one message over |
| | A spawn that returned | Completes the launch only if the row is still `starting` for that generation (a close sets it `closed`); else ends the process and accounts for it |
| | A manager or teamlead whose process died and that nobody closed | Recovers it (a new generation) |
| | A sidecar's notices | Writes `agent`, `machine_harness`; gives approvals and evidence to `inputs`; ends turns in chat |
| | This machine's harnesses, at the daemon's start | Writes `machine_harness` |
| `sync` | New packets | Pushes, or sends "changed" |
| | A higher page machine seen in a `hello` or an applied `hub` row | Remembers it first; stops this machine's page service if it was serving |
| page service | Any change | Tells subscribed pages |

Every reaction, its target, the state it needs and what it may write is a row of
[permissions.md](permissions.md) section 7.3. "Project state is current" is one predicate
([inputs.md](inputs.md) section 1.6); it holds back accepting an input and starting a team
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
| `workriver-core/src/records/`, `workriver-data/`, `ports/` | Tables and packets replace the event log |
| `runtime/herdr/`, `runtime/composite.rs`, `workriver-core/src/screens/`, `server/terminals/`, the page's terminal views | No Herdr, no terminal |
| `server/access/{caller,pins}.rs`, the process-chain rules, `runtime/acp/host/peer.rs`, `host.key` | Identity is the token |
| `runtime/follow.rs`, the tunnels and `publish` of `ssh.rs`, `machine_router`, `x-workriver-pid` | One connection; agents' commands stay on their machine |
| Workspaces, seats, units, the template library | Not in the new model |
| `server/app/` (`App` and its 51 fields, the poll, `progress.rs`'s merge reminder) | Rows without receipts and each module's reactions replace them. The merge reminder is workflow ([runtime.md](runtime.md) section 6) |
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
2. **The store owns the mechanism, the domains own the tables.** A domain module registers
   its tables with the store: columns, key, the stream rule, per `schema_version`. The store
   checks and syncs from that registry and holds no business rule.
3. **Reads go through the owner too.** A module gets another's data from that module's read
   functions, not from a read connection of its own on the other's tables.
4. **Chat's tables are reachable only through the chat crate**: it exports no table name.
5. **One module settles approvals**: `inputs` owns `approval` and its receipts. The agent
   runtime hands it the harness's events and does not write those rows.

### 4.2 Crates

| Crate | Why a crate | State it owns | Outward | Called by |
|---|---|---|---|---|
| `workriver-store` | The write rule must exist once and be unavoidable | The database file; `meta`, `packet`, `stream_progress` | Open, with the checks of [data.md](data.md) section 4 item 8; register a table's shape; `write(stream, principal, f)` giving a `WriteTx`; read connections and `ReadTx`; change notices; build and apply an increment or a whole content; trim packets | Everything in the daemon; `workriver-chat` |
| `workriver-chat` | The user's decision: its own module, nobody touches its tables; it must not know tasks, agents or the page | Its four tables | [chat.md](chat.md) section 4 | The page service, the local API, `work`, `merges`, `inputs`, `agents` |
| `workriver-sidecar` | Another process with one protocol; it must not know the main database | The instance directory, the output file, the harness child | The protocol's types; the `host` entry; a read-only reader of an output file | The binary's `host` entry; `agents` |
| `workriver-scan` | It exists and is independent | None | As today | The page's code view |

`workriver-chat` depends on `workriver-store`. The other three depend on none of ours. The
binary depends on all four.

### 4.3 Modules of the binary `workriver`

| Module | State it owns | Outward | Called by |
|---|---|---|---|
| `access` | `token` | Token → principal; `authorize` over the inventory of [permissions.md](permissions.md); builds chat's `Scope` and `Routing`; the one function that says what a blind worker may reach | The entry; every module's write and read |
| `projects` | `hub`, `counter`, `machine`, `project`, `repository`, `project_machine`, `todo`, `route` | The project-level commands; reads for the sidebar and the machine page | The entry; `sync` (who the page machine is) |
| `work` | `intent`, `team`, `line`, `task`, `task_dep`, `evidence`, `finding`, `commit_link`, `note` | One function per command; the reads of the workflow and a task's detail | The entry; its own reactions |
| `merges` | `merge_request`, `merge`, `merge_result` | Request, withdraw, result (the team's); queue, turn, return (the manager's); what a merge request shows | The entry; `work` (a line's closing, a team's finish) |
| `inputs` | `gate_answer`, `gate_receipt`, `approval`, `approval_answer`, `approval_receipt`, `agent_order`, `order_receipt` | Write an input (taking its `ord`); request a void; the gate predicate; take inputs up in order; dispatch and reconcile; settle an approval from the runtime's events; the close fence | The entry; its own reactions; `agents` |
| `brief` | None | Assembles a role's brief from the read functions of `work`, `merges`, `inputs`, `projects` and chat | The entry |
| `agents` | `agent`, `machine_harness`, `reminder`; the connections to sidecars; the sidecar children | Start, resume, stop, close; hand a message over; read output; leftovers; the reminders | `work`, `inputs`, the entry (the sidecar's WebSocket; output reads), `metrics` |
| `sync` | `sync_state`; the sessions with peers; `meta.seen_hub_n`, `seen_hub_machine` | The page machine's pull and push; a peer's answers; the page machine number and what `workriver serve` checks | The entry (`/api/peer`), `link`, the user's commands |
| `link` | The ssh children | Open the connection to a machine; open a fetch channel | `sync`; the entry's fetches |
| `metrics` | Its own sample files | Sampling, alerts, history | The entry |
| `http` | The listening port; sign-in sessions; the change stream's subscribers | The routes; the static page | — |
| `cli` | None | The command tree; calls the local API; prints | — |
| `node` | None | Assembly only: opens the store, wires the modules, starts them | `main` |

- `cli` speaks only through the local API (the `host`, `node`, `link` and `fetch` entries
  excepted).
- `node` assembles and holds no business decision and no recovery logic.
- A route handler does three things: takes the parameters, calls one module function, turns
  the result into an answer.
- `brief` is a module of its own so that no domain module grows into "everything else".

### 4.4 The page (direction, N4)

`app/`, `api/`, `projects/` (the sidebar), `intents/` (the workflow, a task's detail),
`chat/`, `agents/` (output, state, leftovers), `code/`, `attachments/`, `machines/`,
`session/`, `content/`, `ui/`, `i18n/`. `app/` → domains → `content/`, `ui/`, `lib/`; only
`api/` talks. Each view reads its own calls, in pages; the change stream says what changed
and the page re-reads only that.

## 5. Review checklist

Every implementation task's review goes through this. It looks at ownership and behaviour.

| # | Check |
|---|---|
| 1 | Each mutable state has exactly one owner (section 4); other code goes through its functions |
| 2 | State that can be read from the database is not kept a second time in memory |
| 3 | No structure that holds everything: a structure's fields belong to one state. The present `App` with 51 fields is the counter-example |
| 4 | To wait for something, subscribe to it. A timer is a deadline that something owns, never a way to look again |
| 5 | A lock where single ownership with a channel will not do, with the state it guards named; never held across an await |
| 6 | Writes only on the store's write connection; a session per transaction; one stream per transaction |
| 7 | No write transaction across an external wait: accept, act, record |
| 8 | Who the caller is, is decided once at the entry; every route and command goes through `authorize`; reactions run as "workriver itself" |
| 9 | Code that knows a harness only in the sidecar's `adapter/`; code that knows ssh only in `link` and scan's runner |
| 10 | A reaction reads present state and is safe to run again; nothing is triggered by a row arriving as history |
| 11 | No limit, cut or budget against a runaway agent. No workflow rule made a product rule (recorded and shown only). Idle reminders are not workflow |
| 12 | No two mechanisms side by side; nothing for the old system's data; no switch kept for later |
| 13 | A task's `agent_id` is a row of `agent` |
| 14 | Behaviour is tested through the real entry: one case per row of the permission inventory; a kill at each boundary (before commit, after commit, after the external write, before the record) leaves a correct state after restart. **Tests of an external effect count the effects on the stand-in, not the action ids.** No test that greps the source for names |
| 15 | UI text through the i18n dictionaries; three languages in step |
