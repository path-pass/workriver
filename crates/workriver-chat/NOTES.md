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
3. **A cursor in the unplaced tail keeps `top`**, the highest position placed when the reading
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
   `message(recipient_side, ord)` for what arrives on a side, in order; the partial
   `message(recipient_side, id) WHERE void_at IS NOT NULL` for the voided ones;
   `message(author, author_generation, author_turn)` for a turn's posts; the partial
   `message(resend_of)`.
10. Without statistics SQLite picks other indexes, so the queries name theirs
    (`INDEXED BY`); unit tests assert the plans and the VM steps.

## Open

- **The two resend questions** are built as reading (a) of each, in the one function
  `resendable`: only the user's own message, once per message.
