# Readings of the design

The crate follows `docs/design/next/chat.md` sections 1 to 8 as revised after the chat
slice's reviews, the chat rows of data.md sections 1, 2 and 6, and code.md 4.5. What the
text settles is not repeated here; these are the places where it is silent or could not be
built as written.

**Delivery is not chat's.** Whether a message reached its agent, in what order messages are
handed over, which turn a delivery is bound to and whether that turn answered it are the
`delivery` module's (`crates/workriver/src/delivery/`, `docs/design/next/delivery.md`): it
is the only writer of a delivery's state. Chat keeps the messages, their places and order in
a channel, and answers `delivery`'s questions about a message (`addressed`, `form`,
`place_of`, `replied`). Chat has no receipt, no delivery table and no hand-over bounds.

## The interface

1. **`TeamOf` is the `fn` pointer chat.md 4 gives.** Rust coerces a function to it once the
   backend is named where `Chat::new` is called (`Chat::<Sqlite>::new(b, team_of)`; a generic
   `work` function as `team_of::<Sqlite>`); with the backend left to inference it does not.
2. **A resend carries its `ord`**: it is an input of the user, written for the page machine's
   side; the adapter then refuses it in any other side's unit.
3. **A backward cursor in the unplaced tail keeps `top`**, the highest position placed when
   the reading began; the continuation reads the tail as it is now (what is not placed now)
   and then the placed messages up to `top`. A message placed between two reads is placed
   past `top`: going back gives it neither in the tail nor below `top`, and the reading's
   `upto` gives it forward at its place. The tail as it was when the reading began (the
   earlier reading) needed a branch for "placed above `top`" that read every placement since
   the reading began (2.76 million VM steps for one page at 60,000 messages); chat.md 4 says
   it as the manager's decision to reverse.

## Rules

4. **Removed characters**, at the post: bidirectional embeddings, overrides, isolates and
   marks (U+202A–202E, U+2066–2069, U+200E, U+200F, U+061C); zero width space, word joiner,
   invisible operators, byte order mark, Mongolian vowel separator (U+200B, U+2060–2064,
   U+FEFF, U+180E); tags (U+E0000–E007F). Joiners (U+200C, U+200D) and variation selectors
   stay: emoji and scripts need them.
5. **The unplaced tail's order**, for reading and placing: by `ord`, then time, then id; a
   message of the tail without an `ord` (a machine-stream message of a project channel,
   which the page machine places) comes before those with one. The cursor keeps the two
   groups apart, since SQLite compares no row value with a `NULL` in it.
6. **Ids** are UUIDv7 made by the adapter from SQLite's clock and randomness. `uuid` was
   turned down: it would be the crate's one outside dependency for ten lines, and its `v7`
   feature brings `getrandom`.

## The SQLite adapter

7. `chat_order` and `chat_read` store an absent intent or root as empty text, so a place is
   one comparable key; `message` stores them as `NULL`.
8. **perf.md 3 item 3's partial index is widened** to `chat_placed(project_id, intent_id,
   thread_root, owner, pos, message_id) WHERE at_human = 1` (on the record of the placed that
   are here, 14): with the place and the orderer in the key,
   the read position is the lower bound of each place's search, so a place read to its end
   costs one probe however long its history (the unit test counts SQLite's VM steps at 60
   and 60,000 mentions). The places that have mentions are found by a few seeks each.
9. Indexes besides: `chat_order(project_id, intent_id, owner, pos)` for the next `pos`;
   the key of `chat_placed(project_id, intent_id, thread_root, orderer, pos)` for a place's
   placed messages;
   `message(intent_id, ord, created_at, id)` and the partial `message(project_id, ord,
   created_at, id) WHERE intent_id IS NULL` for a channel's tail and placing;
   `message(intent_id, thread_root)` and the partial `message(project_id, thread_root) WHERE
   intent_id IS NULL` for a place's arrivals (a key ends with the rowid, the order of
   arrival); `chat_unplaced(project_id, intent_id, thread_root, ord, created_at,
   message_id)` for the tail; `message(recipient_side, ord)` for what arrives on a side, in order; the partial
   `message(recipient_side, id) WHERE void_at IS NOT NULL` for the voided ones;
   `message(author, author_generation, author_turn)` for a turn's posts; the partial
   `message(resend_of)`.
10. Without statistics SQLite picks other indexes, so the queries name theirs
    (`INDEXED BY`); unit tests assert the plans and the VM steps.

## The reads around a message, forward and of the unread rows (page.md 21.2 item 1)

11. **A forward cursor** (`newer`, `upto`, page.md 21.2 rule 4) is `After { pos, tail, seen }`
    while the tail has more past its place, and `Arrived { pos, seen }` at the end (the tail's
    place is its end); both go on through one function, `onward`. `seen` is the last
    message that arrived here when it was given, its rowid with its id. Going on looks first
    at the arrivals past `seen` the reader passed (a body behind its place at or below `pos`;
    an unplaced message whose tail key is at or before the tail's place, every one at the
    end), at most `limit` + 1 of them: with more than `limit`, `seen` moves to the last
    looked at and the page ends (what was looked at and not given lies ahead: placed past
    `pos`, or in the tail past its place). Otherwise `seen` moves to the newest arrival and
    the page reads the placed past `pos`, then the tail past its place. **Why that is
    complete**: within one content epoch rows are never removed and a side places past its
    highest `pos`, so a message the reader has not been given is placed past `pos`, in the
    tail past its place, or arrived after `seen` and was passed (the first part). **Why a
    message is never given twice at one position**: everything a page gives arrived at or
    before the `seen` it returns, and the first part takes only what arrived after it; the
    one repeat is a message given unplaced and again at its place. **A position is valid
    only for the content it was read from**: the cursor carries the store's content epoch
    (`View::content_epoch`, the store's `meta`), which only a whole content advances, in
    its own unit; `current` refuses another epoch, and a `seen` whose rowid no longer names
    its id, for every read that takes a position (`Refusal::Gone`). `UnreadAt` carries it
    too. `read` refuses a forward cursor and `read_after` a backward one
    (`Refusal::WrongWay`); both are `position.invalid` on the wire.
12. **Around a message**: `(limit - 1) / 2` older than it when there are, it, the rest
    newer; a short side gives its room to the other.
13. **Indexes**: `placed` and `placed_after` on the key of `chat_placed` (`pos` past the
    cursor, the placed whose message is here); a thread's
    page takes its replies there in `pos` order with the limit, then adds the root and
    sorts that page; the tail on `chat_unplaced_place` past the cursor; the arrivals a
    reader passed on `chat_unplaced_arrival` and `chat_late_arrival` past `seen` (covering,
    each limited to the page before the union), the last arrival on the place's arrival
    index; the unread rows on `chat_placed_mention` from the larger of the read position and
    the cursor, and an unread position's row by its key; the reply counts one seek of
    `chat_placed`'s key per root (`thread_root IN` a JSON list). These are the smallest set:
    each read is one seek plus at most the page's rows, and the unit tests assert the plans
    and the VM steps at 600 and 60,000 messages, the review's four worst cases among them
    (`the_four_worst_reads_cost_a_page_however_long_the_channel`).
14. **The record is derived** (code.md checklist row 2). "Not placed by the orderer" is an
    anti-join from `message` to `chat_order`: no index on `message` can say it (a partial
    index names columns of its own table only), so from the newest or from its start the
    tail's query visited the channel's whole group when the tail was empty (measured on
    `year/10`'s longest channel before: 0.5 and 1.5 ms, linear in the channel).
    `chat_unplaced` holds the messages with no order row, with their arrival; `chat_late` the
    bodies that came after their order row; `chat_noted` the rowid through which `message`
    and `chat_order` were looked at; `chat_placed` every order row whose message is here
    (the review found a page of the placed walking the order rows whose bodies had not come:
    420,056 VM steps for a two-row page at 60,000 such rows; on the record, 60 at any size).
    `noting` (six statements, each past its mark) is the
    part's derive step (`Part::derive`): the store runs it in every unit that changes synced
    rows (a local write, an increment, a whole content after it empties the record) and at
    open, so the reads trust the record and look at nothing past it. The four tables and
    their indexes are created, checked and rebuilt together (`Part::at_open`: any of them
    missing, all are dropped and made again).

## Open

- **The two resend questions** are built as reading (a) of each, in the one function
  `resendable`: only the user's own message, once per message.
