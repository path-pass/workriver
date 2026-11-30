# Readings of the design

The crate follows `docs/design/next/chat.md` sections 1 to 8 as revised after the chat
slice's reviews, the chat rows of data.md sections 1, 2 and 6, and code.md 4.5. What the
text settles is not repeated here; these are the places where it is silent or could not be
built as written.

## The interface

1. **`TeamOf` is the `fn` pointer chat.md 4 gives.** Rust coerces a function to it once the
   backend is named where `Chat::new` is called (`Chat::<Sqlite>::new(b, team_of)`; a generic
   `work` function as `team_of::<Sqlite>`); with the backend left to inference it does not.
2. **The order of `accept`'s checks.** After `Already`, a target that is not the message's
   recipient, and a refusal with no target whose reason names an agent, are refused before
   `Later` is considered: they are program errors whatever the agent's state.
3. **`waiting` returns each message** (`Pending.message` is never none there): it takes no
   scope, and the runtime that calls it gives nothing of it to an agent.
4. **The hand-over order of machine-stream messages, as built.** Within a channel: the `pos`
   the channel's orderer gave them, and nothing else (no timestamp of the message or of its
   order row); the channel's placed messages are walked in `pos` order up to the first one
   waiting. A waiting message its orderer has not placed comes after the placed ones, **in
   the order it came here** (until the fourth round: by time and id). Between channels: each
   channel's head, by the message's time, then id. A role's code is sought only in the
   channels its scope's rule covers (a manager's project, a teamlead's intent); an agent's own
   code in every channel. A channel whose orderer cannot be found now (its intent's delegation
   gone after P was replaced) has no order to read: its waiting messages are offered in the
   order they came here, each without its body, so that accepting it records `not_visible`
   (chat.md 4). Arrival order is the one order of unplaced messages a lookup can seek
   without walking what was handed over: a time is the writer's clock, and a message written
   long ago can come here last.
5. **Steps after the acceptance on a delivery whose input left P.** `reconciling`, `confirm`,
   `end_unconfirmed` and `turn_ended` all go through one function that ends such a receipt
   (in progress, its message gone) `input_lost`, whatever the step asked, and answers without
   an error, so the step's unit commits it. A confirmed one stays as it is (inputs.md 4.11).
6. **One turn, one delivery.** A confirmation, or a turn's end, that would bind a turn already
   bound to another delivery is refused, and settles nothing. The binding is read from the
   receipts alone (the side's its message names, or one whose message left P), so a confirmed
   delivery whose message is gone keeps its turn; no place is answered for it. Two bindings
   stored anyway (rows written around chat's rules) count as not certain.
7. **A resend carries its `ord`**: it is an input of the user, written for the page machine's
   side; the adapter then refuses it in any other side's unit.
8. **A cursor in the unplaced tail keeps `top`**, the highest position placed when the reading
   began. The continuation reads the tail as it was then (a message placed since stays there,
   with its `pos`) and then the placed messages up to `top`: a placement between two reads
   neither repeats nor drops a message. A cursor among the placed messages needs no more.

## Rules

9. **Removed characters**, at the post: bidirectional embeddings, overrides, isolates and
   marks (U+202A–202E, U+2066–2069, U+200E, U+200F, U+061C); zero width space, word joiner,
   invisible operators, byte order mark, Mongolian vowel separator (U+200B, U+2060–2064,
   U+FEFF, U+180E); tags (U+E0000–E007F). Joiners (U+200C, U+200D) and variation selectors
   stay: emoji and scripts need them.
10. **The unplaced tail's order**, for reading and placing: by `ord`, then time, then id; a
   message of the tail without an `ord` (a machine-stream message of a project channel,
   which the page machine places) comes before those with one. The cursor keeps the two
   groups apart, since SQLite compares no row value with a `NULL` in it.
11. **"Another delivery in progress for the agent"** counts a receipt in progress that names the
   agent and is the side's its message names; one whose message left P cannot be told apart
   by side and counts too, until it is ended `input_lost`.
12. **Ids** are UUIDv7 made by the adapter from SQLite's clock and randomness. `uuid` was
   turned down: it would be the crate's one outside dependency for ten lines, and its `v7`
   feature brings `getrandom`.

## The SQLite adapter

13. `chat_order` and `chat_read` store an absent intent or root as empty text, so a place is
   one comparable key; `message` stores them as `NULL`. `chat_delivery` has `updated_at`, and
   `agent_id` and `generation` are nullable (a refusal with no agent).
14. **perf.md 3 item 3's partial index is widened** to `chat_order(project_id, intent_id,
    thread_root, owner, pos) WHERE at_human = 1`: with the place and the orderer in the key,
    the read position is the lower bound of each place's search, so a place read to its end
    costs one probe however long its history (the unit test counts SQLite's VM steps at 60
    and 60,000 mentions). The places that have mentions are found by a few seeks each.
15. Indexes besides: `chat_order(project_id, intent_id, owner, pos)` for the next `pos`;
    `message(intent_id, ord, created_at, id)` and the partial `message(project_id, ord,
    created_at, id) WHERE intent_id IS NULL` for a channel's tail and placing;
    `message(recipient, ord, created_at, id)` for the inputs that wait for an agent;
    `message(recipient, ord, project_id, intent_id)` for its machine-stream messages, channel
    by channel, in the order they came here (the index ends in the rowid);
    `message(recipient_side, ord)` for `waiting`; `message(author, author_generation,
    author_turn)`; the partial `message(resend_of)`; `chat_delivery(agent_id, progress,
    reason)`, `(agent_id, generation, turn)` and `(owner, progress, reason)`.
16. Without statistics SQLite picks other indexes, so the queries name theirs
    (`INDEXED BY`); unit tests assert the plans and the VM steps.

## Deviations

- **Two local tables of the SQLite adapter, derived** (data.md 6.3 lists neither):
  `chat_settled` — key `recipient` (a code), `project_id`, `intent_id` (empty for none),
  `side` (the `owner` of the receipts it rests on); `arrived` (a rowid of `message`),
  `orderer`, `placed` (a `pos` of that orderer) — and `chat_hole` — key `project_id`,
  `intent_id`, `orderer`, `pos`; `message_id`. Both are registered with the store as derived
  (`sqlite::derived()`, `Schema::with_derived`), so **every whole-content apply empties them
  in its transaction**, whichever stream it replaces. They decide nothing: a message waits
  exactly when it has no receipt of the side it names; they only say where a search may
  start. Emptying them loses nothing but the time to derive them again.

  **Written** only by `settle`, in the unit that inserts a receipt (`accept`), for every code
  of the target agent that covers the channel (its id; its role's where its scope covers the
  channel) and the message's own: so an agent's two codes move on together. Each bound goes on
  from where it is, up to the first message not settled for the unit's side; what it passes,
  it passes once.

  **What they say**, for a row `(c, channel, S)`:
  - (A) every machine-stream message of `c` in the channel with a rowid up to `arrived`
    names `S` and has `S`'s receipt;
  - (P) every row of `orderer` in the channel with a `pos` up to `placed` whose message is
    here now and is a waiting machine-stream message of `c` is in `chat_hole`. (`settle`
    passes a row whose message is here only when it is settled for `c` on `S`, and keeps a
    row whose message is not here as a hole; a hole is dropped only when its message is here
    and waits for nobody: an input, a message for the user or for nobody, or one with the
    receipt of the side it names.)

  **Why they stay true with no check at read time** (a proof sketch). Between two whole
  contents, chat's rows change only by local units and increments (store NOTES 16). Neither
  deletes a message, an order row or a receipt (chat deletes none; an owner's increments
  carry what the owner did), and neither rewrites a message's recipient, side or `ord`. So:
  - *A message* that comes (a local post, an increment) gets a rowid above the largest
    here; the message at `arrived` is still here, so the new one sorts above (A)'s bound
    and (A) speaks of it not at all. It sorts below nothing.
  - *An order row* that comes is the orderer's next: an increment continues the orderer's
    history (a copy of another history comes whole, and empties the tables), and the
    orderer gives `pos` as one more than its highest; a local placement does the same. So it
    sorts above `placed`. A message that comes for a row already passed (its row came first,
    or it left with a P that was replaced and its row stayed) sorts below `placed` by its
    `pos`: it is in `chat_hole`, where the lookup looks.
  - *A receipt* that comes, or changes, only settles more; none is taken away.
  - *The orderer changes* (a delegation moves or goes): `placed` is read only with the
    orderer it was derived for; `arrived` does not depend on one.
  - *A unit rolls back*: what it derived rolls back with it.
  - *A whole content* replaces a stream: the rows may leave, come back with other rowids,
    come in another order or from another history; the tables are emptied in that
    transaction, and derived again from the synced rows by the next receipts.

  So the probes of the fourth round (the anchor receipt's time, the message at `arrived`,
  the order row at `placed`) are gone: each tried to tell a replacement after the fact, and
  a replacement no longer leaves anything to tell. None is kept: no increment can break (A)
  or (P).

  **The lookup** (`Port::head`, per code, then the codes' heads compared: placed by `pos`,
  else unplaced by arrival). Every waiting message of `c` came after `arrived` (A). When no
  more than 32 did, they are looked at one by one. Otherwise: the orderer's rows are walked
  from `placed` to the first waiting one; the holes at or below `placed` are looked at (P);
  and, when no placed message waits, the messages after `arrived` are walked in the order
  they came to the first waiting unplaced one. With no orderer, that last walk alone.

  The sentence data.md 6.3 would need is under TEXT in the delivery note: chat's two derived
  tables, of its SQLite adapter, registered with the store as derived.

  A rule they rest on that the store cannot check: a schema step that rewrites `message`,
  `chat_order` or `chat_delivery` (copies them in another order, renumbers rowids) empties
  `chat_settled` and `chat_hole` in the same step. `VACUUM` may renumber rowids too; the
  store runs none.

## Open

- **The inputs** still walk what was handed over: the first waiting input of an agent skips
  the inputs already receipted for it (1,200,015 VM steps behind 60,000, against 1,215
  behind 60), and `waiting` with no `after` skips the side's receipted inputs. A bound by
  `ord` in `chat_settled` would do it (data.md 6.1: the counter moves in the input's own
  transaction, and P's increments continue its history), with no check now that the store
  empties the table. Not in this round.
- **Where a lookup still walks**: a code's first lookup in a channel where more than 32 of
  its messages came since its arrival bound walks the orderer's rows from its `placed`
  (none yet: the channel's start) to its first waiting one, through others' messages; after
  the first receipt of that agent in the channel, no more. The holes at or below the bound
  are looked at on each lookup that walks: as many as placed messages that are not here (a
  replaced P's inputs placed in an intent channel), not as many as were handed over.
- **Derived only where a receipt is inserted.** A machine that got the receipts instead (a
  new page machine that adopted P; a copy replaced whole) has no bounds until its side
  inserts a receipt in that channel: until then each lookup there is the walk from the
  channel's start, also on an empty queue (architecture check P3-5). Correct, only slow; the
  side's own reaction could derive them in a unit if it shows.
- **Finding the channels** still visits each channel the code ever had a message in; the
  tail and the placing of a channel skip the messages another stream wrote that are placed
  already (unchanged).
- **`MachineId`** is still written by hand beside the `ids!` macro, with its own error type
  (architecture check P3-6): the store names `BadMachineId`; not changed here.
- **The two resend questions** are built as reading (a) of each, in the one function
  `resendable`: only the user's own message, once per message.
- **A receipt of a wrong side whose message is gone** still holds the agent it names: with
  the message gone, nothing tells its side from the right one. Such a row is written only
  around chat's rules.
