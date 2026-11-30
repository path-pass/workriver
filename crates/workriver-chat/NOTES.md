# Readings of the design

The crate follows `docs/design/next/chat.md` sections 1 to 8 (revision 3.4), the chat rows of
data.md sections 1, 2 and 6, and code.md 4.5. Where the text could not be built as written or
was silent, this is the smallest reading taken.

## The interface of chat.md section 4

1. **`Scope` carries the page machine now** (`hub`). `read` and `mark_read` refuse a `Hub`
   other than it; chat cannot read who the page machine is, so `access` puts it in the scope
   it builds in the same transaction.
2. **A scope's places are areas that carry what chat cannot look up**: `Area::Project(p)`,
   `Area::Intent { project, intent, team }`, `Area::Thread { project, intent, team, root }`
   (a blind worker's). An intent channel's ordering machine (its team's machine) is needed to
   write and to read its order rows, and the project to store a message's place; both come
   from the area. `Place` stays `Channel::Project(id) | Channel::Intent(id)` and a root.
3. **`Routing.ord`**: the input's `ord`, taken by the caller from `inputs`' counter in the
   same unit. `post` had no argument for it. Chat does not check that a message written for
   the page machine's side has one.
4. **`post` takes `Option<Place>`**: none answers in the place of the delivery the author's
   certain turn is bound to (confirmed); otherwise `NoPlace`.
5. **`turn_ended` takes `Posts`**: `Complete` is the sidecar's statement that it saw the
   turn's posts completely, the only way to `not_answered`.
6. **`accept` answers what it recorded** (`Accepted`, or `NotAccepted` with its reason), so
   the runtime knows whether to act. A receipt that exists is kept and returned.
7. **`order_arrived(tx, scope)`**: workriver's own scope on that side; its post areas are
   the channels to look at. A side places only the channels it orders.
8. **`Confirm` has one value, `Handed`.**
9. **The delivered form needs the author's role**, which chat cannot read:
   `Message::form(role)` takes it from the caller's records. `Pending.message` is none when
   the agent may not read the place; accepting it then records `not_visible`.
10. **`subscribe` returns a `Result`**: only the user subscribes.

## Rules

11. **The user's message without an @** goes to the channel's owner: chat takes the manager
    (page machine's side) or the teamlead (the area's team) from the area. Otherwise chat
    checks only that the recipient and its side fit each other and the author; whether the
    author may reach the recipient (chat.md 2, last line) is decided by `access` before it
    builds `Routing`.
12. **Removed characters**, at the post, so that the stored, shown and delivered text agree:
    bidirectional embeddings, overrides, isolates and marks (U+202A–202E, U+2066–2069,
    U+200E, U+200F, U+061C); zero width space, word joiner, invisible operators, byte order
    mark, Mongolian vowel separator (U+200B, U+2060–2064, U+FEFF, U+180E); tags
    (U+E0000–E007F). Joiners (U+200C, U+200D) and variation selectors stay: emoji and scripts
    need them.
13. **An empty text** (after the removal) is refused for every post, not only for handoffs.
14. **A long text**: over 4096 bytes, a list gets its first 1,200 characters cut to 12 lines,
    and `long`; `full` returns it whole.
15. **The read position never moves back.**
16. **Hand-over order**: messages with an `ord` first, by `ord`; then each channel's earliest
    by the `pos` its own writer gave it, the earliest of those by `created_at`, then `id`.
    Nothing is returned while a delivery to the agent is `accepted`.
17. **A receipt is written only in a unit of the side the message names** (the adapter
    refuses another), and read only from that side.
18. **Ids** are UUIDv7 made by the adapter from SQLite's clock and randomness, with
    `created_at` from the same clock; no new dependency.

## The SQLite adapter

19. Columns follow chat.md and data.md 6; `chat_delivery` has `updated_at` (its row changes).
    `chat_read` stores an absent intent or root as empty text (they are in its key);
    `chat_order` and `message` store them as `NULL`.
20. Indexes besides perf.md 3's two: `chat_order(project_id, intent_id, owner, pos)` for the
    next `pos`, `message(project_id, intent_id, owner)` for what another stream wrote,
    `message(recipient, project_id, intent_id)` for what waits for an agent,
    `message(author, author_generation, author_turn)` for a turn's posts,
    `chat_delivery(agent_id, progress)` and `(agent_id, generation, turn)`.
21. Without statistics SQLite took `chat_order_last` for a page, so the page and unread
    queries name perf.md 3's indexes (`INDEXED BY`); unit tests assert their plans.

## Not built here

- **Resend** (`resend_of`): no function sets it; inputs.md 1.4 checks the receipt in the
  transaction, which wants a chat function of its own.
- **The gate "project state is current"** (inputs.md 1.6) is not in `next_for`, which returns
  inputs and machine-stream messages alike; holding back only the inputs needs an argument.
- **Cost**: `waiting` looks at every message ever addressed to the agent (or its role) and
  skips the receipted ones; `unplaced` at every message of the channel another stream wrote.
  To be measured with perf.md's generator.
