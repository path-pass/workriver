# next: the files, ids, transactions, tables

**Status: FIXED NOW.** Segment N1 builds on this file. The main document is
[README.md](README.md); how the parts meet is [services.md](services.md). Chat's tables are
in [chat.md](chat.md); the inputs' tables are in [inputs.md](inputs.md); what a delivery
is and how its row moves is [delivery.md](delivery.md), and its table is in section 6.1
here.

Each decision is marked **[one-way]** (hard to reverse once built on) or **[two-way]**
(cheap to change later).

## 1. The files

| File | Where | Written by | Holds |
|---|---|---|---|
| **The main file** | The data service, on the always-on machine | The data service | Every record but the output (section 6.1) |
| **The output file** | Beside the main file | The data service | The agents' output (section 6.2) |
| **The machine's record**, `machine.sqlite` | Each machine | Its machine service | Its own acts and the commands it keeps (section 6.3) |
| **An agent's file** | The agent's machine | Its sidecar | Its events, with `raw`, and its entries, one per delivery it was given ([sidecar.md](sidecar.md) section 4) |

- **Every row has one writer** ([services.md](services.md) S1). **[one-way]** Only the data
  service opens the two files, and all their SQL is in its store package (U6). A
  sidecar's own SQL is in the sidecar's package (U6).
- **A row ends by a state; none is deleted** in this version. **[one-way]** The copy of the main
  file that a backup keeps is without `session`, `token` and `account`: their rows are deleted from
  the copy, over a connection of its own, and never from the file ([runtime.md](runtime.md) 6.2).
- While a backup copies the main file the copy is beside the files, as `backup.part`. It loses that
  name once it is whole, and is read from its handle; what a kill left the next start removes.
- An attachment's bytes are in a directory beside the two files (services.md U22).

## 2. What a row says of its machine

Nothing in a row says which machine wrote it. Where the model needs a machine, a column
names it. **[one-way]**

| Record | The column | Set |
|---|---|---|
| `intent` | `machine_id`: where its team runs | At its delegation, and again only when its team has finished and it is opened again on another machine (permissions.md W13). An intent whose machine is removed before that is superseded and its successor delegated (permissions.md W15, W12; [services.md](services.md) 6.5) |
| `agent` | `machine_id`: where it runs | A manager's: its own field, the always-on machine when its row is made, changed by the user while it is closed or stopped (decision 185; [permissions.md](permissions.md) W2a). A teamlead's: its intent's, changed with it. A worker's: its intent's when it was made |
| `manager_move` | `old_machine_id` | The previous assignment of a manager or a teamlead, recorded at the first move before a new claim |
| `machine_harness` | `machine_id`, in its key | By what that machine reports |
| `sweep` | `machine_id`, the machine whose processes it names ([inputs.md](inputs.md) section 2.4). No other input row names a machine: its target's row does (inputs.md 1.1) | When written |
| `repository` with a local path | `source_machine` | When the repository is made |

- A team, its lines and worktrees, its tasks' agents and a merge's result are on its
  intent's machine.
- No machine column decides where a repository lives: a repository is exchanged through
  its remote, and one repository's work can be on several machines (U23).
- **A project is on no machine** (decision 185): the machine is its manager's. **When a
  manager's machine changes** (W2a), it stays the same agent row; the unit that changes
  it empties its `session`, so its next start opens a new session, as any start without
  one does. This same write ends all its tokens and inserts into
  `manager_move(agent_id, next_generation, old_machine_id)`. The key is the first two
  columns. The next generation is one above the last **claim**, including a failed
  launch. A second move before another claim keeps the first row for that key.
  **A teamlead moves in the same way** when its finished team's intent is opened again on
  another machine (W13): the same writes, in the unit that changes the intent's machine.
- **Owner of a start.** For an issued generation g (1 through the last claim),
  `agents::start_machine` takes the old machine of the first move whose next generation
  is strictly greater than g, else the current machine. This also covers a return to
  the original machine. An unissued start has no owner.

## 3. Ids and display numbers

- Primary keys are UUIDv7, as text, made by the writer. **[one-way]**
  **They are made by the `uuid` crate** (`Uuid::now_v7()`, lower-case hyphenated text), in
  one function that every module calls; the three hand-written generators (the store's, the
  chat adapter's, the binary's) go. The crate orders the ids one process makes by their
  creation, also when the clock steps back while it runs. What remains: across a restart
  of the data service during a step-back, an id made after can sort before one made
  earlier. Nothing rests on it: no order that matters is taken from ids (below).
- The command line and the API take full ids only. No prefixes, no `i12#7`.
- Display numbers are how the page shows things, nothing else. **[two-way]**
- A message stores ids where it refers to an agent or a task ([chat.md](chat.md) section 2).
- **An agent's id is stable for its whole life.** Each start of it has a number, one above
  the one before (the column `generation`); turns count within a start. `(agent, start,
  turn)` names a turn; `(agent, start, request)` names an approval request; `(machine, pid,
  start time, marker)` names a process. An input names its exact target with these.
  **[one-way]**
- **No order is taken from ids or clocks.** Where an order matters it is a stored integer
  given when the row is written: `pos` for messages ([chat.md](chat.md) section 3.1); for
  deliveries the order number and the written number ([delivery.md](delivery.md) section
  5); for an agent's output the order of its files and the `seq` in each (section 6.2).
  **[one-way]**

  **Held, the user's decision of 2026-12-13 («a»).** Even with one writer, an id
  or a clock must never decide which row to use. Display orders stand.
  `gate_answer.no` and `sweep.no` stay.
  The manager reads “display orders stand” as including the five latest task
  notes in a teamlead's brief, since nothing acts on which five appear.

  The three lists used to pick an agent's task for system messages, restart
  notices and “needs you” are ordered by `task.no`.

  Of the six `LIMIT 1` reads that picked a row by id or time:

  - A waiting gate names its card by `task.card_message_id`.
  - A worker claim asks only whether the name is taken in the intent. The check
    and the insert share one write unit (T14 and T6a). A closed agent keeps its
    name. There is no such check for a manager, one per project by a unique index.
  - The development generator can put its three workers with unusable harnesses
    in any live intent on the first machine. It reuses the one whose teamlead
    received `HOLD`. Only one worker has restarted without a close. The generator
    finds it among the live workers it already has.
  - The read of the user's standing token still orders by creation time and
    secret. It goes with the standing token.

## 4. Transactions

These are the rules of the SQLite backend. A domain reaches them through its storage port and
a unit of work ([code.md](code.md) section 4.5), never through the connection.

1. **One write connection per file.** Every other connection is opened read-only; a write
   on one fails in SQLite. The output file is written in units of its own: a page of
   output and its position ([services.md](services.md) 8.1). **[one-way]**
   On stop, after the HTTP runtime has shut down and the consumer's thread has been
   joined, the node closes its two write connections (`workriver.sqlite` and the output
   file) and releases their `.writer` claims. A later write on either fails with
   `Closed`; neither is reopened.

   **Reads share a pool of read-only connections**, at most eight for a file, kept from one
   read to the next: opening one cost about 8 ms while an agent's backlog was sent, a kept one
   0.1 ms.
   - One is opened when a read first needs it, and closed after ten minutes unused.
   - Each read sees the newest commit. A connection left inside a transaction would show its
     next reader what was there when that began: it is closed and given to nobody.
   - With all eight in use a read waits for one as long as for a lock, 5 s, and then fails as
     unavailable. A file that cannot be opened is reported by a read after that time too; the
     service's start opens the file itself first and reports it at once.
   - On stop they are closed before the write connection. With no read in use, this is then the
     last one and folds the log into the file; else the log stays beside it, and the next
     opening folds it in. A later read fails with `Closed`.
   - **The files are not replaced or removed while a service runs**: a kept connection would
     go on reading the old one. Nothing does so today, and this version has no restore
     ([services.md](services.md) U19); one would stop the service first.

   A backup reads the main file over a read-only connection of its own, for it holds it longer
   than a read does ([runtime.md](runtime.md) 6.2).
2. **No write transaction is held across an external wait.** Accept in one transaction, act
   outside, record in another ([inputs.md](inputs.md) section 1).
3. **Chat joins the caller's transaction** ([chat.md](chat.md) section 4): the caller passes
   its unit of work, an opaque handle ([code.md](code.md) section 4.5). **[one-way]**
4. **What the store checks when it opens, before a migration and after each step**
   **[one-way]**: every registered table exists with exactly the registered columns, in
   order, and its key, in order. No table is `WITHOUT ROWID`: SQLite's update hook, from
   which the store notes the tables a write changed, is not called for such a table's rows,
   so their changes would send no notice. A database that fails is not opened.

A write returns the caller's result. After commit, the SQLite backend's `on_commit` hook
reports the tables the unit changed (as SQLite's update hook noted them) to the owners'
adapters, which turn them into their owners' change notices: the kind of what changed, and
nothing of where ([services.md](services.md) U21; [code.md](code.md) section 4.5). Beside
them it hands on what the unit raised (`Unit::raise`: a value whose type is its kind, such as
the thing a delivery row was written or voided for, [runtime.md](runtime.md) 12.1), to each
listener as the type it was raised as; a unit that rolls back raised nothing. Nothing else of a write is captured for it.

## 5. Schema changes

**The first schema of each file is released: it stays as it is**, and so does every later one
once it is in the branch `main`: a trial version made from there may have taken a user's file
through it.
Every schema change needs a new version or sidecar format. Removing an allowed value
or narrowing its range counts too, even if only the reader changes. It could leave old
rows unreadable.

The test `first_schema_is_kept` creates all four files at version 1 with the production code
in a temporary directory. It compares all non-null SQL from `sqlite_schema` (tables, indexes,
triggers and views) in a fixed order, byte for byte, with
`crates/workriver/src/store/__fixtures__/*-schema-1.sql`.
This catches changes to types, constraints and indexes that the data service's checks
at open (section 4 item 4) would miss. It cannot detect a change to a reader alone.
`second_schema_is_kept` does the same for the main file at version 2, with
`main-schema-2.sql`, `third_schema_is_kept` at version 3, with `main-schema-3.sql`,
`fourth_schema_is_kept` at version 4, with `main-schema-4.sql`, and `fifth_schema_is_kept` at
version 5, with `main-schema-5.sql`. `newest_schema_is_kept` does it for the version that is not in
`main` yet, with `main-schema-newest.sql`.

**Until a version is in `main`**, a change may still edit its step, and its number is its place in
`versions()` of `store/schema.rs` and written nowhere else: another branch may take it first.
Recreate any affected development databases, and write its SQL file again:

```sh
WORKRIVER_SAVE_SCHEMA=1 cargo test -p workriver --lib newest_schema_is_kept
```

The test deliberately fails after saving the file. Review the SQL changes, unset
`WORKRIVER_SAVE_SCHEMA` and run the test again. Once the version is in `main` its file and its test
get its number, as those of the versions before it have.

**The main file's newest version adds `job` and `job_run`.** Version 2 added `project_rules`, version 3 the column
`project.merge_yes`, `user` in every project there was, version 4 `schedule`, version 5 the table `question`, a row for every
card there was, and no recipient any more on such a card and on a suggestion of the rules (section 6.1).

### Main, output and machine databases

The main and output files each have their own `schema_version` in `meta`. The store runs
each step in one transaction with the version update and the check against that version's
registered tables ([code.md](code.md) sections 4.1 and 4.5). No older program opens the file
after that, so the installer asks before an upgrade would take a step, and gives the command
for a copy ([services.md](services.md) section 10). The machine service writes
no version today. On its first upgrade, treat SQLite's default `PRAGMA user_version` of
0 as version 1.

A change takes four steps for each affected database in this group. N is the new version.

1. Write the step from the version before to N, including any conversion of old values.
   The program makes no backup before it ([services.md](services.md) U19). A step that fails leaves
   the file at the version it had, and the next start runs it again.
   There is no way back by the program: an older one refuses a newer file (`SchemaTooNew`). The one
   way is a copy that the user makes before the upgrade, when the installer asks
   ([services.md](services.md) section 10), and loses all that is recorded after it. It serves a
   workriver on one computer, where the copy has the machine's record too. Where machines have
   joined, it is behind what they recorded, and the service pauses work or refuses their commands
   ([machines.md](machines.md) 7.3).
2. Register version N's tables. In the main store an owner whose tables change has its
   released registration (`V1`) and the current one (`TABLES`), whose commits tell the page;
   `store/schema.rs` lists which of the two each version takes.
3. Save the new `*-schema-N.sql` and check every version at its own step. Keep the SQL of the
   versions before and their steps intact.
4. Test the upgrade by filling every table of a file made from the kept SQL, upgrading and
   reading every row back. A new store runs the same steps starting at version 1.
   The tests of `check-data` and of the installer begin at version 1 and need nothing, but for a
   step that renames, removes or converts what version 1 had: `packaging/test/first.cjs` then says
   how its rows go back.

### Sidecar files

`sidecar-schema-1.sql` freezes **format 3**, recorded as `format` in `meta`.
Today's readers and writers reject other formats ([sidecar.md](sidecar.md) section 4.1).
The next format is 4. Never upgrade an existing sidecar file in place. Future readers
must continue to read format 3 files for closed agents. Before the first format
change, decide how to restart an agent whose file uses the old format.

## 6. Tables

A table has an `id`, its key, and `created_at` (UTC, RFC 3339); a table whose key is
something else says so. `+u` marks a table with `updated_at`. Types are `TEXT` unless said;
`?` is nullable. Column names are **[two-way]**.

**What the rows of one table must keep to is held by the table**, as `NOT NULL`, `CHECK` or a
unique index, and no read looks for it again: a write that breaks it is refused. "The table
holds it" below marks these.

### 6.1 The main file

Chat's tables ([chat.md](chat.md)) and the inputs' ([inputs.md](inputs.md)) are in it too.

**`account`** — the user's account ([services.md](services.md) 4.2). One row: `name`,
`password_hash` (the PHC string, including a fresh salt). Its fixed key is `user`.
The data service makes it and sets its password through `workriver account password`
on the always-on machine. A replacement keeps the name and creation time.

**`session`** — one sign-in to the page (services.md 4.2). The manager chose a
record like the others. Its `id` is the bearer, 32 random bytes in lower-case hex.
There is only one account. `used_at` starts at creation and advances on use at most
once an hour. Sign-out and password change set `ended_at`? and `end_reason`?.
Thirty days of inactivity end it on read without writing a state. A session is
never deleted. Neither a restart nor another sign-in ends it.

**`machine`** `+u` — made by the user's act (services.md 5.1); the always-on machine's
row is made by the data service at its first start, with the id it reads from its
configuration, and cannot be removed (services.md section 10).

| Column | |
|---|---|
| `name` | |
| `local` INTEGER | 1 on the one row made at the data service's first start, 0 on every machine added on the page. Set once at registration. A unique index admits at most one 1 (services.md 10) |
| `state` | `active` / `removed`. Only an `active` machine is served (services.md 6.5) |
| `heard_at?` | The data service's time of registration until the first opening, cleared on binding, then the time the current connection ended if recorded. Only the live bindings say which machines are connected. At startup fill an active row still empty with the startup time (machines.md 7.1) |
| `version?` | The machine service version from the last accepted opening, for display only. An opening without it leaves it empty |
| `service_start?` | The identity of the start of its machine service last handled. A connection that carries another is that service started again, handled once (services.md 5.3) |
| `command_table?`, `command_seq` INTEGER | The identity of the machine's command table (section 6.3) and the last command decided, initially 0 |
| `command_mark?`, `command_outcome?` | The command's mark and its serialized result or refusal, both initially null. The caller's unit replaces the position, mark and answer together. Only the last decision is kept. A refusal includes `notified`, set in the unit that posts its one notice (services.md section 7) |

**`counter`** — key: `name`. `next` INTEGER. One row, `delivery`: the written numbers of
deliveries, moved in the unit that writes a delivery's row ([delivery.md](delivery.md) R4).

**`project`** `+u`

| Column | |
|---|---|
| `title`; `state`: `open` / `archived` | |
| `manager_harness`, `manager_model?` | What the project's manager runs |
| `lead_harness`, `lead_model?` | Default for an intent's teamlead |
| `start_try` INTEGER | Raised by the user's `project start-again`. The manager's `agent.launch_try` is the request last taken up |
| `merge_yes` | Whose yes a new merge request needs when its line and commit have no merge gate: `user` (the default) or `none` (README section 5.6). Written by the user alone (W2). Since version 3, so the last column |

**`project_rules`** `+u` — one version of one of a project's three texts of rules: what the
user wants its agents to keep to. What a row holds never changes after it is written, but for
its state.

| Column | |
|---|---|
| `project_id` | |
| `audience` | Which of the three texts, by who is given it: `everyone` (the manager, the teamleads and their ordinary workers), `leads` (the manager and the teamleads) or `manager` |
| `no` INTEGER | 1, 2, 3 … for that text of the project, over all its rows, suggestions included: the version the user and the agents see, so the versions in force can skip one. Unique in the project and audience |
| `text` | Empty when the user took the rules away, which is a version as any other |
| `state` | `proposed` / `in_force` / `past` / `declined` / `outdated`. At most one row of a project and audience is `in_force`, and at most one `proposed` (two partial unique indexes) |
| `agent_id?`, `message_id?` | The manager that suggested it, and the message that carries the suggestion: both or neither. None for a text the user wrote |

```
the user saves:       (new) ------------> in_force --> past       (by the next one in force)
the manager suggests: (new) --> proposed --> in_force             (the user accepts)
                                         --> declined             (the user declines)
                                         --> outdated             (another text came in force, or a newer suggestion)
```

- **The three are apart**: each has its own numbers, its own version in force and its own open
  suggestion. A change is to one of them, so moving a rule from one to another is two.
- **Version 0** means that the text was never in force, and nothing else. A text the user emptied
  keeps its number, so an old window or an old command cannot pass for a fresh one.
- **What the number holds off.** The user's save names the version it was started from, and a
  manager's suggestion the newest number of all ([permissions.md](permissions.md) W2b, W2c). So
  neither puts an old text back unseen, and a suggestion that was kept on a machine the manager
  has since left, or is given again after a lost answer, pushes nothing newer aside. An answer of
  the user's makes no new number: a corrected text that crosses it is taken and waits as any
  suggestion, its change shown against the text then in force.
- **Length.** At most 16 KiB as JSON, quotes and escapes included: the bound of a body in a
  brief ([agents-cli.md](agents-cli.md) section 6), by the same constant, so that a brief shows
  each whole.
- **One normal form**, before a text is compared and measured: line ends and the separators
  U+0085, U+2028 and U+2029 become `\n`; other control characters go, but for the tab; the
  characters that hide or reorder text go, by the function that takes them out of a message
  (`clean` of the chat crate); white space at the end goes, and a text that shows nothing is the
  empty one. So the stored text, the one the user reads and the one a brief prints are the same.
  Such a character is removed and not refused: it comes with a text pasted from elsewhere, and
  nobody can look for what does not show. What `clean` leaves, the joiners that emoji and some
  scripts need, the spaces that could pass for the plain one and a few rare ones, the page marks in
  a change it draws ([page.md](page.md) 4).
- The row in force is ended before the next one takes its place; it is in force since its
  `updated_at`. The history is kept. The page does not show it.

**`schedule`** `+u` — an instruction to the project's manager and when it is due
([runtime.md](runtime.md) 6.1). Since version 4.

| Column | |
|---|---|
| `project_id` | |
| `text` | The instruction, in the one normal form of a rule's text, not blank, at most 8 KiB of UTF-8 |
| `daily_at?`, `zone?` | Every day at `HH:MM` in that zone, by its IANA name |
| `every_minutes?` | Or every so many minutes of real time: a multiple of 30 from 30 to 1440. The page shows hours. The table holds a row to one of the two shapes, whole |
| `counts_from?` | UTC: when the rule was put in force, or the schedule resumed. None exactly in a suggestion's states |
| `state` | `active` / `paused` / `deleted`; of a suggestion `proposed` / `declined` / `outdated` |
| `agent_id?`, `message_id?` | The manager that suggested it, and the message that carries the suggestion: both or neither |
| `next_at?` | UTC: when the next run is due. There exactly while it is `active` |
| `last_message_id?` | The last run. Whether it has ended, and how, is its delivery's |

```
the user makes one:   (new) --> active <--> paused --> deleted   (also from active)
the manager suggests: (new) --> proposed --> active              (the user accepts)
                                         --> declined            (the user declines)
                                         --> outdated            (the manager's correction took its place)
```

- **A suggestion's text and rule never change**, so an answer names the suggestion alone, and what
  comes in force is what the user was shown. Its time counts from the acceptance, however late.
- **Bounds.** A suggested text takes at most 2 KiB, for the user reads it whole, and at most five of
  a project are `proposed` at once. W43 holds both in its unit, the table neither.
- **A suggestion retires no other** but the one its `--replaces` names, while that one is `proposed`.
  So one that a machine kept in a cut, and hands in late, takes nothing newer away.
- An accepted one keeps `agent_id` and `message_id`: where it came from. Its words are the user's
  from then on, and the page no longer gives them as the manager's.

**`job`** `+u` — a standing order of the user's to workriver itself, without an agent and in no
project: what it does, and when ([runtime.md](runtime.md) 6.2).

| Column | |
|---|---|
| `kind` | `backup`. At most one that is not deleted (a partial unique index) |
| `state` | `active` / `paused` / `deleted` |
| `daily_at?`, `zone?` | As in `schedule`. A backup has both: the table holds it |
| `next_at?` | UTC: when the next run is due. There exactly while it is `active` |
| `what` | JSON: what it does, and nothing secret. Of a backup: `folder`, the user's, resolved; `set`, the id that the folder's `about.json` has too; `copies`, how many copies of the database stay, 1 or more |

**`job_run`** `+u` — one carrying out of a job.

| Column | |
|---|---|
| `job_id`, `no` INTEGER | `no` is its place among the job's runs, from 1, given in the unit that writes the row. The pair is unique |
| `due_at` | The time it stands for; of a run by hand, the time of the press |
| `by` | `time` / `user` |
| `what` | The job's `what` when the run was made: what the user ordered, whatever is changed later |
| `state` | `waiting` / `running` / `done` / `failed`. At most one run of a job has not ended (a partial unique index) |
| `begun_at?`, `ended_at?` | |
| `said?` | JSON, there exactly when it has ended: the counts a run tells, or why it failed, a fixed name with its values. No text of a program |

Every run's row stays. Only the data service ends one, and only from `waiting` or `running`: a
result that comes later changes nothing.

**`repository`** `+u` — one of a project's repositories. **A project has a list of them**; a
project with one repository is a list of one, with no special case. **[one-way]**

| Column | |
|---|---|
| `project_id`, `name` | The name is unique within the project (the unique index is `project_id`, `name`) and is a plain directory name. **It is not `.local`, does not end in `.worktrees`, and is not changed after the repository is made**: the places follow from it |
| `source_kind`, `source`, `source_machine?` | **Its own code source**: `remote` with a URL; or `local` with a path and the machine it is on |
| `state` | `active` / `removed` |

**Where the code is.** There is no site: no directory is registered and none is checked.
**[one-way]** for the rule; the path is **[two-way]**.

| A repository's source | Which machine can work in it | Its place on a machine |
|---|---|---|
| A remote URL | Any joined machine | `<data>/repos/<project id>/<repository name>/`, fixed: **the base clone, used only to fetch, never worked in**. The teamlead itself clones and fetches there, makes worktrees beside it (below), works in them, **merges its line into the trunk when the manager or the user says so, pushes**, and removes the worktrees |
| A local path | That machine only | **The base is that path itself.** The teamlead makes worktrees of it, in the same worktrees place as for a remote (below), and merges there |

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
- **A manager needs no checkout of any project.** It works in an empty directory of its
  own, `<data>/projects/<project id>/`, on its machine.
- **Files that are not in git** (installed dependencies, local configuration, secrets,
  caches) are not solved in this version. One convention only: `<data>/repos/<project
  id>/.local/`, at the project's level beside its repositories, is where such machine-local
  files of a project live, kept across worktrees: a repository's own in a subdirectory named
  after it (`.local/<repository name>/`), what several repositories share directly in it.
  **The teamlead's brief says what it is for, under its path** (the user, 2026-12-31): big
  files and local settings have one copy here for all branches on this machine; the teamlead
  links what a line needs into its worktree, and looks here before it downloads, and
  downloads here. A worker's brief does not name the path: the teamlead links the files for
  it, or names the path in the task. There is no mechanism behind it: workriver makes no
  link and reads nothing here.
- **A link into it is one git ignores, or it is not left there.** A rule that ends in a slash
  (`models/`) does not cover a link of that name, and a commit would carry this machine's path
  into the branch. So once it has linked, the teamlead asks git of the link itself, `git
  check-ignore` with the link's path; one that is not printed it takes away, and names the shared
  path in the task instead. Not `git status`: it shows a link in a new folder as the folder alone,
  and with `status.showUntrackedFiles=no` no link at all. It takes a link away with `unlink`:
  `rm -rf models/`, with the slash, deleted the shared files themselves (macOS).
- **A worktree that is removed takes with it what git ignores in it**, with no word said. Of a link
  that is the link alone, and the files behind it stay. But a program that saves a file by
  writing a new one and renaming it puts a file in the link's place, and that one is the only copy
  of the change. So the teamlead first reads `git status --ignored -unormal`, and saves in
  `.local/`, under a new name and never over the shared copy, what is no build output and is
  nowhere else. `-unormal` makes the list the same whatever `status.showUntrackedFiles` is: with
  `no`, `git status` lists none of it, and git removes even a worktree with new files that were
  never added. An ignored folder is one line there (`-uall` would name every file of a build):
  whether it holds a file of its own is the teamlead's to judge by the folder's name. Where it
  is in doubt, or git refuses (work not committed, a submodule), the folder stays and the
  handoff names it.

**`intent`** `+u` — the project's half of an intent.

| Column | |
|---|---|
| `project_id`, `no` INTEGER | Display number, unique within the project among intents that have no successor. A successor takes the number of the intent it supersedes. A split gets a new number. The table holds it with two unique indexes: `project_id`, `no` among the intents that supersede none, and `supersedes`, so that an intent has one successor |
| `title`, `goal` | |
| `state` | `draft` / `delegated` / `done` / `abandoned` |
| `rank` INTEGER | Order within the project. A rank a request sets (W11) is within 2^52 either way, refused beyond (`rank.out_of_range`): the page reads it exactly, and one above the highest, as an append takes, never overflows |
| `size?` | `S` / `M` / `L`. From the to-do the intent was started from, or set on the intent (decision 130) |
| `machine_id?` | The machine it is delegated to; changed only as section 2 says. An intent `delegated` or `done` has one: the table holds it |
| `brief?` | The delegation note |
| `lead_harness`, `lead_model?` | The teamlead's; copied from the project when the intent is made; the manager or the user sets it when the intent is made or delegated, and once its teamlead has ended ([permissions.md](permissions.md) W10). Every start of the teamlead takes them from here; `agent.harness` and `agent.model` say what its last start took |
| `supersedes?`, `split_from?` | |
| `start_try` INTEGER | Raised by `intent start-again`, the user's or the manager's. `team.tried` is the request last taken up |
| `findings` | Who decides its findings: `teamlead`, unless the user said `user` |
| `close_note?` | |

There is no range of worker models: a worker's harness and model are the teamlead's choice.

**`todo`** `+u` — one item of the project's roadmap: something that has not started
(decision 129).

| Column | |
|---|---|
| `project_id` | |
| `title`, `text` | `text`: a few sentences |
| `size?` | `S` / `M` / `L` |
| `rank` INTEGER | Its place in the order of the project's to-dos, bounded as an intent's (W18 as W11); a new or restored to-do is ranked one above the highest open one |
| `added_by` | `human`, or the manager's agent id |
| `state` | `open` / `started` / `archived` (decision 132: a to-do that leaves the list without being started is archived, never "dropped"); `archived` → `open` by `todo restore` (decision 135) |
| `intent_id?` | Set with `started` and with no other state (the table holds it): the intent it became |

The project's to-dos are the `open` rows, in rank order. **Starting one is one
transaction**: it makes an intent as `intent add` does (`draft`), with the to-do's `title`,
its `text` as `goal` and its `size`, sets the to-do `started` with that intent's id, and
writes the record card of [chat.md](chat.md) section 7 in the project channel
(`record_kind` `todo`, `record_id` the to-do, no recipient; decision 134), whoever started
it: written by workriver, as a task's card is (a post with no recipient is not the user's
or a manager's), its text naming who started it. The to-do is gone from the list because
its state is no longer `open`. A to-do that is `started` is not written again. **An
`archived` one may be restored** (`todo restore`, decision 135): it is `open` again, ranked
at the end of the project's open to-dos. The archived ones are read newest first, by
`todo(project_id, state, updated_at)`. There is no second list: what a manager notes as
unfinished ([runtime.md](runtime.md) section 7) are rows of this one, and the brief reads
the open ones.

**`team`** `+u` — the execution half of an intent.

| Column | |
|---|---|
| `intent_id` | One team per intent, on its intent's machine. Its teamlead is the intent's role row of `agent` (below), read by that role; no column of the team names it |
| `state` | `starting` / `working` / `finished` / `stopped` / `failed` |
| `tried` INTEGER | The `intent.start_try` last taken up: at a claim, when a request starts nothing, and **when the user's close of its teamlead is written**, which uses up the requests made before it. No other close moves it |
| `fail_reason?` | Why the last start of its teamlead failed, written as `start_error` is; emptied when the next start is claimed. With `failed`: why the team did not start. With `working`: why its teamlead's new start failed (the team stays `working`) |
| `handoff_message_id?` | Set by `team finish` only |

**`line`** `+u` — `intent_id`, `no`, `title`, **`repository_id`** (which repository it is
in), `branch`, `base`, `worktree?`. **Every line names a repository, a branch and a base**
(the user, 2026-12-10: «所有的都必须挂在线上 不行吗», «无代码的线-》我不理解。这个为什么是事先决定
不是事后决定», «可以»): no line is declared ahead as one that produces no code; whether a line
has code is seen afterwards from its branch's commits, and a line with none has nothing to
merge and is closed. A line's `no` is unique in its intent, a task's in its intent and a
finding's in its task: the tables hold it, and that the three are there. **A project may have no
repository in use** (none added, or all removed), and then takes no new line: the teamlead's brief
lists none, and `line add` without one is refused, saying to ask the user to add one, which only
the user can (W3).
Its other columns:
`state`: `open` / `closed` / `dropped`, `handoff_message_id?` (set by `line close` only, emptied by a reopening: the message stays in the channel),
`purpose?` (one or two sentences on what it is for),
`ended_by?` (`human` or an agent's id), `ended_why?` (a drop's reason; a closed line's is its handoff),
`ended_at?` (when the data service recorded the close or the drop. Not
`updated_at`, which an edit after the close moves: a line is still copied for 24 hours after it
ended, [machines.md](machines.md) 5.2); a reopening empties the three,
`left_behind` (set on the ended lines of a repository by the unit that changes its source, and on
those of an intent by the unit that changes its machine, and
emptied by a reopening of the line: their last commits are not where the row now points, so they are copied
no more. **The unit orders the two, not a clock**).
A `branch` is checked when it is written (README section 5.3): never its `base`, and
`feat/`, `fix/`, `chore/` or `spike/` and a name. That prefix is the kind of the work; a
line whose branch is `spike/…` is a spike. No column says either. Nor where an open line stands:
it is worked out from its tasks and findings in the read ([task-panel.md](task-panel.md) 2.16).

**`task`** `+u`

| Column | |
|---|---|
| `intent_id`, `no`, `line_id` | Task numbers start at 1 in each intent, including one that supersedes another. **Every task is on a line** (the user, 2026-12-10, with the decision on `line` above): no task without a line, no rule by task kind: `task add` without one is refused, saying how to make one. A gate put before a task is on that task's |
| `kind` | `implement` / `review` / `tests` / `gate` / `design` / `research` |
| `subkind?` | A review's or a gate's own kind, as its name: `code-review` (when none is given), `security-review`, `architecture-review`; `deploy`, `test`, `decide`, `merge`. A text that `work` checks against its list when the task is made (`work/kinds.rs`), with no closed column here, so that a longer list changes no data (the user, 2026-12-26: «种类在代码里，再分能用外部定义», after the cutover). Set at `task add` and not edited |
| `made_by`, `started_at?`, `delivered_at?` | Who made it (`human` or an agent's id, as `start_by`), when it was started and when it was first delivered, each written by the update that changes the state. When it was made is `created_at` |
| `title`, `text` | |
| `state` | `todo` / `doing` / `delivered` / `dropped`; a gate: `todo` / `waiting` / `answered` / `dropped` |
| `agent_id?` | An agent of the intent's team; empty for a gate. A blind task's: set once, to the worker made for it (`agent.blind_task_id` is this task), and kept after close or drop |
| `blind` INTEGER | Set when the task is made and fixed thereafter. It decides which form of `task assign` the task takes ([permissions.md](permissions.md) T6, T6a) |
| `thread_root` | The system message posted when the task was made; its thread is the task's thread |
| `reviews?`, `reviewed_sha?` | A review of code: which task, and the full id of the reviewed commit (40 or 64 lowercase hex digits). `reviews` is empty for a review of an output (`task_input`, use `review`), which needs no commit, and for one that names neither, which does. `tests` may name the commit they ran on in the same column. **A merge gate's is the commit it asks about**: always there, never changed, and no other gate has one. |
| `asked_harness?`, `asked_model?`, `ran_model?` | Copied from its agent at delivery: what it was started with, and what the harness reported it ran (empty when not reported) |
| `delivery_message_id?` | Set by `task deliver` only |
| `counted?` | What the delivery counted, written in its unit: the checks recorded by then (`passed`, `failed`, `not_said`) and its findings (`p1`, `p2`, `p3`), a JSON object. The teamlead's notice, given again or not, and the page's line of the delivery read it; what is recorded later changes none of it, and no id or clock says what came before. A task is delivered once |
| `dropped_by?`, `dropped_at?`, `dropped_why?` | Who said it is no longer needed (`human` or an agent), when, and why, written once with `state = dropped`. Empty in a row dropped before these were kept |
| `options?`, `picked?` | A `decide` gate that asks which (task-panel.md 2.5): a JSON list of `{id, label, needs_note}` in the order shown, edited only before it waits; and the id its answer picked, or `other` |
| `blocks?` | A gate put before a task ([task-panel.md](task-panel.md) 2.15): that task. Written when the gate is made and never changed; no foreign key, as nowhere here. The dependency is a row of `task_dep` too |
| `result?`, `answer_id?` | A gate: `done` / `problem` / `answered`, and the answer that completed it. A merge gate's yes is `done`, its no `problem` |
| `card_message_id?` | A gate: the message that shows it waiting to the user (its card, [page.md](page.md) 8.2), written in the unit that makes it wait. Chat's `message` is never read for it |

Index (the SQLite backend's; **[two-way]**), beside those of the intent's tasks: (`updated_at`,
`id`) where `kind = 'gate' and state = 'waiting'`, **the gates waiting for the user** across
projects, oldest first ("needs you", [page.md](page.md) 7.2), each joined to its intent by
key: only the gates of intents under way (`draft`, `delegated`) wait for the user. "Since
when" is the row's `updated_at`: its becoming `waiting`, unless its title or text were
edited after (`task edit`); such an edit moves it, a limit accepted, of a row written before an edit was refused from
the moment it waits (T5).

**`task_dep`** — key: `task_id`, `after_id`; `main`: the first named in `--after` when the task was made. A row
added later is not `main` and takes no other's place. A task's `after` is read with that one first, so **the first
of `after` is the main prerequisite**; an only one is the main one.

**`task_cause`** — key: `task_id`, `no`; `finding_id`. The findings a task answers, of one review or of
several, in the order given.

**`task_output`** — key: `message_id`, the message that has its text, which is the output's id; `intent_id`,
`doc`, `version`, `title`, `task_id`, `base_id?`. **Everything a task hands in is a numbered document**: each text of a delivery,
and each answer of the user a gate accepted, whatever the task's kind; shown as `d1 v1`. The row is written in
the unit that writes the message and never changed. A new document: `doc` is one above the intent's highest, `version` is 1.
The next version of one: `base_id` is the version it was made from, `doc` that one's, `version` one above the document's
highest, so two made from v1 are v2 and v3, and both say v1. An answer is always a new document and never a base. `title` is what its author
gave, else its base's, else the task's as it then was; it is only shown. A refused delivery or answer takes no number. (`intent_id`, `doc`,
`version`) is unique. The number is only shown: a request names the id. A delivery or an accepted answer
without its row is a broken record, and a read that needs it fails; never "no output". The text stays in `message`; a gate's
answer is read in its parts from `gate_answer` ([permissions.md](permissions.md) R27).

**`task_input`** — key: `task_id`, `output_id`; `use`: `input` (what the task works from; of a gate, what it
asks the user about), `review` (what a review reads) or `revise` (what the task is to make the next version of, and reads as an input), `ended_at?`. **The versions a task is given are the
ones the teamlead names**, and nothing else says any: not `task_dep`, a review, a finding or a kind of task.
Each is an output of the task's own intent. A task's inputs are replaced as a whole while it is `todo` and never
after: the row of one that is given no more is ended, not deleted (section 1), and is not read; given again, it is as
new. An output that is what a review reads, or what the task is to change, stays that when it is named as an input too. A task
changes one version of a document at the most, and never what it reviews. That a newer version of
its document is there is read from `task_output` and only shown: nothing takes its place.

**`evidence`** — `task_id`, `agent_id` (who added it: a blind worker reads only its own),
`command`, `result`, `outcome?` (`passed` or `failed`, by the word of the agent that ran it; empty when
its command line did not say: never made up, and nothing is concluded from it), `commit?`. **`commit` is the head of the task's line when the task was
delivered** (the user's decision of 2026-12-06): written by `task deliver` on each piece
of the task's evidence that has none; a piece added later gets the head as it is then.
It is recorded and shown, and nothing is concluded from it:
no rule calls evidence stale when the line moves on. A file attached to it comes with
attachments, not in N1; no column is kept for it now.

**`note`** — `intent_id`, `task_id?`, `finding_id?` (what it was added to when that is a finding, whose
review `task_id` then is), `agent_id?` (empty: the user), `text`.

**`commit_link`** — key: `intent_id`, `hash` (a commit's full id); `task_id`, `by` (`user` or an agent's id: who wrote it last),
`created_at`, `ended_at?`. The task a commit is **linked to by hand** ([task-panel.md](task-panel.md) 2.14): it stands before what
the commit's message names. One a commit in an intent: a later link takes its place, and one taken back is ended, not deleted
(section 1). That the commit is one of the task's line is checked when it is linked and not after, and of a full id whose code has
not arrived not even then: a branch rewritten, or an id written wrong, leaves a row that names a commit no line has, and shows nowhere. A commit's own trailer is no row: it is read from git each time.

**`finding`** `+u` — `task_id`, `no`, `level`, `text` (the problem),
`impact` (what happens if it is left), `places` (file paths, a JSON list, at least one; text, never
opened by the service), `suggestion?` (JSON: its reviewer's `decision`, one of `accept`, `reject` and
`defer`, and `reason`), `external?` (JSON: `system`, `key`, `url?` of an outside tracker, only kept
and shown), `state`: `open` / `accepted` / `rejected` / `deferred` / `revised` (to be fixed in the way
the note gives; it leads to work as an accepted one) / `scheduled` (a `deferred` one the user picked to be
done; it leads to work) / `done` (a `scheduled` one, when a task it caused is delivered) / `dropped` (a
`deferred` or `scheduled` one the user gave up; its note is why). A move to `scheduled` or `done` leaves
the decision's columns as they are. `decided_note?` (never empty of a revised one),
`decided_by?` (`user` or an agent's id), `decided_at?`, `decided_before?` (the state it had when the user
changed a decision). What it led to, and whether it is handled, is read from `task_cause` (README section 5.6).

**`merge_request`** `+u` — `line_id`, `intent_id`, **`project_id`** (its intent's, which never
changes: a project's requests are read without the intent), **`repository_id`** (its line's),
`branch`, `head_sha` (the exact candidate commit), `state`: `requested` / `withdrawn`.

**`merge_result`** — key: `request_id`. **`repository_id`**, `request_sha` (the
candidate that was merged or tried),
`outcome`: `merged` / `failed`, `merged_sha?` (the resulting commit), `how?`
(`fast-forward` / `merge-commit` / `other`), `note?` (why it failed). At most one per
request. `request_sha` copies `head_sha`. Both the candidate and the resulting commit
are named by their full ids (40 or 64 lowercase hex digits).

**`delivery`** `+u` — one row per thing sent to an agent: its whole state
([delivery.md](delivery.md)). Key: `thing_id`. **[one-way]** for: one row per thing, one
`state` column, the two numbers.

| Column | | Written by, and when |
|---|---|---|
| `kind` | `message` / `answer` / `stop` / `close` | When written. Never changes |
| `thing_id` | The id of the `message` or the `approval_answer`. For a thing with no input row (a stop or a close, the user's, a teamlead's or workriver's own): an id made for it. **The `id` of the frames** (`give`, `entry`) is made from the row's key and from nothing else, in the one function that writes a `give`: `prompt:<thing_id>/<the message's recipient>` for a message, `order:<thing_id>` for a stop or an answer, `close:<thing_id>` for a close ([sidecar.md](sidecar.md) 3.4); an `entry` is matched to its row by `agent_id` and that text | When written. Never changes |
| `origin` | `row`: the thing has a row of its own. `local`: this row is the whole thing | When written |
| `by?` | Who asked a stop, an answer or a close: `human`, an agent's id, `workriver`. Empty for a message, whose sender is its author | When written |
| `agent_id` | The agent. Never empty: a role is one agent for its life ([delivery.md](delivery.md) section 4) | When written. Never changes |
| `generation?`, `turn?`, `request?` | The object as named. An answer: the start and the request. A stop: the start and the turn. A close: the start. A message names none; its `generation` and `turn` are those its entry states, the start its evidence came in and the turn of that start | When written; a message's two with the entry's statement |
| `order_no` INTEGER | The order number: a message's as chat computed it for the post, a stop's, an answer's or a close's from its kind ([delivery.md](delivery.md) R4); given by the unit that writes the row. It is here so that one index orders by it | When written. Never changes |
| `no` INTEGER | The written number, from the `delivery` counter | In the unit that writes the row. Never changes |
| `state` | `waiting` / `begun` / `effect` / `not_done` / `unknown` / `taken_back` | The data service, from the sidecar's statements: a row that is not ended takes what is stated, an ended row never changes ([delivery.md](delivery.md) R6); and, for a close of a start whose sidecar is dead, from the machine service's report (R8). Written ended only by chat, for a recipient that may not read the message's place |
| `reason?` | Why, for `not_done`: `refused` / `no_output` / `turn_ended` / `request_ended` / `cannot_read` / `not_visible` | With the state |
| `begun_at?` | When `begun` was recorded; emptied when the row goes back to `waiting`. A `give` says `begun` of a row whose state is `begun` | With the statement |
| `created_at`, `updated_at` | The table's own two times (section 6). **"How long it has waited" is read from `created_at`; "in progress for how long" from `begun_at`.** For display only, on the data service's clock; they order nothing | The store |

Indexes (the SQLite backend's; **[two-way]**):

| Index | Finds |
|---|---|
| (`agent_id`) where `state in ('waiting', 'begun')` | **What is not ended for an agent**: the page's line of it (a waiting message's place, the message it holds; [page.md](page.md) 19 item 6), what a `give` carries, and the closes not ended, among them the one the machine service carries out for a start whose sidecar is dead ([runtime.md](runtime.md) sections 12.4, 12.6) |
| (`agent_id`, `generation`) where `kind = 'close'` | **The closes of a start, ended or not**: who closed it, the user's close counting over the others ([runtime.md](runtime.md) 12.4), read where "closed by the user" decides a start (X1, X12; "Closed by the user, and the start requests" below). A start has one or two closes |

A gate answer's and a sweep's receipt are columns of their own rows, `gate_answer` and
`sweep` ([inputs.md](inputs.md) section 1.1); an answer, a stop and a close have no
receipt: their row is `delivery`.

**`agent`** `+u`. A manager's row is made with its project and a teamlead's with its
intent (decision 176), before any start: a role is one row for its life, and replacing
who holds it is a new start that does not resume, with `harness`, `model` and `session`
set at that start. **A role's row is made `closed`, with `generation` 0**, and with no
`harness`, `dir`, `session` or `started_by`, and for a teamlead no `machine_id` (a
manager's is the always-on machine, the id the data service reads from its configuration,
[services.md](services.md) section 10). **A start is one fact**: every claim writes it
whole (`harness`, `model`, `dir`, `started_by`), on the machine that claims it; a row has
none of it before its first start and all of it after (the table holds it), read as one value. A role's `dir` is
not carried from one start to the next: the claiming machine derives it from its own data
directory and the project ([runtime.md](runtime.md) section 7), so a manager moved to another
machine (W2a) works there in that machine's folder. A teamlead's claim writes its
`machine_id`, its intent's. A role's row may be started as any closed agent with no close of
it that is not ended ([runtime.md](runtime.md) section 12.4). A role's row is written by the unit that makes its project or its intent, through `agents`' own function, and is named by its role from then. A worker's row is made by what starts it.

| Column | |
|---|---|
| `project_id`, `intent_id?` | A manager has no intent; a teamlead and a worker have one. The role, its intent and its machine are one fact, read together, and the table holds it: a manager has a machine, a teamlead has one from its first start, a worker always |
| `role` | `manager` / `teamlead` / `worker` |
| `machine_id?` | The machine it runs on, and the one that claims its starts (X10, X12): no other machine starts it. A manager's is the one place that holds it: set by the user (W2a), the always-on machine by default (section 2). A teamlead's and a worker's is its intent's; a teamlead's is written by its first start |
| `blind_task_id?` | **The blind task this worker was made for.** Written with the row by `task assign --new` ([permissions.md](permissions.md) T6a) and never changed or emptied, by a new start, a resume, the task's delivery or its drop. Empty for every other agent. It is what makes the agent a blind worker: the column identifies its principal and names the task whose thread it can read, and no other task can be assigned to it |
| `name`, `harness?`, `model?`, `dir?` | What its present start was claimed with (with `started_by`, the start: written whole by each claim). A role's row has its `name` from when it is made ("manager"; a teamlead's as the page names an intent's teamlead) and no `harness`, `model` or `dir` before its first start. A role's `dir` is derived by the machine that claims the start; a worker's is its teamlead's word or the project's place, written with its row |
| `runs_model?`, `runs_version?` | What the harness of the present start reports it really runs; emptied when a new start is claimed |
| `runs_mode?` | The session mode the harness of the present start reports, where it reports one (an ACP agent); shown on the agent's row, never set or checked by workriver ([sidecar.md](sidecar.md) 10.2); emptied with the two above |
| `session?` | The harness's own session id; kept across starts, since a launch resumes it. A manager's or a teamlead's is emptied when its machine is changed (section 2), and any agent's when a new start is claimed with a different harness or on a `no_session` notice ([sidecar.md](sidecar.md) 5B.2) |
| `generation` INTEGER, `turn` INTEGER | The number of the present start, and its turn. The turn only goes up within a start; a new start begins at 0. A row never started has `generation` 0; its first start is 1. The page shows the number on the agent's line, and 0 is how it shows "never started" (decision 186) |
| `launch_try?` INTEGER | A manager only: the project's `start_try` last taken up, at a claim of a start and when the user's close of it is written. Only a higher try starts the manager again after a failed launch or the user's close; a close of workriver's own does not move it and holds nothing: once it is accounted for, X12 starts the manager again with no request |
| `start_error?`, `harness_error?` | Why the last launch failed: one of workriver's reasons as its kind and values (`Cause` in `work/cause.rs`, JSON), or a text, which is shown as it is. A missing registration (`not_added`) and a registered program that cannot run (`cannot_run`) have a code beside the text. A new start clears both |
| `state` | `starting` / `idle` / `working` / `blocked` / `lost` / `stopped` / `closed` |
| `state_since` | |
| `unusable_reason?`, `unusable_since?` | That its harness cannot be used now, why (`quota`, `sign_in`) and since when; absent otherwise. A fact beside the state, not a state. Set in the unit that applies the sidecar's `unusable`, and kept, not moved, when already set with that reason. Emptied by the agent's own sidecar and by nothing else (decision 182): by its `usable`, and by a `hello` that does not state it, since what a `hello` states is what holds (a new start is a new harness that has failed at nothing yet); with what the start before's harness said, by the claim of a new start ([runtime.md](runtime.md) 12.4). For `sign_in`, "needs you" has one line per machine and harness while an agent there, not closed, carries it ([delivery.md](delivery.md) section 5; [runtime.md](runtime.md) section 6; [services.md](services.md) U26) |
| `up_since?` | Since when the harness of the present start is up: its first report of a state. Kept when it ends by itself; emptied when its machine service's restart ended it, and by the claim of a new start. X10 waits only after a start that has it ([runtime.md](runtime.md) section 7). No other row has this time: `state_since` moves with each state, and a token's is that of the order to start |
| `short_runs` INTEGER | A manager's or a teamlead's: how many starts in a row ended by themselves less than 10 minutes after they were up. A start that was up for 10 minutes sets it to 0 as it ends, whatever ended it. X10 and the fresh start after `no_session` both keep it. Every other claim sets it to 0 ([runtime.md](runtime.md) section 7 has the table). A column, so that a restart of the data service does not count from the first again |
| `started_by?` | Who claimed the present start: an agent id, `human`, or `workriver`; part of the start, with the three above |
| `closed_generation?`, `close_outcome?` | The start whose close is accounted for, and its outcome, JSON, of that close and of no other: three lists, `ended`, `alive`, `unverifiable` ([runtime.md](runtime.md) section 5), each process as pid, start time and marker, so that a sweep can name it. The removal of its machine writes `closed_generation` alone ([services.md](services.md) 6.5). Otherwise written together in the unit that records the close's outcome (the sidecar's `closed`, the sweep's end); they stay until the next close is accounted for. **Who closed it is the close's delivery row's**: the row has no fence of its own |

A start writes the row as `starting` with its new start number **before** anything is
spawned: that row is the launch's claim. A user's or teamlead's close while it is
`starting` is a waiting close: it is given when that start binds.
If the launch fails at its deadline, the close is carried out without a sidecar
([delivery.md](delivery.md) R8). A new start is claimed only when the present one
is known dead or its close is accounted for, so the row never owes anything for a start it
has left ([runtime.md](runtime.md) section 12.4).

**Closed by the user, and the start requests.** "Closed by the user" is a fact of the
delivery rows: a close of the agent's present start whose sender is the user. No column
keeps it. Beside it, two counters for a start request remain, each a request and the mark
of what was taken up: `intent.start_try` and `team.tried` for a teamlead,
`project.start_try` and a manager's `launch_try`. The user's close of the present start
takes the mark up to the request in the unit that writes the close (one of an older start
takes none up), so what the user closed is started again only by
a request newer than the close; after that close only the user may make one
([permissions.md](permissions.md) W6, W13). **Opening a finished team's intent again is not
bound by it**: there the user's close only came before workriver's own. No close keeps a counter of its own.

**`agent_position`** — key: `agent_id`. How far its sidecar's notices are applied
([services.md](services.md) 5.1): the `generation` (the start), the `file` (the identity
of the sidecar's file) and the `seq` of the last notice applied, written in the unit that
applies it. A position naming another start or another file is 0 for this one, and no
position is set back ([sidecar.md](sidecar.md) section 3.5). A report that cannot be
applied is a fault of ours: logged, its binding ended, the position left where it was.

**`machine_harness`** `+u` — key: `machine_id`, `harness`.

| Column | |
|---|---|
| `path?`, `version?` | The path is present while registered. Removing the harness clears only the path and keeps the version last found |
| `models?` | JSON: the models the harness offers, when it says. For reference only; never used to refuse |
| `seen_at` | When it was last detected |
| `passed_version?`, `check_result?`, `check_summary?`, `checked_at?` | The behaviour test: the last version that passed; the latest run's outcome and, for a failure, its summary |
| `quota_seen_at?` | When an agent of that machine and harness last reported `unusable` with reason `quota`, written in the unit that applies it. That the harness is out of quota now is not stored: it is read, as "an agent there, not closed, carries `unusable_reason` `quota`" |
| `questions?` | Codex only: `on` / `off`, whether its question feature is set in the user's Codex configuration, read there read-only at the machine service's start and when the user adds the harness ("add harness", this setting is still to come); empty when it cannot tell. The one value of that file that is kept ([sidecar.md](sidecar.md) 14.1.3) |

A row is made only when the user confirms "add harness" on the machine's page, never at
a service's start (the user's design of 2026-12-13, [runtime.md](runtime.md) section 9;
X13 updates only the confirmed programs). Adding one leaves the others alone.
A failed start leaves every registration as it was, even when its program is missing
or the user has since confirmed a new path (the user, 2026-12-17). No polling.
W33a keeps the row. A later quota report updates it without putting the path back.
R3 and the agents’ briefs list only harnesses with paths.

**`reminder`** — key: `subject_id`, `kind`, `stage`, `idle_since`. The subject is
the task for a reminder about a task its agent has (`todo` and assigned, or `doing`), the
agent for the others. A row stands until something new comes to the agent; one that is over
has its `stage` negative ([runtime.md](runtime.md) section 6).

**`attachment`** — `id`, `created_at`, `sha256`, `name`, `mime`, `size`, the record it
was given with: `owner` (`message`, `evidence`, `finding` or `note`) and `owner_id`, both always there
(a delivery's files, and a gate's answer's, are its message's), and `no`, its place among that
record's files from 0 (the order given); indexes `(owner_id, no)` (a page's rows) and
`(sha256)` (the start's removal below). A reader may fetch it when it may read that
record; neither its id nor the hash gives anything. The same bytes on two records are two rows and
one file. `mime` is taken from the name's extension when the row is written, never from
what the poster claims; an extension it does not know is `application/octet-stream`. Its
bytes are in `attachments/<sha256 hex>` beside the two files (section 1), written before
the record's unit, and no row is written before the name lasts: `attachments` and its entry in
the data directory are synced on every store, also when the bytes were there already; at
each start, before the port is listened on, a file there that no row
names is removed (a write refused or lost leaves one). `attachments` is a directory of its
own, never a link, and holds only what the store writes (a 64-digit lower-case hex name, or
its temporary `.tmp` name): anything else there refuses the start, naming it, before
anything is removed.

**`token`** — an agent's tokens ([runtime.md](runtime.md) section 4).

**`meta`** — `schema_version`, the app version. The output file has its own.

### 6.2 The output file

The data service opens `output.sqlite` beside `workriver.sqlite`, with its own
writer, readers and schema version. Both use WAL and `synchronous = FULL`. On
macOS both use `fullfsync` and `checkpoint_fullfsync` in service and for latency
measurements. The off half of the cost comparison in machines.md 11, item 12
changes both settings on that same writer and checks them before each commit.
Test fixtures and seed writes omit the two flushes (machines.md 3.3).
The machine schedules sending as in services.md 8.1. In one snapshot the
reader walks all files by generation and then by sequence, up to each
start's own committed `seq`. A forward position at the end includes the
last SQLite rowid seen in the append-only `output` table, valid only for
the issuing service's lifetime. It identifies changes, never display order.
Among new writes the reader finds the first changed sequence per start,
including an earlier start that caught up late. It fixes the last rowid
for the batch across pages. A row is visible only when complete and its
last piece is within that bound. For a split
row the list sums the byte lengths of its parts and fetches no body above
the page limit.

The data service keeps stop reasons in memory by agent, file and generation.
A source that could not identify its file has a reason by agent and generation
alone. The one line the user chose on 2026-12-16 shows the latest outstanding
reason (services.md 8.1). No refusal or source error writes either file.

**`output_file`** — key: `agent_id`, `file` (the file's identity), `generation`
INTEGER (the agent's start). The manager approved changing this pre-cutover
schema in place, without migration or a file arrival number. `seq` INTEGER
is the last source row passed (`through`), even on a page of frames with no
content to store. Each start begins at zero and keeps the source row numbers.
A page must start at its own stored position.
A malformed page (backwards bounds, a row outside them or a misplaced piece)
is rejected without changing the rows or position. On a replay
or a gap the writer returns the current position without inserting anything.
Otherwise it commits the page and its position together before returning the
new position. A failed read or write returns an error.

**`output`** — key: `agent_id`, `file`, `generation`, `seq`, `part` INTEGER. One row of the agent's
file, as its machine service sent it: the `event` row without `raw` ([sidecar.md](sidecar.md)
section 4.1: the start's `generation`, `turn`, `kind`, `at`, `body`). A row sent in pieces
is stored as its pieces, numbered from 1. A whole row is part 0. A row that
could not be read has only its key (part 0) and `unreadable` INTEGER set to 1.
For all other rows it is 0. The user's decision U22 keeps `delta` rows.

The manager chose to store the tool identifier (`item` TEXT) on the whole
row or its first piece for file approvals. On 2026-12-16 the manager chose
to leave this column null unless the identifier is text of at most 1,024
bytes. The body is kept in full and the position advances as usual.
In version 1 the index
`output_item` covers `agent_id, file, generation, item, seq` for non-null items.
Only rows at or below the position of that file and start are complete.
If the original lost the tail, the next start can reuse a row number.
The old row or prefix stays intact. For the next row of the same start,
the writer counts the pieces already stored and sums their body lengths in
bytes in the same read as the position. There is no size column. The manager
kept section 1's rule on 2026-12-16. Pieces stay. Each piece names its
starting byte offset. The writer compares it with that sum in the write
transaction, returning the stored position and prefix on a mismatch. It
inserts a matching piece once, advancing the position with the last piece. On 2026-12-16 the user deferred opening
a large row in pieces from the list. All pieces are still kept.

### 6.3 On a machine

The data service opens none of these. The machine service sends up what they hold and
answers from them ([services.md](services.md) 5.2).

The machine's record creates any table it lacks at open, keeping its identity and
existing rows. It does not check the shape of an existing table. Section 5 covers
its first upgrade.

`machine.sqlite` opens on first use. If the open fails, the next use tries again.
Once its owner releases the record, it never reopens. The standing machine service
keeps it open until its process exits.

**`command`** — the machine's command table ([services.md](services.md) section 7), in
`machine.sqlite`. It shares the file's identity and write connection. SQLite assigns
`seq`, the INTEGER primary key, on insert. A rollback consumes no number.
Each new command has a separate mark. The manager included
`mark` in the table from the start. The same insert stores a fresh id from
`workriver_unit::new_id`, even for identical requests. Each read of the
pending row returns its stored mark, including after a restart.
`agent_id` and `generation` name the sender and its start. The row keeps `operation`,
`method`, `path`, `content_type?`, `size` (INTEGER, bytes) and `filenames` (a JSON list).
`body?` is one BLOB of the request bytes, including the files. No credential, other
header or path to a local file is needed to resend it.

The first row in number order with a null `outcome?` is pending. Writing the
serialized result or refusal sets `body` to null in the same statement. The row
and its metadata remain. A second answer fails and leaves the first intact.
The file need not shrink. The machine reads one pending body at a time
and sends all 41 operations this way. The local receipts survive a restart.
Only the latest position, mark and outcome live on the main file's
machine row (6.1), including the notice flag on a refusal. The opening
checks the table identity alone. Replay checks the command’s own mark
and reports a mismatch without repairing it ([machines.md](machines.md) 3.3).

**`action`** — the machine service's record of its own acts (services.md 5.2, 6.2), in
`machine.sqlite`: per order's id, the mark written before the act and the outcome beside it
after. Asked again by the id, the machine answers from this row. The table is in
[sidecar.md](sidecar.md) section 4.1.

**`stored`** — in the same file, one fact per launch id (sidecar.md 4.1).
One query lists all launches with `may_have_run = 1` whose own id is
absent from `stored`. No directory listing is needed. A later proof says
nothing about earlier starts. On a new launch check outstanding earlier
starts of this agent again, even on an uninterrupted connection.

Fix the start number before trying the instance lock. Try once in a
reader's turn, read the file identity and this start's last row (including
frames), and let go before sending. A later launch of the same agent with
`may_have_run = 1` already excludes this writer. Otherwise only a free lock
proves the writer is gone. A busy lock still allows copying.

Once the writer is gone, no file, a file not yet ready, or a start with
no rows owes nothing. For a start already level the walk's read suffices.
After sending pages or on child exit check the head again after the last
confirmation. The copy must cover every surviving row of this start in
this file. If a partial row still exists there, resume it. If it was lost,
the confirmed complete rows already reach the surviving head. Keep the
prefix hidden and leave its position unchanged.

Write only the id read before the proof. Even if a new launch has since
written, its own `may_have_run` committed before it could do so. A crash
before the proof commits leaves the start to be checked again. The data
service alone keeps the position used to resume.

An agent's file, its events and its entries are the sidecar's
([sidecar.md](sidecar.md) section 4). An ended entry keeps its id and its result and
loses its content (decision 178).

### 6.4 What does not exist

Nothing reads, imports or converts the present system's data, and no column or table is kept
for it. The new system uses the same data directory as the old one, after the user moved
the old system's files away by hand on the day of the cutover (the user, 2026-12-12;
[services.md](services.md) 11.4): nothing is built for old files found there.

An intent has no tags and no kind, and a line has no kind (decisions 130 and 131): the kind
of work is the prefix of a line's branch. There is no backlog beside the to-dos.
