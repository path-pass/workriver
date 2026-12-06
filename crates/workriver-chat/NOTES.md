# Readings of the design

The crate follows `docs/design/next/chat.md` sections 1 to 8 as revised after the chat
slice's reviews, the chat rows of data.md sections 1, 2 and 6, code.md 4.5, and
services.md 11.3 step 2 (one writer in chat: `pos` at the post). What the text settles is
not repeated here; these are the places where it is silent or could not be built as written.

**Delivery is not chat's.** Whether a message reached its agent, in what order messages are
handed over, which turn a delivery is bound to and whether that turn answered it are the
`delivery` module's (`crates/workriver/src/delivery/`, `docs/design/next/delivery.md`): it
is the only writer of a delivery's state. Chat keeps the messages, their places and their
`pos` in a channel, and answers `delivery`'s questions about a message (`addressed`, `form`,
`place_of`, `replied`). Chat has no receipt, no delivery table and no hand-over bounds. What
arrives on a side (`recipient_side`, `ord`, `Source`, `Seen`) stays as delivery reads it
until step 3 of services.md 11.3.

## The interface

1. **`TeamOf` is the `fn` pointer chat.md 4 gives.** Rust coerces a function to it once the
   backend is named where `Chat::new` is called (`Chat::<Sqlite>::new(b, team_of)`; a generic
   `work` function as `team_of::<Sqlite>`); with the backend left to inference it does not.
   It answers the intent's project only: no orderer is left to compare a side with.
2. **A resend carries its `ord`**: it is an input of the user, written for the page machine's
   side; the adapter then refuses it in any other side's unit.
3. **The page machine is not chat's.** Chat answers from the one store it is given; which
   machine serves the page, and refusing a read under another, is the service's route.

## Rules

4. **Removed characters**, at the post: bidirectional embeddings, overrides, isolates and
   marks (U+202A–202E, U+2066–2069, U+200E, U+200F, U+061C); zero width space, word joiner,
   invisible operators, byte order mark, Mongolian vowel separator (U+200B, U+2060–2064,
   U+FEFF, U+180E); tags (U+E0000–E007F). Joiners (U+200C, U+200D) and variation selectors
   stay: emoji and scripts need them.
5. **`pos`** is one above the highest of the message's channel (a channel's threads
   included), given by the statement that inserts the message, in the posting unit. With one
   writer a message's `pos` never changes and no row leaves, so a position is a `pos` and
   nothing else: no epoch, no tail, no record of arrivals.
6. **Ids** are UUIDv7 made by the adapter from SQLite's clock and randomness. `uuid` was
   turned down: it would be the crate's one outside dependency for ten lines, and its `v7`
   feature brings `getrandom`.

## Positions

7. **A cursor** is `Back(pos)` (`older`: the messages below it) or `Forward(pos)` (`newer`
   and `upto`: the messages above it), written as `b<pos>` or `f<pos>`. `read` refuses a
   forward cursor and `read_after` a backward one (`Refusal::WrongWay`, `position.invalid`
   on the wire). A page read back from the newest has `upto` at its newest `pos`, so
   catching up from it gives what was written since.
8. **Around a message**: `(limit - 1) / 2` older than it when there are, it, the rest
   newer; a short side gives its room to the other.
9. **An unread position** (`UnreadAt`) is the place and the `pos` of the last row given; the
   next page goes on past it, in the index's order of places.

## The SQLite adapter

10. `chat_read` stores an absent intent or root as empty text, so a place is one comparable
    key; `message` stores them as `NULL` and compares them with `IS`, which SQLite's indexes
    take as equality.
11. **Indexes**: `message(project_id, intent_id, pos)` for the next `pos` (one seek);
    `message(project_id, intent_id, thread_root, pos)` for a place's pages (a thread's page
    takes its replies there in `pos` order with the limit, then adds the root and sorts that
    page) and the reply counts (one seek per root, `thread_root IN` a JSON list); the partial
    `message(project_id, intent_id, thread_root, pos) WHERE recipient = 'human'` for the
    unread rows and counts, from the larger of the read position and the cursor (perf.md 3
    item 3: a place read to its end costs one probe however long its history);
    `message(recipient_side, ord)` for what arrives on a side, in order; the partial
    `message(recipient_side, id) WHERE void_at IS NOT NULL` for the voided ones;
    `message(author, author_generation, author_turn)` for a turn's posts; the partial
    `message(resend_of)`.
12. Without statistics SQLite picks other indexes, so the queries name theirs
    (`INDEXED BY`); unit tests assert the plans and the VM steps.

## Open

- **The two resend questions** are built as reading (a) of each, in the one function
  `resendable`: only the user's own message, once per message.
