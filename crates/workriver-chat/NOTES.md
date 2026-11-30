# Readings of the design

The crate follows `docs/design/next/chat.md` sections 1 to 8 as revised after the chat
slice's reviews, the chat rows of data.md sections 1, 2 and 6, and code.md 4.5. What the
text settles is not repeated here; these are the places where it is silent or could not be
built as written.

## The interface

1. **`TeamOf` is a boxed function**, `Box<dyn Fn(&B, &B::View<'_>, &IntentId) -> …>`, and
   `Chat::new` takes any such function. The text's `fn` pointer cannot be passed: Rust does
   not coerce a function item to a pointer type whose argument is a higher-ranked associated
   type (`<Sqlite as Backend>::View<'_>`), so `node` could not hand `work`'s function over.
   Same arguments, same answer.
2. **The order of `accept`'s checks.** After `Already`, a target that is not the message's
   recipient, and a refusal with no target whose reason names an agent, are refused before
   `Later` is considered: they are program errors whatever the agent's state.
3. **`waiting` returns each message** (`Pending.message` is never none there): it takes no
   scope, and the runtime that calls it gives nothing of it to an agent.
4. **Between channels in the hand-over order**: the waiting machine-stream message earliest
   by time, then id, picks the channel; that channel's earliest by `pos` is returned. Where
   time and `pos` agree, as on one machine's clock, this is chat.md 3's order.

## Rules

5. **Removed characters**, at the post: bidirectional embeddings, overrides, isolates and
   marks (U+202A–202E, U+2066–2069, U+200E, U+200F, U+061C); zero width space, word joiner,
   invisible operators, byte order mark, Mongolian vowel separator (U+200B, U+2060–2064,
   U+FEFF, U+180E); tags (U+E0000–E007F). Joiners (U+200C, U+200D) and variation selectors
   stay: emoji and scripts need them.
6. **The unplaced tail's order**, for reading and placing: by `ord`, then time, then id; a
   message of the tail without an `ord` (a machine-stream message of a project channel,
   which the page machine places) comes before those with one. The cursor keeps the two
   groups apart, since SQLite compares no row value with a `NULL` in it.
7. **"Another delivery in progress for the agent"** counts every receipt that names the
   agent and is in progress, its message here or not: one whose input left P holds the agent
   until it is ended `input_lost`.
8. **Ids** are UUIDv7 made by the adapter from SQLite's clock and randomness. `uuid` was
   turned down: it would be the crate's one outside dependency for ten lines, and its `v7`
   feature brings `getrandom`.

## The SQLite adapter

9. `chat_order` and `chat_read` store an absent intent or root as empty text, so a place is
   one comparable key; `message` stores them as `NULL`. `chat_delivery` has `updated_at`, and
   `agent_id` and `generation` are nullable (a refusal with no agent).
10. **perf.md 3 item 3's partial index is widened** to `chat_order(project_id, intent_id,
    thread_root, owner, pos) WHERE at_human = 1`: with the place and the orderer in the key,
    the read position is the lower bound of each place's search, so a place read to its end
    costs one probe however long its history (the unit test counts SQLite's VM steps at 60
    and 60,000 mentions). The places that have mentions are found by a few seeks each.
11. Indexes besides: `chat_order(project_id, intent_id, owner, pos)` for the next `pos`;
    `message(intent_id, ord, created_at, id)` and the partial `message(project_id, ord,
    created_at, id) WHERE intent_id IS NULL` for a channel's tail and placing;
    `message(recipient, ord, created_at, id)` for what waits for an agent;
    `message(recipient_side, ord)` for `waiting`; `message(author, author_generation,
    author_turn)`; the partial `message(resend_of)`; `chat_delivery(agent_id, progress,
    reason)`, `(agent_id, generation, turn)` and `(owner, progress, reason)`.
12. Without statistics SQLite picks other indexes, so the queries name theirs
    (`INDEXED BY`); unit tests assert the plans and the VM steps.

## Open

- **Walks over history that remain**, each one index probe per row: the first waiting
  message of an agent skips the messages already receipted for it; the tail and the
  placing of a channel skip the messages another stream wrote that are placed already;
  `waiting` with no `after` skips the side's receipted inputs. Bounded by that agent's,
  channel's or side's history, not by the database; to measure with the perf generator.
- **The two resend questions** are built as reading (a) of each, in the one function
  `resendable`: only the user's own message, once per message.
