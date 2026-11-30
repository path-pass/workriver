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
4. **The hand-over order of machine-stream messages, as built.** Within a channel: the `pos`
   the channel's orderer gave them, and nothing else (no timestamp of the message or of its
   order row); the channel's placed messages are walked in `pos` order up to the first one
   waiting. A waiting message its orderer has not placed comes after the placed ones, by time
   and id. Between channels: each channel's head, by the message's time, then id. A role's
   code is sought only in the channels its scope's rule covers (a manager's project, a
   teamlead's intent); an agent's own code in every channel.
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
    `message(recipient, ord, project_id, intent_id, created_at, id)` for its machine-stream
    messages, channel by channel;
    `message(recipient_side, ord)` for `waiting`; `message(author, author_generation,
    author_turn)`; the partial `message(resend_of)`; `chat_delivery(agent_id, progress,
    reason)`, `(agent_id, generation, turn)` and `(owner, progress, reason)`.
16. Without statistics SQLite picks other indexes, so the queries name theirs
    (`INDEXED BY`); unit tests assert the plans and the VM steps.

## Open

- **Walks over history that remain**, each one index probe per row: the first waiting
  input of an agent, and its first waiting message of a channel, skip the messages already
  receipted for it; finding its channels visits each channel it ever had a message in; the tail and the
  placing of a channel skip the messages another stream wrote that are placed already;
  `waiting` with no `after` skips the side's receipted inputs. Bounded by that agent's,
  channel's or side's history, not by the database; to measure with the perf generator.
- **The two resend questions** are built as reading (a) of each, in the one function
  `resendable`: only the user's own message, once per message.
- **A receipt of a wrong side whose message is gone** still holds the agent it names: with
  the message gone, nothing tells its side from the right one. Such a row is written only
  around chat's rules.
- **The cost of the within-channel rule.** Finding a channel's head walks the channel's
  placed messages in `pos` order from the first, all recipients', up to the first one waiting
  for the agent: about 10 VM steps each (600,038 behind 59,999 earlier messages; 46 with
  nothing before it, whatever the queue's length or its ids' order). The text gives
  `chat_order` no recipient and `message` no `pos`, so no index orders an agent's messages by
  `pos`; bounding this needs one of them (or a stated rule that an agent's messages of a
  channel are delivered in `pos` order, so the walk could start after its last receipt). The
  design's to decide.
