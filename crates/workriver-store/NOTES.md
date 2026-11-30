# Readings of the design

The store follows `docs/design/next/` at revision 3.2 (feat/next-design, c1e5c2a). Where a
sentence could be read more than one way, this is how the code reads it.

1. **The project stream's two names.** data.md 5.1 says `packet.stream` is `'P'` or a machine
   id; 5.2 item 3 says a row of P has `owner = 'hub'`. Both hold: `Stream::Project` is stored
   as `P` in `packet` and `stream_progress`, and its rows carry `hub`.

2. **The key places.** data.md 5.2 item 2 says the header marks a key column with its place
   and "the check compares non-zero", and also that "an incoming changeset whose header
   declares another key than the registered one is refused". Comparing non-zero would accept
   a key `(owner, name)` for a registered `(name, owner)`. The check compares the places
   exactly, which meets both sentences.

3. **The page machine's own P after a migration.** data.md 5.5: "Its own streams stay based
   on itself (for the page machine, P too)". The store does not know which machine is the
   page machine (that is the `hub` rows, read by sync). A migration keeps only this machine's
   own stream based; the caller that knows it is the page machine calls
   `Store::rebase_own_project`.

4. **Who the peers are, and the limit.** data.md 5.1: a packet may be deleted once every
   registered machine has applied it, and what is kept for an offline one is limited. The
   store knows no peers: `Store::trim` takes the seq each registered peer has applied (from
   their `hello`) and a limit counted in packets.

5. **"The apply rolls back".** sync.md 5.2 rule 1 needs the newest `hub` row of an applied
   P to be the one the peer announced, or the apply rolls back. So `apply` and
   `apply_whole` take a verification that runs inside their transaction after the change.
   It runs with writes off (`query_only`, and the guard below), so it cannot write rows that
   no packet holds.

6. **"No foreign key"** (data.md 1 and 4.8) is read in both directions: a synced table
   declares none, and no other table declares one that refers to a synced table. A local
   table that referred to one would make an apply or a whole content's delete fail on a
   row of another stream.

7. **The caller's SQL inside a write** cannot end or split the store's transaction, change
   the schema, attach a database or set a pragma: SQLite's authorizer refuses such a
   statement while the caller's code runs. The design does not say this. Without it, data.md
   4.3 (one transaction, one packet) and 4.8 (the real schema is checked) could be undone by
   one `COMMIT` or `ALTER TABLE` inside a write. Migration steps are not guarded: DDL is
   their job.
