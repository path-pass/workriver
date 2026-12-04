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
3. **A backward cursor in the unplaced tail keeps `top`**, the highest position placed when the reading
   began. The continuation reads the tail as it was then (a message placed since stays there,
   with its `pos`) and then the placed messages up to `top`: a placement between two reads
   neither repeats nor drops a message. A cursor among the placed messages needs no more.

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
8. **perf.md 3 item 3's partial index is widened** to `chat_order(project_id, intent_id,
   thread_root, owner, pos) WHERE at_human = 1`: with the place and the orderer in the key,
   the read position is the lower bound of each place's search, so a place read to its end
   costs one probe however long its history (the unit test counts SQLite's VM steps at 60
   and 60,000 mentions). The places that have mentions are found by a few seeks each.
9. Indexes besides: `chat_order(project_id, intent_id, owner, pos)` for the next `pos`;
   `chat_order(project_id, intent_id, thread_root, pos)` for a place's messages;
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
    while it goes on through the order (the placed past `pos`, then the tail past `tail`;
    `seen` is the last arrival when the reading began), and `Arrived { pos, seen }` at the
    end: `seen` is the last message that arrived here when it was given, its rowid with its
    id. From `Arrived`, the arrivals past `seen` that are not placed or are placed at or
    below `pos` come first, in the order they arrived; once they are all given, the placed
    past `pos`, and `seen` moves to the newest arrival. **Why that is complete**: a message
    that neither the pages given nor the older pages behind them reach is placed above
    `pos` (the second part reads it) or arrived after `seen`: one here when `seen` was
    given was placed at or below `pos` or in the tail, both of which those pages cover.
    The first part takes the late ones not placed above `pos`, in rowid order, so no page
    boundary skips one. The arrivals come first so that
    `seen` does not pass one before it is given; a message that moves from the tail to its
    place is the one given twice. The earlier "end bump" (the tail position moved to the
    newest `ord` at the end) is gone: it passed a later message without an `ord`. The
    rowid check of `seen`'s id refuses a position whose message went with a whole content
    (`Refusal::Gone`). `read` refuses a forward cursor and `read_after` a backward one
    (`Refusal::WrongWay`); both are `position.invalid` on the wire.
12. **Around a message**: `(limit - 1) / 2` older than it when there are, it, the rest
    newer; a short side gives its room to the other.
13. **Indexes**: `placed_after` on `chat_order_place` (`pos` past the cursor); a thread's
    page takes its replies there in `pos` order with the limit, then adds the root and
    sorts that page; the tail on `chat_unplaced_place` past the cursor; the arrivals and
    the last arrival on the place's arrival index past the rowid; the unread rows on
    `chat_order_mention` from the larger of the read position and the cursor, and an
    unread position's row by its key; the reply counts one seek of `chat_order_place` per
    root (`thread_root IN` a JSON list). The unit tests assert the plans and the VM steps
    at a small and a 60,000-message channel.
14. **The unplaced tail is a derived table** (code.md checklist row 2). "Not placed by the
    orderer" is an anti-join from `message` to `chat_order`: no index on `message` can say
    it (a partial index names columns of its own table only), so from the newest or from
    its start the tail's query visited the channel's whole group when the tail was empty
    (measured on `year/10`'s longest channel before: 0.5 and 1.5 ms, linear in the
    channel). `chat_unplaced` holds the messages with no order row; `chat_noted` the rowid
    through which `message` and `chat_order` were looked at. `noting` (three statements,
    each past its mark) runs in the unit that writes a message, after a unit that places,
    when an order backlog is read and at open (`Part::at_open`). A message that came in
    another stream's apply is past the mark until then, and the tail's query takes those
    past the mark as candidates too, so it is read before chat looks. A whole content
    empties both tables, and the next noting looks from the start once.

## Open

- **The two resend questions** are built as reading (a) of each, in the one function
  `resendable`: only the user's own message, once per message.
