# next, revision 3.5: ownership, streams, ids, tables, transactions, packets

**Status: FIXED NOW.** Segment N1 builds on this file. The main document is
[README.md](README.md). Chat's tables are in [chat.md](chat.md); the inputs' tables are in
[inputs.md](inputs.md); what a delivery is and how its row moves is
[delivery.md](delivery.md), and its table is in section 6.2 here. How packets travel between machines is direction only
([sync.md](sync.md)); the shapes they need are fixed here.

Each decision is marked **[one-way]** (hard to reverse once built on) or **[two-way]**
(cheap to change later).

## 1. Ownership and streams

Every machine has one SQLite file, the main database. Every row of every synced table has an
`owner` column with one of two kinds of value. **[one-way]**

| `owner` | Who may write the row | The stream these rows form |
|---|---|---|
| `hub` | The current page machine, in the name of the user and the managers | The **project stream**, P. One for the whole system |
| A machine's id | That machine, for ever | That machine's **machine stream**, M(machine). One per machine |

- A row never changes its owner. **[one-way]**
- When the page machine changes, another machine continues writing P. No row is touched.
- Rows of synced tables are never deleted through a stream. A row ends by a state.
  **[one-way]** (The one deletion is local and controlled: replacing a whole stream's rows,
  section 5.4.)
- A synced table has no trigger. No foreign key leads from a synced table or from any table
  into one. A row that refers to another stream's row holds its id only; the referred row may
  not have arrived yet, or may be gone after P was replaced. Readers treat a missing row as
  "not here". **[one-way]**
- **Two machines that each wrote a valid row never stop each other's stream.** So every
  primary key and every unique index of a synced table is either the writer-made `id` alone,
  or contains `owner`. **[one-way]** (A delivery's and a receipt's key is the thing's id
  *and* `owner`; who may write it is checked when it is read, sections 2 and
  [inputs.md](inputs.md) 1.1.)
- **`owner` is compared as exact text**: `hub`, or a machine's id in its one canonical
  spelling (lower-case UUID), with SQLite's binary collation in every key and unique index.
  Two different owners are never equal. **[one-way]**

## 2. Who writes what: by record, not by process

The stream of a row follows what the record is, not which process wrote it. **[one-way]**

There are two sides. The **page machine's side**: the user and the managers (a manager
always runs on the page machine). The **team's machine**: its teamlead and workers.

| Record | Stream | Why |
|---|---|---|
| `hub`, `machine`, `project`, **`repository`**, `intent`, `todo` | P | Project-level decisions. A project's list of repositories is the project's |
| **`merge`: the place of a merge request in the order, and "your turn"** | P | The manager's coordination across intents |
| `counter` `ord` (the inputs' `ord`) | P | Moved in the input's own transaction; goes with the role |
| `counter` `arrival` (the arrival numbers of deliveries) | The stream of the delivery rows it numbers: P for the page machine's side, M(machine) for a machine | Moved in the arrival's own transaction ([delivery.md](delivery.md) section 4.1) |
| Every input of the user: a channel message, `gate_answer`, `approval_answer`, `agent_order` | P | The user writes only on the page machine |
| The user's read position (`chat_read`) | P | The user's |
| A manager's business writes (an intent made, delegated, abandoned; a merge request queued, given its turn, sent back) | P | The manager acts for the project |
| A manager's words in any channel, **also in the channel of an intent that runs on the page machine itself** | P | The manager's speech is the project's, wherever the intent runs |
| **A delivery to a manager**: a message for it, an answer to its request, a stop or a close of it (`delivery`) | **P** | The page machine's side keeps it; the row moves with the role |
| The order row (`chat_order`) of a message in the project channel | P | The page machine orders the project channel |
| `team`, `line`, `task`, `task_dep`, `evidence`, `finding`, `merge_request`, `note` (`commit_link` is not in N1) | M(team's machine) | The team's work |
| **`merge_result`: which commit went in, or that the merge failed and why** | M(team's machine) | **The team merges, so the team records the result.** The manager never touches code |
| A teamlead's or worker's words, in its intent's channel or a thread of it | M(that agent's machine) | An agent's speech belongs to the machine it runs on |
| **A delivery to a teamlead or a worker** (`delivery`, the four kinds) | M(that agent's machine) | The team's machine keeps it |
| The order row of a message in an intent channel or its threads | M(team's machine) | The team's machine orders its channel |
| `agent` (every agent, **the manager's too**) | M(the machine it runs on) | A fact about a process on that machine |
| `approval` (a request; **a manager's too**) | M(the agent's machine) | Raised by a process on that machine |
| `gate_receipt`; `order_receipt` (a sweep's only) | M(the machine the input names) | The handler's own record. An answer, a stop and a close have no receipt: their row is `delivery` |
| A system message | The stream of the transaction that produces it | It is written with the record it shows |
| `machine_harness`, `reminder` | M(that machine) | Observed there |
| `attachment` | P when the user uploaded it; else M(the uploading agent's machine) | The uploader's |

- The user as a recipient has no delivery row: only the read position.
- On the page machine two streams are written: P, and M(page machine) for what runs there.
  The same machine, two streams, never mixed in one transaction (section 4).
- A manager's input and the delivery row for it are both in P, in two transactions.

## 3. Ids and display numbers

- Primary keys are UUIDv7, as text, made by the writing machine. **[one-way]**
  **They are made by the `uuid` crate** (`Uuid::now_v7()`, lower-case hyphenated text), in
  one function that every module calls; the three hand-written generators (the store's, the
  chat adapter's, the binary's) go. The crate orders the ids one process makes by their
  creation, also when the clock steps back while it runs. What remains: across a restart
  of the daemon during a step-back, an id made after can sort before one made earlier.
  Nothing rests on it: no order that matters is taken from ids (below).
- The command line and the API take full ids only. No prefixes, no `i12#7`.
- Display numbers are how the page shows things, nothing else. **[two-way]**
- A message stores ids where it refers to an agent or a task ([chat.md](chat.md) section 2).
- A commit's trailer is `Task: <task id>`.
- **An agent's id is stable for its whole life.** A start or a resume raises its
  `generation`; turns count within a generation. `(agent, generation, turn)` names a turn;
  `(agent, generation, request)` names an approval request; `(machine, pid, start time,
  marker)` names a process. An input names its exact target with these. **[one-way]**
- Order between rows written on different machines is never taken from ids or clocks. Where an
  order matters it is a stored integer assigned by one machine: `ord` for inputs
  ([inputs.md](inputs.md) section 1), `pos` for messages ([chat.md](chat.md) section 3).
  **[one-way]** The order in which deliveries are handed to one agent is two such integers:
  the order number, stored with the thing by the machine that writes it, and the arrival
  number, given by the side that keeps the delivery
  ([delivery.md](delivery.md) section 6). There is no tie-break by `created_at` or `id`
  anywhere.

## 4. Transactions

These are the rules of the SQLite backend. A domain reaches them through its storage port and
a unit of work ([code.md](code.md) section 4.5), never through the connection. Streams,
packets, watermarks and `owner` (sections 1, 2 and 5) are the adapter's too: a port says who
is responsible for a record as a side, and the adapter stores that as the stream.

1. **One write connection.** Every other connection is opened read-only; a write on one
   fails in SQLite. **[one-way]**
2. **One session per transaction.** Each local write transaction creates a session object
   on the write connection, attaches the registered synced tables one by one, and destroys it
   at the end. A session is never shared by two transactions. **[one-way]**
3. **One transaction, one stream, one packet.** The SQLite backend names the stream, from
   the side the unit of work was opened for ([code.md](code.md) section 4.5 item 5); an
   owner's logic names a side, never a stream. Before commit
   the store takes the changeset, checks every change against section 5.2, and inserts one
   row into `packet`. A transaction whose net change to synced tables is nothing makes no
   packet. **[one-way]** While the caller's code runs, the store guards against accidental
   transaction control (savepoints are allowed), schema changes, `ATTACH`, pragma setters
   and writes to the store's own tables.
4. **Applying a received packet is not captured.** No session is attached while a packet is
   applied; the packet is stored as it came, with the stream's progress, in the same
   transaction.
5. **A write that needs both streams is two transactions.** The second is a reaction to the
   first: idempotent, keyed by the first record's id, safe to run again after a crash.
6. **No write transaction is held across an external wait.** Accept in one transaction, act
   outside, record in another ([inputs.md](inputs.md) section 1).
7. **Chat joins the caller's transaction** ([chat.md](chat.md) section 4): the caller passes
   its unit of work, an opaque handle ([code.md](code.md) section 4.5). **[one-way]**
8. **What the store checks when it opens, and after a migration** **[one-way]**: every
   registered synced table exists with exactly the registered columns, in order, and its
   key. Every key column is `NOT NULL`. There are no expression keys, generated or hidden
   columns, triggers, foreign keys in either direction, or conflict clauses other than `ABORT`.
   Every primary key and unique index is `id` alone or contains `owner`, with binary
   collation. A database that fails is not opened.

A write returns the caller's result and, if it made a packet, a `Commit`. Applying an
increment or replacing a whole content also reports its commit. The report names the stream,
its resulting watermark (if any), the synced tables whose rows changed, including those
emptied by replacement, and for each, where its changed rows are: the values of the
columns the table registers as its rows' place (old and new), completed by the owner's
lookup and widened where the owner declares a change shown outside its row's place, or
"anywhere" (a whole content, a table that registers none, past the bound, a place that
cannot be read: a read for the report never fails the commit).
After commit, the SQLite backend's `on_commit` hook reports those tables and any changed
local tables (`token` and `route`, always "anywhere") to the owners' adapters. A write that
changes only local tables still reaches the hook. Each adapter turns its tables and their
places into its owner's change notice ([code.md](code.md) section 4.5, "Notices that say
where"). Nothing above the adapters sees a `Commit`.

## 5. Packets

### 5.1 Shape

```
packet(stream TEXT NOT NULL,      -- 'P' or a machine id
       seq INTEGER NOT NULL,      -- within the stream, from 1, no gaps
       id TEXT NOT NULL,          -- this packet's own UUID
       prev TEXT,                 -- id of seq-1 in this stream; NULL for seq 1
       schema INTEGER NOT NULL,   -- schema_version when written
       at TEXT NOT NULL,          -- shown with a watermark in confirmations and diagnostics
       changeset BLOB NOT NULL,
       PRIMARY KEY (stream, seq))

stream_progress(stream TEXT PRIMARY KEY,
                seq INTEGER NOT NULL,          -- the last packet applied (or written, for own streams)
                id TEXT NOT NULL,              -- that packet's id
                at TEXT NOT NULL,              -- that packet's time; survives the packet
                base_schema INTEGER NOT NULL)  -- the schema this copy was last based on (5.5)
```

Both are local, unsynced tables. **[one-way]** for: per-stream consecutive `seq`; the chain
by `prev`; progress kept apart from the packets (so packets can be deleted).

- `stream_progress` moves in the same transaction as the write or the apply.
- **Packets are kept only to be sent.** A packet may be deleted once every registered
  machine has applied it. No stream is promised to be replayable from 1; there is no
  per-row history. **[one-way]**
- The retention limit for an offline machine counts packets (**[two-way]**). Past it the
  machine is sent the whole content when it returns (5.4).

### 5.2 The check, at a local write and at an apply

One function, both places. **At a local write it runs on the captured changeset, before the
commit** (the rows are changed inside the transaction and roll back with it). **At an apply
it runs on the incoming changeset before any row is changed.** **[one-way]**

1. **The real table.** For every table the changeset touches: the table as SQLite reports it
   equals the registered shape for the local `schema_version` (names, order, key). (The
   session extension skips a table it cannot match and reports success. A registry alone
   would not notice a missing table.)
2. **The change's shape.** Its column count and key columns equal that shape; an incoming
   changeset whose header declares another key than the registered one is refused. The
   header gives each key column's place in the key (1, 2, 3). Each place must match exactly.
   Only full changesets are accepted. An increment must contain at least one change.
3. `INSERT`: every column has a value and the new row's `owner` equals the packet's stream
   (`hub` for P).
4. `UPDATE`: the existing row's `owner` equals the packet's stream; `owner` and the key do
   not change. An update carries the old value of every column it changes and of the key. The
   row's owner is read from the table by the key.
5. `DELETE`: refused.
6. **In a whole content: `INSERT` only**, every row's `owner` the stream. The check runs
   over the whole changeset before anything is deleted.
7. Each synced table declares its streams in the registry: `Project` for P, `Machine` for
   machine streams, or `Either`. A change in a stream the table does not allow is refused.

A local write that fails the check rolls back (a program error). A received packet that
fails is refused whole and that stream stops for that peer, with the reason shown.

For an increment or a whole content, the store reads SQLite's total change counter just
before and after applying the changeset. The difference must equal the number of changes
counted in the check above. A mismatch raises `NotApplied` and rolls back the transaction.
This needs no second lookup of each row.

`apply_verified` and `apply_whole_verified` also run the caller's read-only check after the
change and before commit. If it fails, the transaction rolls back. Plain `apply` and
`apply_whole` run only the store's own checks. The exchange verifies a push of P under
[sync.md](sync.md) section 5.2.

### 5.3 Applying an increment

In one transaction:

1. `packet.schema` equals the local `schema_version`, and this copy of the stream is based
   on it (`base_schema`); else refuse (5.5).
2. `seq` is progress + 1 and `prev` is the progress's `id`.
   - A `seq` at or below progress is a repeat when its `id` equals the one here (the
     progress row, or a retained packet): skip. When that packet is no longer retained it
     cannot be compared; it is passed over, since it can change nothing.
   - A gap: refuse and ask again from progress.
   - The same `seq` with another `id`, **under the same page machine**
     ([sync.md](sync.md) section 5): the stream has diverged; stop and show.
3. The check of 5.2.
4. Apply the changeset. **Any conflict aborts**: nothing is overwritten.
5. Store the packet; move `stream_progress`.

### 5.4 The whole content of a stream

When increments cannot line up, a stream is sent as **everything its owner currently owns**:
one changeset of `INSERT`s for every row whose `owner` is that stream, tied to a watermark
`(seq, id, at)`. **[one-way]** Same format, same connection, same apply function as an
increment.

- It is built from a read transaction, so the rows and the watermark agree.
- The receiver, in one transaction and without capture: runs the check over the whole
  changeset; deletes its rows whose `owner` is that stream; applies (conflict aborts and
  everything rolls back, the other owners' rows untouched); deletes its packets of that
  stream; sets `stream_progress` to the watermark and `base_schema` to the present schema.
- In that same transaction, after the copy's rows are in and before verification, the store
  empties every local table its owner registered as derived from synced rows (6.3), whichever
  stream is replaced, **advances the content epoch** and runs each owner's derive step
  (`Part::derive`), so the derived record is whole again when the unit commits. A rollback
  restores the derived rows and the epoch too.
- **The content epoch** is one counter per store copy, in `meta` (`content_epoch`, 0 when
  absent). Only a whole content advances it, in its own unit; an increment and a local write
  never do. An owner whose positions name rows (chat's, chat.md 4) carries it in every
  position and refuses a position of another epoch: a position is valid only for the
  content it was read from. Every unit that changes synced rows (a local write that
  captured a change, an increment, a whole content) runs the derive steps after its change
  and before it commits. The store checks that each
  registered table exists and has no trigger, both at open and in the migration that reaches
  the newest version. A schema step that rewrites a source table empties its derived tables
  in that step.
- A stream that has never had a packet has no watermark and no rows. Rows without a
  watermark are refused, as is a watermark with `seq` below 1. A whole content without a
  watermark is older than any packet. When accepted, it empties the copy and removes its
  progress row. A copy with no progress row counts as based.
- A whole content whose watermark is below the receiver's progress is refused. One at the
  receiver's own `seq` with another `id` is a divergence and is refused too: an ordinary
  whole content never overwrites a disagreement, also not after an upgrade. Two things
  replace regardless: the user's explicit repair ([sync.md](sync.md) section 4), and the
  project stream from a page machine with a higher number ([sync.md](sync.md) section 5).
- A machine never receives the whole content of its own machine stream.
- It serves: a new machine; a machine offline past the retention limit; every stream once
  after an upgrade (5.5); the project stream after the page machine changed and increments
  do not line up.

Owners rely on two properties. A replacement is one transaction. An increment only
continues its stream's history, so a copy of another history comes whole. N5 keeps both
properties when sending and applying in chunks, or states which guarantee changes.

### 5.5 Schema changes

- **Where the rule starts**: at the first release. Next's schema has never been in an
  installation, so until then a table's shape is changed in place, at version 1, and there is
  no step from an earlier, unreleased shape. A module that adds a local table or an index at
  version 1 registers a step the store runs at every open, after the migrations and in one
  local transaction (`Part::at_open`, code.md 4.1): it creates what is missing and brings a
  derived table up to date, so a store made before is upgraded when it opens, not refused.
  The same transaction then runs the derive steps and only then checks that every derived
  table is there. An open that migrates does all of this in the transaction of the migration
  that reaches the newest version, before it commits: the migration, the open steps, the
  derive steps and the checks are one transaction. A failure anywhere refuses the open with
  its reason and leaves the store as it was (its version, its rows, its packets).
- The schema is free to change. **[one-way]** for the rule that makes this possible:
  *sync requires equal versions, every machine runs the same migration locally, and after a
  migration every stream is sent whole once from its writer.*
- A migration is local, not captured, deterministic. It makes no ids and reads no clock.
- **A migration converts each row from that row alone.** It must not derive a value of the
  machine's own stream from another stream's rows: the copies would be equal row for row and
  the value stale. **[one-way]**
- After a migration a machine deletes all its packets. The store keeps only its own machine
  stream based. At every start of the page service, when the newest `hub` row names this
  machine and the checks in [sync.md](sync.md) section 5.1 allow it to serve, `sync` calls
  `rebase_own_project` before writing or forwarding P. A write to an unbased P is refused.
  For a copy whose progress still names an older schema:
  - no increment is applied to it and it is not forwarded,
  - until a whole content **that began at that stream's writer** replaced it. The page
    machine takes a writer's whole content and forwards that; it never forwards its own
    merely migrated copy.
- **What may use a copy that is not based**: the page shows it, marked stale. No action that
  must be sure of another stream's state uses it: `intent done`, taking up an input, starting
  a team from a delegation all wait.
- Each domain module's SQLite adapter registers its tables' shape per `schema_version` with
  the store ([code.md](code.md) sections 4.1 and 4.5). The store checks from that registry and holds no business
  rule.

## 6. Tables

A synced table has `owner` and `created_at` (UTC, RFC 3339). It has an `id` when its key is
the writer-made id; a table whose key is something else says so. `+u` marks a table with
`updated_at`. Types are `TEXT` unless said; `?` is nullable. Column names are **[two-way]**.

### 6.1 Project stream

**`hub`** — who the page machine is. Insert only.
`n` INTEGER (it goes up by one each time a machine takes the role), `machine_id`,
`how`: `first` / `switch` / `emergency` / `keep`. The row with the highest `n` holds
([sync.md](sync.md) section 5). **[one-way]**: the number.

**`counter`** — key: `name`, `owner`. `next` INTEGER. In P two rows: `ord`, and `arrival`
for the deliveries the page machine's side keeps. (Each machine has its own `arrival` row
in its machine stream: the table is registered for either kind of stream.)
The `ord` counter moves in the input's own transaction. Within the same copy of P, an input
that arrives has an `ord` above every input already here. The `arrival` counter moves in
the unit that gives a delivery its row ([delivery.md](delivery.md) section 4.1).

**`machine`** `+u` — `name`; `state`: `active` / `removed`.

**`project`** `+u`

| Column | |
|---|---|
| `title`; `state`: `open` / `archived` | |
| `manager_harness`, `manager_model?` | What the project's manager runs |
| `lead_harness`, `lead_model?` | Default for an intent's teamlead |
| `start_try` INTEGER | Raised when the user starts the manager again |

**`repository`** `+u` — one of a project's repositories. **A project has a list of them**; a
project with one repository is a list of one, with no special case. **[one-way]**

| Column | |
|---|---|
| `project_id`, `name` | The name is unique within the project (the unique index is `project_id`, `name`, `owner`) and is a plain directory name. **It is not `.local`, does not end in `.worktrees`, and is not changed after the repository is made**: the places follow from it |
| `source_kind`, `source`, `source_machine?` | **Its own code source**: `remote` with a URL; or `local` with a path and the machine it is on |
| `state` | `active` / `removed` |

**Where the code is.** There is no site: no directory is registered and none is checked.
**[one-way]** for the rule; the path is **[two-way]**.

| A repository's source | Which machine can work in it | Its place on a machine |
|---|---|---|
| A remote URL | Any registered machine | `<data>/repos/<project id>/<repository name>/`, fixed: **the base clone, used only to fetch, never worked in**. The teamlead itself clones and fetches there, makes worktrees beside it (below), works in them, **merges its line into the trunk when the manager or the user says so, pushes**, and removes the worktrees |
| A local path | That machine only | **The base is that path itself.** The teamlead makes worktrees of it, in the same worktrees place as for a remote (below), and merges there. Which machine is the page machine does not matter |

**The layout of the fixed place on a machine**, for one project:

```text
<data>/repos/<project id>/
  .local/                          one, at the project's level: machine-local files not in git
    <repository name>/             by convention, one repository's own files
    …                              by convention, what several repositories share, directly in .local/
  <repository name>/               that repository's base clone: fetched into, never worked in
                                   (absent for a local path: the base is that path)
  <repository name>.worktrees/     the worktrees the teamlead makes for that repository,
                                   for a remote and for a local path alike
```

- **A line says which repository it is in.** An intent may have lines in several
  repositories. A merge request and its result follow their line and carry the repository.
- **A line in a local-path repository can be made only by a team on that repository's
  machine**: `line add` refuses it elsewhere, with the reason. A team is on one machine, so
  an intent that needs such a repository must be delegated to that machine, and no intent
  can use local-path repositories of two different machines. The product does not know at
  delegation which repositories an intent will need: the manager sees each repository's
  source and machine and chooses; a wrong choice shows at the first `line add`, and the
  intent is then superseded onto the right machine.
- workriver runs no git. It tells the teamlead the place, in the brief.
- **The page machine needs no checkout of any project.** A manager works in an empty
  directory of its own, `<data>/projects/<project id>/`.
- **Files that are not in git** (installed dependencies, local configuration, secrets,
  caches) are not solved in this version. One convention only: `<data>/repos/<project
  id>/.local/`, at the project's level beside its repositories, is where such machine-local
  files of a project live, kept across worktrees: a repository's own in a subdirectory named
  after it (`.local/<repository name>/`), what several repositories share directly in it.
  The brief mentions it. There is no mechanism behind it, and nothing reads it.

**`intent`** `+u` — the project's half of an intent.

| Column | |
|---|---|
| `project_id`, `no` INTEGER | Display number, unique within the project among intents that have no successor. A successor takes the number of the intent it supersedes. A split gets a new number |
| `title`, `goal` | |
| `state` | `draft` / `delegated` / `done` / `abandoned` |
| `rank` INTEGER | Order within the project. A rank a request sets (W11) is within 2^52 either way, refused beyond (`rank.out_of_range`): the page reads it exactly, and one above the highest, as an append takes, never overflows |
| `size?` | `S` / `M` / `L`. From the to-do the intent was started from, or set on the intent (decision 130) |
| `machine_id?` | The machine it is delegated to; not changed after |
| `brief?` | The delegation note |
| `lead_harness?`, `lead_model?` | The teamlead's; copied from the project when the intent is made; the manager or the user sets it when the intent is made or delegated |
| `supersedes?`, `split_from?` | |
| `start_try` INTEGER, `start_by?` | Raised to start the team again; who raised it (`human` or the manager's agent id) |
| `human_try` INTEGER | The highest `start_try` the user asked for (`intent start-again` by the user); 0 when none. A start by the manager leaves it as it is. **A teamlead the user closed is started only when this is above `team.tried`** |
| `ranked_no` INTEGER | One above the highest of every intent, taken when the intent is made and whenever its rank changes. A reading in rank order (R4, the queue's tail) leaves out the intents whose `ranked_no` is above the highest there was when it began |
| `close_note?` | |

There is no range of worker models: a worker's harness and model are the teamlead's choice.

**`todo`** `+u` — one item of the project's roadmap: something that has not started
(decision 129).

| Column | |
|---|---|
| `project_id` | |
| `title`, `text` | `text`: a few sentences |
| `size?` | `S` / `M` / `L` |
| `rank` INTEGER, `ranked_no` INTEGER | Its place in the order of the project's to-dos. Both as an intent's, counted among to-dos (W18 bounds a rank as W11 does); a new or restored to-do is ranked one above the highest open one |
| `added_by` | `human`, or the manager's agent id |
| `state` | `open` / `started` / `archived` (decision 132: a to-do that leaves the list without being started is archived, never "dropped"); `archived` → `open` by `todo restore` (decision 135) |
| `intent_id?` | Set with `started`: the intent it became |

The project's to-dos are the `open` rows, in rank order. **Starting one is one transaction
in the project stream**: it makes an intent as `intent add` does (`draft`), with the to-do's
`title`, its `text` as `goal` and its `size`, sets the to-do `started` with that
intent's id, and writes the record card of [chat.md](chat.md) section 7 in the project
channel (`record_kind` `todo`, `record_id` the to-do, no recipient; decision 134), whoever
started it: written by workriver, as a task's card is (a post with no recipient is not the
user's or a manager's), its text naming who started it. No row is deleted through a stream: the to-do is gone from the list because
its state is no longer `open`. A to-do that is `started` is not written again. **An `archived` one may be restored** (`todo restore`, decision 135): it is `open` again, ranked at the end of the project's open to-dos. The archived ones are read newest first, by `todo(project_id, state, updated_at)`.
There is no second list: what a manager notes as unfinished
([runtime.md](runtime.md) section 7) are rows of this one, and the brief reads the open
ones.

**`merge`** `+u` — the manager's coordination of one merge request: `request_id`,
`request_sha` (the candidate commit the manager saw), `state`: `queued` / `turn` /
`returned`, `note?` (why it was sent back, or what to take in first), **`queue_no` INTEGER**
(its place in the order: one above the highest in the project stream, taken when the row is
made and not changed). The project's queue is read by `queue_no`, then by request id if
numbers are equal (section 3). It holds no result.

### 6.2 Machine streams

**`team`** `+u` — the execution half of an intent.

| Column | |
|---|---|
| `intent_id` | Key: `id`. One team per intent **per machine**; the page reads the one written by the machine the intent is delegated to |
| `state` | `starting` / `working` / `finished` / `stopped` / `failed` |
| `lead_agent_id?` | |
| `tried` INTEGER | The `intent.start_try` last taken up: at a claim, when a request starts nothing, and **at the arrival of a close of its teamlead**, which uses up the requests made before it |
| `fail_reason?` | Why the last start of its teamlead failed; emptied when the next start is claimed. With `failed`: why the team did not start. With `working`: why its teamlead's new start failed (the team stays `working`) |
| `handoff_message_id?` | Set by `team finish` only |

**`line`** `+u` — `intent_id`, `no`, `title`, **`repository_id?`** (which repository it is
in; empty, with the next three, for a line that produces no code), `branch?`, `base?`,
`worktree?`,
`state`: `open` / `closed` / `dropped`, `handoff_message_id?` (set by `line close` only).
A `branch` is checked when it is written (README section 5.3): never its `base`, and
`feat/`, `fix/`, `chore/` or `spike/` and a name. That prefix is the kind of the work; a
line whose branch is `spike/…` is a spike. No column says either.

**`task`** `+u`

| Column | |
|---|---|
| `intent_id`, `no`, `line_id?` | Task numbers start at 1 in each intent, including one that supersedes another |
| `kind` | `implement` / `review` / `gate` / `research` |
| `title`, `text` | |
| `state` | `todo` / `doing` / `delivered` / `dropped`; a gate: `todo` / `waiting` / `answered` / `dropped` |
| `agent_id?` | An `agent` row of the same machine; empty for a gate. A blind review's: set once, to the worker made for it (`agent.blind_task_id` is this task), and kept after close or drop |
| `blind` INTEGER | Set when the task is made and fixed thereafter. It decides which form of `task assign` the task takes ([permissions.md](permissions.md) T6, T6a) |
| `thread_root` | The system message posted when the task was made; its thread is the task's thread |
| `reviews?`, `reviewed_sha?` | A review: which task, which commit |
| `cause?` | The finding that led to it |
| `asked_harness?`, `asked_model?`, `ran_model?` | Copied from its agent at delivery: what it was started with, and what the harness reported it ran (empty when not reported) |
| `delivery_message_id?` | Set by `task deliver` only |
| `result?`, `answer_id?` | A gate: `pass` / `fail`, and the answer that completed it |

**`task_dep`** — key: `task_id`, `after_id`, `owner`.

**`evidence`** — `task_id`, `agent_id` (who added it: a blind worker reads only its own),
`command`, `result`, `commit?`. **`commit` is the head of the task's line when the task was
delivered** (the user's decision of 2026-12-06): written by `task deliver`, on that
machine, on each piece of the task's evidence that has none; a piece added later gets
the head as it is then; empty for a task with no line. It is recorded and shown, and
nothing is concluded from it: no rule calls evidence stale when the line moves on. A file
attached to it comes with attachments, not in N1; no column is kept for it now.

**`note`** — `intent_id`, `task_id?`, `agent_id`, `text`.

**`commit_link`** — not in N1.

**`finding`** `+u` — `task_id`, `no`, `level`, `text`,
`state`: `open` / `accepted` / `rejected` / `deferred`, `decided_note?`, `fix_task_id?`
(the first task made with this finding as its `cause`, for display; whether the finding is
handled is read from the tasks whose `cause` it is, README section 5.6).

**`merge_request`** `+u` — `line_id`, `intent_id`, **`repository_id`** (its line's, copied so
that the project's queue reads it without the line), `branch`, `head_sha` (the exact
candidate commit), `state`: `requested` / `withdrawn`.

**`merge_result`** — key: `request_id`, `owner`. **`repository_id`**, `request_sha` (the
candidate that was merged or tried),
`outcome`: `merged` / `failed`, `merged_sha?` (the resulting commit), `how?`
(`fast-forward` / `merge-commit` / `other`), `note?` (why it failed), **`with_turn`
INTEGER** (whether this machine's copy of the request's `merge` row said `turn` in the
transaction that wrote this row; written with the row and never updated, so no later change
of the `merge` row alters what the team saw). At most one per
request on a machine; the page reads the one written by the request's own machine.

**`delivery`** `+u` — one row per thing sent to an agent: its whole state
([delivery.md](delivery.md)). Key: `thing_id`, `owner`. In P when the agent is a manager,
else in the stream of the agent's machine (section 2). **Only a row whose `owner` is the
side the thing names is read.** **[one-way]** for: one row per thing, one `state` column,
the two numbers.

| Column | | Written by, and when |
|---|---|---|
| `kind` | `message` / `answer` / `stop` / `close` | At arrival. Never changes |
| `thing_id` | The id of the `message`, the `approval_answer` or the `agent_order`. For a thing written on its own side with no input row (a teamlead's stop or close, workriver's own close): an id made for it | At arrival. Never changes |
| `origin` | `row`: the thing has a row of its own. `local`: this row is the whole thing | At arrival |
| `by?` | For `local`: who asked (an agent's id, `workriver`) | At arrival |
| `recipient?`, `project_id`, `intent_id?` | A message: its recipient as written, and its channel, so that a role's unclaimed messages are found | At arrival |
| `agent_id?` | The agent. Empty while `unclaimed`, and in a `moot` for which the side found no agent | At arrival, or at the claim (row 3); emptied when a role's message goes back (row 9) |
| `generation?`, `turn?`, `request?` | The object as named. An answer: the generation and the request. A stop: the generation and the turn. A close: the generation. A message names none; its `turn` is the turn its evidence names (the echo, or the first output), set with `effect` | At arrival; a message's `turn` at row 21 |
| `order_no` INTEGER | The order number, **copied from the thing's own row** (for `local`: computed in the writing unit). It is here so that one index orders by it; the port's write refuses a value that differs from the thing's | At arrival. Never changes |
| `arrival_no` INTEGER | From this side's `arrival` counter | At arrival. Never changes, also when a role's message goes back to `unclaimed` |
| `state` | `unclaimed` / `waiting` / `handed` / `effect` / `no_effect` / `unknown` / `taken_back` / `moot` | The side that keeps it, by the rows of [delivery.md](delivery.md) section 4 and no other way |
| `reason?` | Why, for `no_effect` and `moot` ([delivery.md](delivery.md) sections 4.1, 5.1) | With the state |
| `handed_to?` INTEGER | The generation it was handed to | With `handed` (row 7), in the unit that commits before anything is sent. **Kept** when the delivery goes back to `waiting` (row 14a): it is then the last generation an attempt was recorded for and not made, and the delivery is handed only to a later one |
| `not_made` INTEGER, default 0 | How many times an attempt was recorded for it and shown not made ([delivery.md](delivery.md) B4, row 14a). The page shows it | Row 14a, plus one |
| `created_at`, `updated_at` | The table's own two times (section 6): `created_at` is the arrival, `updated_at` the last change of `state`. **"How long it has waited" is read from `created_at`; "held at an unconfirmed message for how long" from `updated_at` of the `handed` row.** For display only, on the keeper's clock; they order nothing | The store |

Indexes (the SQLite backend's; **[two-way]**):

| Index | Finds |
|---|---|
| (`owner`, `agent_id`, `order_no`, `arrival_no`) where `state = 'waiting'` | **The next for this agent that fits.** Read in order; the first row whose kind fits the situation is the one. A waiting stop or answer whose object ended was made `moot` in that object's own unit (row 9), so what is passed over is short, and every message has the same condition: the read stops at the first message when the sidecar is not free |
| (`owner`, `agent_id`, `handed_to`) where `state in ('handed', 'taken')` | What is in progress for an agent: the one message in progress (so no second is handed), what `owed` carries, and what a pass finds handed to a generation that is dead ([runtime.md](runtime.md) section 12.4) |
| (`owner`, `agent_id`, `generation`) where `kind = 'close'` and `state in ('waiting', 'handed')` | **The closes not ended**: whether a close of a generation arrived and is owed, and what the pass carries out for a generation the row shows closed or dead ([runtime.md](runtime.md) sections 12.4, 12.6) |
| (`owner`, `recipient`, `project_id`, `intent_id`, `arrival_no`) where `state = 'unclaimed'` | A role's messages when it gets a holder |
| On `message`: (`id`) where `void_at` is set | **The take-backs.** The keeper's reaction reads the things with `void_at` set and probes `delivery` by key for one that is `unclaimed` or `waiting` ([delivery.md](delivery.md) section 4.2). The rows are as many as take-backs were ever asked, each a click of the user. The hand and the claim do not use it: they read the one thing's `void_at` by its key |

**What went, and what stays because something else needs it.**

| Was | Now |
|---|---|
| `chat_delivery`; `approval_receipt`; `order_receipt` for a stop and a close | **Gone.** One `delivery` row each |
| `progress` and `result`, two columns, on those | **Gone.** One `state`. |
| A close's result `failed` with what is left | **Gone as a result.** What a close left is `agent.close_outcome`, as before; the close is `effect` when the harness is gone |
| The hand-over order (P first, then channel heads, then `created_at`, `id`) | **Gone.** The two numbers |
| `chat_settled`, `chat_settled_input` (local, derived) | **Gone.** `delivery_seen` (6.3) is the one bound that is left |
| The index on deliveries in progress per agent that served "is this agent busy" | **Gone** as that. The second index above serves "what is in progress" |
| `message.resend_of` | **Stays as built, never set** (decision 113) |
| `gate_receipt` | **Stays**: a gate answer is not sent to an agent |
| `order_receipt` | **Stays for a sweep only**: a sweep names processes and the machine's daemon carries it out. Its two columns stay ([inputs.md](inputs.md) section 1.2) |
| `approval` (the request, `pending` / `settled`) | **Stays**: a request goes from the agent to the user and is not a delivery |
| The fence in `agent` (`closed_by`, `closed_try`, and `closed_generation` written at a close's arrival) | **Gone** (the manager's decision from the base rules, 2026-12-03; [README](README.md) 3.4). "A close of (agent, generation) arrived and was not withdrawn" is the keeper's own close rows in `waiting`, `handed` or `effect`; who sent it is that row's sender (the user's first) |
| `closed_generation` and `close_outcome` in `agent` | **Stay**, as what a close left: written together, once per generation, when the close is accounted for |
| `agent_position` | **Stays**, one row per stream an agent's sidecar writes |
| `project.manager_closed_try`, `delivery.closed_try` | **Gone**: a close's arrival takes the mark of what was taken up (`team.tried`; a manager's `launch_try`) to the request counter, so a request made before a close is used up and no close keeps a counter |

**`agent`** `+u`

| Column | |
|---|---|
| `project_id`, `intent_id?` | A manager has no intent |
| `role` | `manager` / `teamlead` / `worker` |
| `blind_task_id?` | **The blind review this worker was made for.** Written with the row by `task assign --new` ([permissions.md](permissions.md) T6a) and never changed or emptied, by a new generation, a resume, the task's delivery or its drop. Empty for every other agent. It is what makes the agent a blind worker: the column identifies its principal and names the task whose thread it can read, and no other task can be assigned to it |
| `name`, `harness`, `model?`, `dir` | What it was started with |
| `runs_model?`, `runs_version?` | What the harness of the present generation reports it really runs; emptied when a new generation is claimed |
| `session?` | The harness's own session id; kept across generations, since a launch resumes it |
| `generation` INTEGER, `turn` INTEGER | The turn only goes up within a generation; a new generation starts at 0 |
| `launch_try?` INTEGER | A manager only: the project's `start_try` last taken up, at a claim of a generation and at the arrival of a close of it. Only a higher try starts the manager again: after a failed launch, and after a close |
| `start_error?` | Why the last launch failed; emptied when a new generation is claimed |
| `state` | `starting` / `idle` / `working` / `blocked` / `waiting_quota` / `lost` / `stopped` / `closed` |
| `state_since`, `quota_until?` | |
| `started_by` | An agent id, `human`, or `workriver` |
| `closed_generation?`, `close_outcome?` | The generation whose close is accounted for, and its outcome, JSON, of that close and of no other: three lists, `ended`, `alive`, `unverifiable` ([runtime.md](runtime.md) section 5), each process as pid, start time and marker, so that a sweep can name it. Written together in the unit that records the close's outcome (the sidecar's `closed`, the sweep's end, the daemon's own attempt); they stay until the next close is accounted for. **Who closed it is the close's delivery row's** (`by`): the row has no fence of its own |
| `ended_turn?` INTEGER | The latest turn of the present generation whose end the row recorded (S6's `turn_ended`, S2's `idle`). It stays when the row becomes `lost`, so a lost connection does not erase that the turn ended, and a stop of that turn is `moot` `turn_ended` from it ([inputs.md](inputs.md) section 2.4). Emptied when a new generation is claimed |

A start writes the row as `starting` with its new generation **before** anything is spawned:
that row is the launch's claim. A user's or teamlead's close while it is `starting` is a
waiting close: it is handed when its generation binds, before anything else. If the launch
fails at its deadline, the daemon carries the close out
([delivery.md](delivery.md) section 9). A new generation is
claimed only when the present one is known dead or its close is accounted for, so the row
never owes anything for a generation it has left ([runtime.md](runtime.md) section 12.4).

**`machine_harness`** `+u` — key: `machine_id`, `harness`, `owner`.

| Column | |
|---|---|
| `path?`, `version?` | The executable found and its version; empty when not installed |
| `models?` | JSON: the models the harness offers, when it says. For reference only; never used to refuse |
| `seen_at` | When it was last detected |
| `passed_version?`, `check_result?`, `check_summary?`, `checked_at?` | The behaviour test: the last version that passed; the latest run's outcome and, for a failure, its summary |
| `quota`, `quota_until?`, `quota_seen_at?` | `ok` / `exhausted`; the last limit met |
| `questions?` | Codex only: `on` / `off`, whether its question feature is set in the user's Codex configuration, read there read-only at the daemon's start and on "detect again"; empty when it cannot tell. The one value of that file that is kept ([sidecar.md](sidecar.md) 14.1.3) |

Written by the daemon at every start, on "detect again", and when a start fails because the
harness is missing. No polling.

**`reminder`** — key: `subject_id`, `kind`, `stage`, `idle_since`, `owner`. The subject is
the task for a reminder about a task its agent has (`todo` and assigned, or `doing`), the
agent for the others
([runtime.md](runtime.md) section 6).

**`attachment`** — `sha256`, `name`, `mime`, `size`, `held_by`, and the message it was
posted with: `message_id`. A reader may fetch it when it may read that message; the hash
alone gives nothing. Only this row is synced; the bytes stay on `held_by`.

### 6.3 Local, unsynced tables

| Table | Holds |
|---|---|
| `meta` | `machine_id`, `schema_version`, the app version, **`seen_hub_n`, `seen_hub_machine`**: the highest page machine this machine has seen, written before it acts on it; **`hub_dispute?`**: a number that this machine has seen held by two machines, until a higher one is seen ([sync.md](sync.md) section 5) |
| `packet`, `stream_progress` | Section 5 |
| `token` | [runtime.md](runtime.md) section 4 |
| `route` | (`machine_id`, `ssh`): how this machine reaches that one |
| `sync_state` | Per stream and peer: the last error, for the page |
| `agent_position` | `agents`' own, from N2: per agent and stream it writes (`agent_id`, `stream`: `machine` or `project`), the `generation`, the `file` (the identity of the sidecar's file the `seq` is in) and the `seq` of the last sidecar notice applied to that stream, written in the unit of that stream. A position naming another generation or another file is 0 in this one, and no position is set back. A notice is applied to a stream only above that stream's position, so a manager's M unit and P unit are each done once whichever of them failed; a new binding asks the sidecar for what follows the lowest of them ([sidecar.md](sidecar.md) section 3.5). A new generation starts at 0, while the sidecar's file and its `seq` run on across generations: a sidecar sends only the rows of its own generation, so a position of 0 never brings an earlier generation's `stopped` or `closed` |
| `agent_stuck` | `agents`' own: per agent (`agent_id`), the `file`, `generation` and `seq` of the sidecar report its bindings ended on (its `seq`, also for an outcome given again below the position), how many `bindings` in a row did, and the `error`. A binding that ends on it, a panic while it is applied included, counts one; a binding that ends normally, or that a taken `hello` replaced, breaks the streak (the row goes). From the third that one report is passed over, live or from the file: not applied, each stream's position moved past it, everything else applied, and the agent shows the report while that generation is the present one and its close is not accounted for ([sidecar.md](sidecar.md) section 3.5). A daemon that starts keeps the row. A row, not the consumer's memory, so that a binding's end that the consumer forgets still counts |
| `agent_unread` | `agents`' own: per agent (`agent_id`), the last `generation` known dead, and whether its sidecar file is `read` to its end. Written with the death, in the unit that records it, by every path that learns of it (an observation from any state, a launch that failed, the sidecar's own `stopped`, a claim that never ran), once per generation: `read` is set once the daemon's pass has applied that file's notices above the positions and the delivery module's `dead` is done ([delivery.md](delivery.md) section 5.2), or the file cannot be read at all; a death of the same generation recorded again owes nothing more, and the next generation's death owes its own read. While it is not read no new generation of the agent is claimed. It is not a cancellation: what waits for a stopped agent goes on to its next generation |
| `delivery_seen` | The SQLite adapter of `delivery`: how far arrival has looked, so that it reads no history again. **A take-back is not behind this bound**: `void_at` is an update of a row that may have arrived long ago, and it is read by the two reads of delivery.md section 4.2. One row per synced table that holds things (`message`, `approval_answer`, `agent_order`) and source: for what was written in P, the `ord` through which every thing that names this side has its delivery row; for messages of a machine stream, the local rowid of `message` through which the same holds. A row above the bound that names this side and has no delivery row is what arrives next, in that order |

| `chat_unplaced`, `chat_late`, `chat_placed`, `chat_noted` | The SQLite adapter of `chat`: the messages of each place with no order row here (`message_id`, `project_id`, `intent_id` and `thread_root` as empty text when absent, `ord`, `created_at`, `arrival`: the message's local rowid), indexed in the unplaced tail's order (chat.md section 3.1) and in the order of arrival, so that the tail and the arrivals a reader passed are read past a cursor and not found among the place's history; the messages whose body came in a later unit than their order row (`chat_late`: the message, its place and `arrival`), indexed in the order of arrival; every order row whose message is here (`chat_placed`: its place, `orderer` (the order row's `owner`), `pos`, `message_id`, `at_human`; keyed by place, owner and `pos`, the user's also on a partial index), so that a page of placed messages, the reply counts and the unread rows seek what can be shown and pass no order row whose body has not come, an order row joining it when the second of it and its message comes; and how far it has looked, one row per source table (`message`, `chat_order`): the local rowid through which every message without an order row is in `chat_unplaced`, every late body in `chat_late`, every order row has taken its message out, and every order row with its message here is in `chat_placed`. Chat's derive step brings it up to the bounds, looking only past them, in every unit that changes synced rows (data.md 5.4) |

`chat` registers the three as derived: a whole-content apply empties them and derives them
anew in its own unit. They are created, checked and rebuilt together: when any of their
tables or indexes is missing at open, all three are dropped, made again and derived from the
start, in the open's one transaction.

`delivery` registers `delivery_seen` as derived. It decides nothing: a whole-content apply
empties it (5.4), and arrival then looks from the start once, finding a delivery row for
everything that had arrived. The local rowid is the order in which rows came to this
machine, which is what "arrival" means; another backend gives that order its own way.

An agent's output and its sidecar's record of actions are in none of these: they are a file
of that agent ([runtime.md](runtime.md) section 3).

### 6.4 What does not exist

Nothing reads, imports or converts the present system's data, and no column or table is kept
for it.

An intent has no tags and no kind, and a line has no kind (decisions 130 and 131): the kind
of work is the prefix of a line's branch. There is no backlog beside the to-dos.
