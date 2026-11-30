# next, revision 3: ownership, streams, ids, tables, transactions, packets

**Status: FIXED NOW.** Segment N1 builds on this file. The main document is
[README.md](README.md). Chat's tables are in [chat.md](chat.md); the inputs' tables are in
[inputs.md](inputs.md). How packets travel between machines is direction only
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
- No SQL foreign key crosses streams. A row that refers to another stream's row holds its id
  only; the referred row may not have arrived yet, or may never arrive. Readers treat a
  missing row as "not here yet". **[one-way]**

## 2. Who writes what: by record, not by process

The stream of a row follows what the record is, not which process wrote it. **[one-way]**

| Record | Stream | Why |
|---|---|---|
| `hub`, `machine`, `project`, `site`, `intent`, `todo`, `merge` | P | Project-level decisions |
| Every input of the user: a channel message, `gate_answer`, `approval_answer`, `agent_order` | P | The user writes only on the page machine |
| The user's read position (`chat_read`) | P | The user's |
| A manager's business writes (an intent made, delegated, abandoned; a merge recorded) | P | The manager acts for the project |
| A manager's words in any channel, **also in the channel of an intent that runs on the page machine itself** | P | The manager's speech is the project's, wherever the intent runs |
| The order row (`chat_order`) of a message in the project channel | P | The page machine orders the project channel |
| `team`, `line`, `task`, `task_dep`, `evidence`, `finding`, `commit_link`, `merge_request`, `note` | M(team's machine) | The team's work |
| A teamlead's or worker's words, in an intent channel, a task thread, **or the project channel (a remote teamlead's handoff)** | M(that agent's machine) | An agent's speech belongs to the machine it runs on |
| The order row of a message in an intent channel or its threads | M(team's machine) | The team's machine orders its channel |
| `agent` (every agent, **the manager's too**) | M(the machine it runs on) | A fact about a process on that machine |
| `approval` (a request; **a manager's too**) | M(the agent's machine) | Raised by a process on that machine |
| Every receipt: `gate_receipt`, `approval_receipt`, `order_receipt`, `chat_delivery` | M(the machine that handles the input) | The handler's own record |
| A system message | The stream of the transaction that produces it | It is written with the record it shows |
| `machine_harness`, `reminder` | M(that machine) | Observed there |
| `attachment` | P when the user uploaded it; else M(the uploading agent's machine) | The uploader's |

So on the page machine two streams are written: P, and M(page machine) for what runs there.
The same machine, two streams, never mixed in one transaction (section 4).

## 3. Ids and display numbers

- Primary keys are UUIDv7, as text, made by the writing machine. **[one-way]**
- The command line and the API take full ids only. No prefixes, no `i12#7`. **[one-way]**
- Display numbers are how the page shows things, nothing else: an intent's `no` counts within
  its project (the page machine assigns it), a task's `no` within its intent (the team's
  machine), a finding's within its review task. **[two-way]**
- A message stores ids where it refers to an agent or a task ([chat.md](chat.md) section 2).
- A notice to an agent carries both the id and the display number.
- A commit's trailer is `Task: <task id>`.
- **An agent's id is stable for its whole life.** A restart or a resume raises its
  `generation`; turns count within a generation. `(agent, generation, turn)` names a turn;
  `(agent, generation, request)` names an approval request. **[one-way]**
- Order between rows written on different machines is never taken from ids or clocks. Where an
  order matters it is a stored integer assigned by one machine: `ord` for inputs
  ([inputs.md](inputs.md) section 1), `pos` for messages ([chat.md](chat.md) section 3).
  **[one-way]**

## 4. Transactions

1. **One write connection.** The store has one connection that writes. Every other
   connection is opened read-only; a write on one fails in SQLite. **[one-way]**
2. **One session per transaction.** Each local write transaction creates a session object
   on the write connection, attaches the synced tables, and destroys it at the end. A session
   is never shared by two transactions (the review's probe: a shared session puts the previous
   transaction's changes into the next packet). **[one-way]**
3. **One transaction, one stream, one packet.** The caller names the stream. Before commit
   the store takes the changeset, checks every change against section 5.2, and inserts one
   row into `packet`. The changeset and the changes commit together. A transaction that
   changed nothing in a synced table makes no packet. **[one-way]**
4. **Applying a received packet is not captured.** No session is attached while a packet is
   applied; the packet is stored as it came, with the stream's progress, in the same
   transaction.
5. **A write that needs both streams is two transactions.** The second is a reaction to the
   first: idempotent, keyed by the first record's id, safe to run again after a crash
   (examples in [chat.md](chat.md) section 3 and [inputs.md](inputs.md) section 1).
6. **No write transaction is held across an external wait** (a call to a sidecar, a child
   process, another machine). Accept in one transaction, act outside, record in another
   ([inputs.md](inputs.md) section 1).
7. **Chat joins the caller's transaction.** Chat's functions take the caller's open
   transaction; a message, its recipients, and the record that points at it commit together
   ([chat.md](chat.md) section 4). **[one-way]**
8. Every synced table has an explicit primary key, every column of it `NOT NULL`. The session
   extension ignores rows whose key is NULL.

## 5. Packets

### 5.1 Shape

```
packet(stream TEXT NOT NULL,      -- 'P' or a machine id
       seq INTEGER NOT NULL,      -- within the stream, from 1, no gaps
       id TEXT NOT NULL,          -- this packet's own UUID
       prev TEXT,                 -- id of seq-1 in this stream; NULL for seq 1
       schema INTEGER NOT NULL,   -- schema_version when written
       at TEXT NOT NULL, actor TEXT NOT NULL,
       changeset BLOB NOT NULL,
       PRIMARY KEY (stream, seq))

stream_progress(stream TEXT PRIMARY KEY,   -- every stream this machine holds
                seq INTEGER NOT NULL,      -- the last packet applied (or written, for own streams)
                id TEXT NOT NULL)          -- that packet's id
```

Both are local, unsynced tables. **[one-way]** for: per-stream consecutive `seq`; the chain
by `prev`; progress kept apart from the packets (so packets can be deleted).

- `stream_progress` moves in the same transaction as the write or the apply.
- **Packets are kept only to be sent.** A packet may be deleted once every registered
  machine has applied it. There is no promise that a stream can be replayed from 1, and no
  per-row history page. **[one-way]**
- What is kept for an offline machine has a limit (a count or an age, **[two-way]**). Past it
  that machine is sent the whole content when it returns (5.4).

### 5.2 The check, at a local write and at an apply

One function, both places. For each change in the changeset: **[one-way]**

1. The table is a registered synced table.
2. **Shape.** The change's column count and primary-key columns equal the registered shape
   of that table for the local `schema_version`. If not: stop. (The session extension skips a
   table it cannot match and reports success; so the shape is checked before apply.)
3. `INSERT`: the new row's `owner` equals the packet's stream (`hub` for P).
4. `UPDATE`: the existing row's `owner` equals the packet's stream; `owner` and the key do
   not change.
5. `DELETE`: refused.

A local write that fails the check rolls back (a program error). A received packet that
fails is refused whole and that stream stops for that peer, with the reason shown.

### 5.3 Applying an increment

In one transaction:

1. `packet.schema` equals the local `schema_version`; else refuse.
2. `seq` is progress + 1 and `prev` is the progress's `id`. A `seq` at or below progress with
   the same `id` is a repeat: skip. A gap: refuse and ask again from progress. The same `seq`
   with another `id`: the streams have diverged; stop and show.
3. The check of 5.2.
4. Apply the changeset. **Any conflict aborts**: nothing is overwritten. With one writer
   per row and packets in order, a conflict means a program error or a hand-edited database.
5. Store the packet; move `stream_progress`.

### 5.4 The whole content of a stream

When increments cannot line up, a stream is sent as **everything its owner currently owns**:
one changeset of `INSERT`s for every row whose `owner` is that stream, tied to a watermark
`(seq, id)`. **[one-way]** Same format, same connection, same apply function as an increment.

- It is built from a read transaction, so the rows and the watermark agree.
- Any machine that holds a stream can build its whole content at its own progress.
- The receiver, in one transaction and without capture: deletes its rows whose `owner` is
  that stream, applies the changeset through 5.2 and the same apply (conflict aborts), deletes
  its packets of that stream, sets `stream_progress` to the watermark.
- Increments continue from the watermark.
- A machine never receives the whole content of its own machine stream: what it owns stays
  its own.
- It serves: a new machine; a machine that was offline past the retention limit; a machine
  across an upgrade; a machine whose project-level data must be replaced after an emergency
  activation.

### 5.5 Schema changes

- The schema is free to change: tables and columns may be added, renamed, dropped.
  **[one-way]** for the rule that makes this possible: *sync requires equal versions, and
  every machine runs the same migration locally.*
- A migration is local, not captured, and deterministic: the same rows in, the same rows out,
  on every machine. It makes no ids and reads no clock.
- After a migration a machine deletes all its packets (they have the old shape) and keeps
  `stream_progress`. Peers that were in step continue with increments from the same progress;
  a peer that was behind receives the whole content.
- Each domain module registers its tables' shape per `schema_version` with the store
  ([code.md](code.md) section 4). The store checks from that registry; it holds no business
  rule.

## 6. Tables

Every synced table has `id`, `owner` and `created_at` (UTC, RFC 3339). A table has
`updated_at` only where a reader shows it; those are marked `+u`. Types are `TEXT` unless
said; `?` is nullable. Column names are **[two-way]**; which record lives in which stream is
section 2.

### 6.1 Project stream

**`hub`** — who the page machine is. Insert only; the newest row holds.
`machine_id`; `how`: `first` / `handover` / `emergency`.

**`machine`** `+u` — `name`; `state`: `active` / `removed`.

**`project`** `+u`

| Column | |
|---|---|
| `title`; `state`: `open` / `archived` | |
| `manager_harness`, `manager_model?` | What the project's manager runs |
| `lead_harness`, `lead_model?` | Default for an intent's teamlead |
| `worker_models` | Default range for an intent's workers: a JSON list of `{harness, model}` |
| `start_try` INTEGER | Raised when the user asks to start the manager again |

**`site`** `+u` — a project's checkout on a machine.
`project_id`, `machine_id`, `dir` (unique together); `approvals`: `ask` / `auto`;
`state`: `registered` / `removed`.

**`intent`** `+u` — the project's half of an intent.

| Column | |
|---|---|
| `project_id`, `no` INTEGER | |
| `title`, `goal` | |
| `state` | `draft` / `delegated` / `done` / `abandoned` |
| `rank` INTEGER | Order within the project |
| `site_id?` | Where it is delegated; not changed after |
| `brief?` | The delegation note; the project's working rules go in here |
| `lead_harness?`, `lead_model?`, `worker_models?` | This intent's settings; copied from the project when the intent is made; set by the manager or the user. `worker_models` may be changed later too: `agent start` checks the range as it is then |
| `supersedes?`, `split_from?` | |
| `start_try` INTEGER | Raised when the user or the manager asks to start the team again |
| `close_note?` | |

**`todo`** `+u` — `project_id`, `intent_id?`, `text`, `state`: `open` / `done`.

**`merge`** `+u` — the manager's handling of a merge request.
`request_id` (unique), `request_sha`, `state`: `queued` / `merged` / `returned`,
`merged_sha?`, `how?` (`fast-forward` / `merge-commit` / `other`), `note?`.

The order of the merge queue is the order the manager queued (`created_at` on one machine);
there is no `rank`.

### 6.2 Machine streams

**`team`** `+u` — the execution half of an intent. At most one per intent.

| Column | |
|---|---|
| `intent_id` (unique), `site_id` | |
| `state` | `starting` / `working` / `finished` / `stopped` / `failed` |
| `lead_agent_id?` | |
| `tried` INTEGER | The `intent.start_try` it last acted on |
| `fail_reason?` | |
| `handoff_message_id?` | Set by `team finish` only |

**`line`** `+u` — `intent_id`, `no`, `title`, `branch?`, `base?`, `worktree?`,
`state`: `open` / `closed` / `dropped`, `handoff_message_id?` (set by `line close` only).

**`task`** `+u`

| Column | |
|---|---|
| `intent_id`, `no`, `line_id?` | |
| `kind` | `implement` / `review` / `gate` / `research` |
| `title`, `text` | |
| `state` | `todo` / `doing` / `delivered` / `dropped`; a gate: `todo` / `waiting` / `answered` / `dropped` |
| `agent_id?` | An `agent` row of the same machine; empty for a gate |
| `blind` INTEGER | |
| `reviews?`, `reviewed_sha?` | A review: which task, which commit |
| `cause?` | The finding that led to it |
| `harness?`, `model?` | Copied from its agent at delivery, for display |
| `delivery_message_id?` | Set by `task deliver` only |
| `result?`, `answer_id?` | A gate: `pass` / `fail`, and the answer that completed it |

**`task_dep`** (`task_id`, `after_id`; both are the key) · **`evidence`** (`task_id`,
`command`, `result`, `attachment_id?`) · **`commit_link`** (`task_id`, `sha`, `subject`) ·
**`note`** (`intent_id`, `task_id?`, `agent_id`, `text`).

**`finding`** `+u` — `task_id`, `no`, `level` (`P1`/`P2`/`P3`), `text`,
`state`: `open` / `accepted` / `rejected` / `deferred`, `decided_note?`, `fix_task_id?`.
Only the teamlead decides.

**`merge_request`** `+u` — `line_id`, `intent_id`, `branch`, `head_sha`,
`state`: `requested` / `withdrawn`.

**`agent`** `+u`

| Column | |
|---|---|
| `project_id`, `intent_id?` | A manager has no intent |
| `role` | `manager` / `teamlead` / `worker` |
| `name`, `harness`, `model?`, `dir` | What it was started with |
| `runs_model?`, `runs_version?` | What the harness reports it really runs |
| `session?` | The harness's own session id |
| `generation` INTEGER, `turn` INTEGER | |
| `state` | `starting` / `idle` / `working` / `blocked` / `waiting_quota` / `lost` / `stopped` / `closed` |
| `state_since`, `quota_until?` | |
| `started_by` | An agent id, `human`, or `workriver` |
| `close_outcome?` | JSON |

**`machine_harness`** `+u`

| Column | |
|---|---|
| `machine_id`, `harness` (unique together) | |
| `path`, `version` | The executable really used and its version |
| `checked_version?`, `check_result?`, `check_summary?`, `checked_at?` | The behaviour test: `passed` / `failed`, and a failure's summary |
| `quota`, `quota_until?`, `quota_seen_at?` | `ok` / `exhausted`; the last limit met, nothing more |

**`reminder`** — (`subject_id`, `kind`, `stage`, `idle_since`; all four are the key). One row
per reminder sent, so none is sent twice ([runtime.md](runtime.md) section 6).

**`attachment`** — `sha256`, `name`, `mime`, `size`, `held_by` (the machine that has the
bytes), and where it belongs: `project_id`, `intent_id?`, `thread_id?`. Only this row is
synced; the bytes stay on `held_by`.

### 6.3 Local, unsynced tables

| Table | Holds |
|---|---|
| `meta` | `machine_id`, `schema_version`, the app version |
| `packet`, `stream_progress` | Section 5 |
| `token` | [runtime.md](runtime.md) section 4 |
| `route` | (`machine_id`, `ssh`): how this machine reaches that one |
| `sync_state` | Per stream and peer: the last error, for the page |

An agent's output is in none of these: it is a file of its own
([runtime.md](runtime.md) section 3).

### 6.4 What does not exist

Nothing reads, imports or converts the present system's data, and no column or table is kept
for it. The switch to the new system is complete and direct.
