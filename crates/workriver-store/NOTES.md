# Readings of the design

The store follows `docs/design/next/` (revision 3.2; nothing of the store's rules changed up
to 3.4). Where the text could be read more than one way, this is how the code reads it.

1. **The project stream's two names.** `Stream::PROJECT` is stored as `P` in `packet` and
   `stream_progress` (data.md 5.1); its rows carry `owner = 'hub'` (5.2 item 3).

2. **Key places are compared exactly.** A changeset's header holds each key column's place
   in the key. Comparing only "non-zero" would take a key `(owner, name)` for a registered
   `(name, owner)`.

3. **Who re-bases the page machine's own P.** A migration keeps only this machine's own
   stream based; the store cannot know who the page machine is. `sync` calls
   `Store::rebase_own_project` at every start of the page service, when the newest `hub`
   row names this machine and it remembers no higher one, before the first write of P or
   any forwarding. Until then a write of P is refused as not based.

4. **Peers and the retention limit.** The store knows no peers. `Store::trim` takes the seq
   each registered peer has applied (offline ones included) and a limit counted in packets.

5. **The verification inside an apply.** `apply_verified` and `apply_whole_verified` run the
   caller's check after the change and before the commit, reading only; plain `apply` and
   `apply_whole` have none. The check sync.md 5.2 rule 1 needs over a whole push (the
   announced `hub` row is the push's last packet) belongs to the exchange: it can be built
   on top, with one transaction per packet and a comparison at the push's end, without a
   change to this crate or its tables.

6. **"No foreign key" in both directions.** A synced table declares none, and no other
   table declares one into a synced table: it would make an apply or a whole content's
   delete fail on another stream's row.

7. **The guard on the caller's SQL** (`guard.rs`) is not in the design. It turns a mistake
   in trusted code that would silently lose sync (a `COMMIT`, a schema change, a write to
   `packet`) into an error; its comment lists what it does not cover. Savepoints are
   allowed in a write. A full rollback during the callback invalidates that write, even if
   the callback continues in a new transaction. After a migration step returns, the store
   checks that a transaction is still open before recording its version or changing progress.
   A step that committed its own SQL may already have persisted those changes.

8. **A stream with no packet.** Its whole content has no watermark and no row; applying it
   removes the receiver's progress row. A copy with no progress counts as based.

9. **The table's kind of stream.** `Table::streams` (project, machine, either) is checked
   with the rest of data.md 5.2: a row in the wrong kind of stream is refused.

10. **What a commit reports.** `write`, `apply` and `apply_whole` return a `Commit`: the
    stream, its new mark, the tables changed (not the keys: a whole content may hold every
    row of a stream), and where each table's changed rows are (item 17). Sending notices is the business of the one holder of the `Store`:
    `Sqlite`, which hands the changed tables to its `on_commit` listeners. If a listener
    panics, the panic hook receives the original panic and the dispatcher reports the
    failed listener on stderr. It continues with the remaining listeners and returns the
    committed operation's result.

11. **No principal and no notices inside the store.** No rule of data.md reads a principal;
    the owning module authorizes with its own argument.

12. **What the session extension would skip is refused before it is asked**: generated and
    hidden columns, a conflict clause other than ABORT, a patchset, an insert without every
    value, an update with no new value or without the old value of a column it changes,
    and an empty increment. For each changeset the store counts the records during validation
    and compares that count with the change in SQLite's `total_changes` across the apply.
    The comparison excludes the whole content's initial delete and the store's bookkeeping.
    A mismatch returns `NotApplied` with the names of the tables in that changeset.

13. **The local tables a write changed** (code.md 4.5 item 6) are taken from the guard's
    authorizer: in a write it notes each table of `main` a statement may insert into,
    update or delete from, when the statement is prepared (the guard empties the statement
    cache first, so every statement of the closure is prepared). So a notice may name a
    local table no row of which changed, never miss one. Synced tables come from the
    `Commit` alone.

14. **Fault kinds at a port** (code.md 4.5 item 4). Both `SqliteFailure` and
    `SqlInputError` use the primary SQLite result code. The fault retains the original
    text for diagnosis. `sync` reads the store's `Error` directly.

    | Kind | SQLite primary codes | Reason |
    | --- | --- | --- |
    | `Refused` | `CONSTRAINT`, `AUTH` | A constraint or the guard's authorizer refused the operation. |
    | `Unavailable` | `BUSY`, `LOCKED`, `FULL`, `IOERR`, `CANTOPEN`, `NOMEM`, `PROTOCOL`, `SCHEMA`, `INTERRUPT`, `ABORT`, `PERM`, `READONLY` | The operation can succeed once the interruption, resource shortage or access problem clears. |
    | `Broken` | `ERROR` (`ErrorCode::Unknown`) | The adapter owns its SQL. A generic error can indicate incompatible storage or an adapter defect, including a malformed statement on a healthy database. |
    | `Broken` | `CORRUPT`, `NOTADB`, `NOLFS` | The database is damaged or incompatible with the host. |
    | `Broken` | `INTERNAL`, `NOTFOUND`, `MISUSE`, `RANGE`, `MISMATCH`, `TOOBIG` | The engine failed internally, the adapter used an unsupported operation or binding, or its SQL encountered a type or size SQLite cannot handle. Unexpected result codes also need investigation. |

    A rusqlite input conversion failure (invalid path, embedded NUL or conversion to a
    SQL value) is `Refused`. Other rusqlite errors are `Broken`, including a wrong
    parameter count, a missing result column, an undecodable value or an unexpected row
    count. `WriterHeld`, `NotBased` and filesystem I/O errors are `Unavailable` except
    for an invalid filename or input, which is `Refused`. `NotWal`, `WrongMachine`,
    `BadMeta`, `Registry`, `SchemaTooNew` and a registered schema mismatch (`Schema`)
    are `Broken`. The store's own refusals of a write or apply are `Refused`.

15. **A panic inside a unit** rolls its transaction back and turns the guard off, so the
    lock it poisoned guards a consistent store; `Sqlite` takes the lock back and goes on.

16. **Derived local tables** (not in the design). An owner may register local, unsynced
    tables of the newest schema version as derived (`Schema::with_derived`): each holds only
    what that owner computed from synced rows, so emptying it loses nothing but the time to
    compute it again. The store empties every derived table inside the transaction of every
    whole-content apply (`apply_whole`, `apply_whole_verified`, whichever stream it
    replaces), after the copy's rows are in and before the verification; a refused or rolled
    back replacement leaves them as they were. Increments and local writes leave them to
    their owner, who keeps them true under those. Each must exist when the store opens; none
    may be a synced table or one of the store's own, and none may have a trigger (the store
    must be sure its delete empties it): both checked when the store opens, and, when it
    migrates, inside the newest version's transaction, so a step that left one out commits
    nothing (the version, the packets and the progress stay as they were). A second
    `with_derived` adds to the first; a table registered twice is refused. The commit's
    table list does not name them: they are nobody's notice. What an owner may then rely on, between two whole
    contents: rows arrive only by local writes and increments; an increment of a stream
    continues that stream's history (a copy of another history comes whole). A schema step
    that rewrites a table a derived table was computed from must empty that derived table
    in the same step (the store does not know which it reads).

17. **Where the changed rows are** (code.md 4.5, "Notices that say where"; N4's A7). A
    table registers its rows' place columns with its shape (`Table::places`): none
    (`Places::Anywhere`), columns (`Places::Columns`), or columns completed by its owner's
    lookup (`Places::Lookup`). The check, which walks every change once, gathers their
    values: an insert's new ones, an update's old and new; a column an update leaves out did
    not change, and its value is read with the owner in the one read by key the check already
    makes (before an apply changes the row, after a local write did: the same value either
    way). A delete's old values would be gathered too, but the check refuses a delete. Each
    distinct list once; past `MOST_ROWS` (32, the notice's bound) the table is
    "anywhere" and nothing more is gathered of it. A value neither text nor `NULL`, or text
    that is not UTF-8, makes it "anywhere": the places are read only for the report, so the
    owner and the query stay the check's and fail it, a place that cannot be decoded never
    does (on a write and on an apply). The lookups run after the change and before the commit, in the same
    transaction (for an apply: after the changeset is applied, so a row and the row it names
    may come in one packet), so a write and the apply of its packet report the same places
    when the receiver holds the rows the lookup reads. A lookup that finds nothing, or fails,
    makes its table "anywhere": a notice says more, and neither the write nor the apply is
    refused for it. A lookup reads the rows as the commit left them, so when a row of another
    table moved in the same commit (an update changed a column that table registers as its
    place: the only columns of another table a lookup may read, beside its key) the place
    its changed rows were in before is not known, and its table is "anywhere". A change an
    owner declares shown outside its row's own place (`Places::Shown`: an update of the
    columns it names, and inserts, none, all or those that arrive by an increment) keeps
    only the first `keep` values of the place, 0 being "anywhere". A whole content reports every table it touched "anywhere"; the hook
    reports a local table "anywhere". The commit holds them beside its tables
    (`Commit::rows`, `Commit::changed`); a listener receives `Changed { table, rows }`.

## Two choices kept

- **Building a whole content** copies one owner's rows into an in-memory scratch copy with
  a session attached: the session has no row filter, so this is the shortest way to a
  changeset of one owner's rows. It holds the stream in memory while it is built.
- **The `.writer` lock file** beside the database makes a second write connection an error
  in any process; SQLite's own locks would only make it wait. It is left on disk, empty.

## For the design text

- data.md 4.3: "While the caller's code runs inside a write, the store refuses transaction
  control, schema changes, `ATTACH` and pragma setters, and writes to its own tables; it is
  a guard against mistakes, not a boundary."
- data.md 4.8: "No foreign key from a synced table, and none from any table into one." Add:
  "no generated or hidden column; no conflict clause other than ABORT."
- data.md 5.1: "The retention limit counts packets."
- data.md 5.2 item 2: drop "the check compares 'non-zero'"; say "the places are compared
  exactly".
- data.md 5.2: a new item: "Each synced table is registered as a project table, a machine
  table, or either; a row in the other kind of stream is refused."
- data.md 5.2: "Only full changesets are taken: an update carries the old value of each
  column it changes; an increment holds at least one change."
- data.md 5.4: "A whole-content apply also empties every table its owner registered as
  derived (local, computed from synced rows), in the same transaction." And as promises
  others lean on: a replacement is one transaction; an increment only continues the
  stream's history, so a copy of another history arrives whole.
- data.md 5.4: "A stream that has never had a packet has no watermark; its whole content is
  empty. Rows without a watermark are refused; a watermark's seq is at least 1."
- data.md 5.5: "`sync` re-bases the page machine's own P at every start of the page
  service when the newest `hub` row names this machine and it remembers no higher one,
  before any write or forwarding of P."
- sync.md 5.2 rule 1: per packet, no `hub` row above the announced pair; at the end of the
  push, the newest equals it, else stop and show (architecture review P2-6).
- code.md 4.2: the store's outward list gains "a read handle (reads, packets, whole
  contents beside the writes)", "`apply_verified`", "what each commit changed"; it drops
  "change notices" (the holder of the `Store` sends them) and the principal of `write`.
  chat.md 4 drops `ReadTx` and the principal likewise.
- code.md 4.3: `sync` keeps `seen_hub_n`, `seen_hub_machine` and the dispute mark in a
  local table of its own, not in the store's `meta`.
