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
   waiting. A waiting message its orderer has not placed comes after the placed ones, by time
   and id; so do the waiting messages of a channel whose orderer cannot be found now (its
   intent's delegation gone after P was replaced), each offered without its body, so that
   accepting it records `not_visible` (chat.md 4). Between channels: each channel's head, by
   the message's time, then id. A role's code is sought only in the channels its scope's rule
   covers (a manager's project, a teamlead's intent); an agent's own code in every channel.
   Every order is a function of the rows: applying the same whole content again changes none
   (the fifth round read the unplaced by arrival here, which a whole content renumbers).
   **A role's message waits only on the side that answers for the role now** (chat.md 3.2: a
   message waits for the side it names; only that side writes its receipt): the manager's
   messages on the page machine's side, a teamlead's on the intent's team machine. A message
   for the teamlead of a team that moved names the former machine; it is that machine's to
   hand over, and is neither offered nor waited behind elsewhere. A message for an agent by
   id waits wherever it is asked for (an agent stays on its machine).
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
    by channel, in the order they came here (the index ends in the rowid: the bounds' walks
    by arrival), and `message(recipient, ord, project_id, intent_id, created_at, id)` for the
    same by time and id;
    `message(recipient_side, ord)` for `waiting`; `message(author, author_generation,
    author_turn)`; the partial `message(resend_of)`; `chat_delivery(agent_id, progress,
    reason)`, `(agent_id, generation, turn)` and `(owner, progress, reason)`.
16. Without statistics SQLite picks other indexes, so the queries name theirs
    (`INDEXED BY`); unit tests assert the plans and the VM steps.

## Deviations

- **A local table of the SQLite adapter, derived** (data.md 6.3 does not list it):
  `chat_settled`, key `recipient` (a code), `project_id`, `intent_id` (empty for none);
  `side` (the side that answered for the code when it was derived: empty for an agent, the
  page machine's for the manager, the team's machine for a teamlead); `arrived` (a rowid of
  `message`), `at`, `at_id` (a time and id), `orderer`, `placed` (a
  `pos` of that orderer), `passed` (a rowid). Registered with the store as derived, as part
  of chat's whole share of the schema (`sqlite::part()`, `Schema::with_part`, the one thing an
  assembler takes of chat's schema): **every whole-content apply empties it in its
  transaction**, whichever stream it replaces. The lookup refuses (`Broken`, saying what to
  register) a store that does not register it and `chat_settled_input` as derived. It decides nothing: a message waits
  exactly when it has no receipt of the side it names; the table only says where a search
  may start. Emptying it loses nothing but the time to derive it again.

  **Settled** is the message's own state: it has the receipt of the side it names. A bound
  also passes a message that names another side than its row's `side`: that message does not
  wait for this code here. Derived for another side (the team moved), the row says nothing and
  everything starts again. Which
  side wrote that receipt, and which side's unit derives the bounds, does not enter: a team
  that moved from G to X finds a message G settled settled, and one that names G and has no
  receipt waiting, as the lookup does. So the bounds have no side; any unit that inserts a
  receipt moves them.

  **What they say**, for a row `(c, channel)`, of the code's machine-stream messages there:
  - (A) every one with a rowid up to `arrived` is settled;
  - (T) every one with a rowid up to `passed` and a time and id up to `(at, at_id)` is
    settled;
  - (P) every row of `orderer` with a `pos` up to `placed` whose message has a rowid up to
    `passed` is not the code's waiting message (`placed` and `passed` are about the orderer
    they were derived with; another, or none, starts them from nothing).

  **Written** only by `settle`, in the unit that inserts a receipt (`accept`), for every code
  of the target agent that covers the channel and the message's own. `arrived` and `at` go on
  over settled messages (by arrival, by time and id); `placed` over rows whose message is not
  here, or is not the code's waiting message; `passed` over messages that are settled, or
  that wait and are later than `at` and not placed at or below `placed` (those the walks
  from `at` and from `placed` find). What a bound passes, it passes once.

  **Why they stay true with no check at read time** (a proof sketch). Between two whole
  contents, chat's rows change only by local units and increments (store NOTES 16); neither
  deletes a message, an order row or a receipt, nor rewrites a message's recipient, side,
  time or `ord`. So:
  - *A message* that comes gets a rowid above the largest here; the message at each rowid
    bound is still here, so the new one is above `arrived` and `passed`: (A), (T) and (P)
    speak of it not at all. That is how a message older than `at`, or one whose order row
    came first and was passed while it was not here, is still found: the lookup looks at what
    came after `passed`.
  - *An order row* that comes is its orderer's next (an increment continues that history; a
    local placement is one more than the highest), so it is above `placed`.
  - *A receipt* that comes, or changes, only settles more; none is taken away. A message
    settled stays settled whichever side asks.
  - *A walk* passes a waiting message only where the claim allows it: `at` and `arrived` never
    pass one; `placed` never passes a waiting message of the code that is here; `passed` only
    one later than `at` and not placed at or below `placed`, and neither bound can later move
    past it while it waits (the walks stop at it); if its orderer places it later, the row is
    above `placed`.
  - *The orderer changes* (a delegation moves, or a P without it replaces this one):
    `placed` and `passed` start again; `arrived` and `at` have no orderer.
  - *A unit rolls back*: what it derived rolls back with it. *A whole content*: the table is
    emptied in that transaction.

  **The lookup** (`Port::head`, per code; then placed heads by `pos`, else unplaced by time
  and id). Every waiting message of the code came after `arrived` (A): when at most 32 did,
  they are looked at one by one. Otherwise: those that came after `passed` and wait (late
  ones), the orderer's rows walked from `placed` to the first waiting one, and the unplaced
  walked by time and id from `at`; with neither `placed` nor `at` derived, no message can be
  late and the first is not done. A placed message that is not here costs one step of the
  walk that passes it, once; nothing after.

  **`chat_settled_input`**, derived and registered the same way: key `recipient`,
  `project_id`, `intent_id` (the scope a code's inputs are read in: an agent's anywhere, the
  manager's of a project, a teamlead's of an intent), `side`, `ord`: every input of the code
  in that scope with an `ord` up to it is settled or names another side. Moved by the same
  `settle`. It holds between whole contents because an input's `ord` is P's counter, moved in
  the input's own transaction: an input that comes has an `ord` above every one here (a copy
  of P of another history comes whole and empties the table). `first_input` starts above it.

  **`busy`** reads the partial index `chat_delivery_busy(agent_id) WHERE` in progress (a
  non-unique partial index on a synced table: the store's checks allow it), so it visits the
  agent's open deliveries only.

  A rule the store cannot check: a schema step that rewrites `message`, `chat_order` or
  `chat_delivery` (copies them in another order, renumbers rowids) empties `chat_settled` in
  the same step. `VACUUM` may renumber rowids too; the store runs none.

## Open

- **A batch of late bodies** (final check P2-2, deferred): when the orderer's stream arrives
  before the writer's, the bodies that come later wait at or below `placed` and pin `passed`
  until each is receipted; every lookup reads all those still waiting to find the lowest
  `pos` (1.1M / 4.4M / 17.4M VM steps to drain 250 / 500 / 1,000). Finding their head without
  reading them needs a record of them ordered by `pos`, kept as they are passed and dropped as
  they are receipted (a derived table like the removed `chat_hole`, written by `settle`, read
  by a seek on `pos`): a new mechanism, not made in this round.
- **Where a lookup still walks**: the first lookup after many of a code's messages came, and
  before its agent's next receipt in the channel, looks at each of them for a late one (they
  came after `passed`); a code's first lookup in a channel where more than 32 of its messages
  came since its arrival bound walks the orderer's rows from its `placed` through others'
  messages. Each once per arrival and receipt, not per message handed over.
- **Derived only where a receipt is inserted.** A machine that got the receipts instead (a
  new page machine that adopted P; any copy after a whole content) has no bounds until a
  receipt is inserted there for the code and channel: until then its lookups walk from the
  channel's start (architecture check P3-5).
- **Finding the channels** still visits each channel the code ever had a message in; the
  tail and the placing of a channel skip the messages another stream wrote that are placed
  already (unchanged).
- **`MachineId`** is still written by hand beside the `ids!` macro (architecture check P3-6).
- **The two resend questions** are built as reading (a) of each, in the one function
  `resendable`: only the user's own message, once per message.
- **A receipt of a wrong side whose message is gone** still holds the agent it names: with
  the message gone, nothing tells its side from the right one. Such a row is written only
  around chat's rules.
