# next, revision 3: sync between machines, handover, emergency activation, upgrade

**Status: DIRECTION** for segments N5 and N6. It is detailed and reviewed on its own before
those segments start. The main document is [README.md](README.md).

What this direction rests on is **fixed now**, in [data.md](data.md): the two kinds of
stream (section 1), the writer of every record (section 2), the packet and progress tables
(section 5.1), the check (5.2), the apply (5.3), the whole content of a stream (5.4), schema
changes (5.5); and in [inputs.md](inputs.md): what a receipt means and which machine may
write it. Nothing below needs a table changed.

## 1. Topology

- The page machine is the hub. Only it opens connections, pulls and pushes.
- It forwards every machine's stream to the others. In the end every machine holds
  everything.
- It forwards and does not change another's stream.
- Other machines answer, and are not connected to each other.

What a machine accepts:

| Receiver | Accepts |
|---|---|
| The page machine, from machine B | M(B) only |
| Machine B, from the page machine it has on record | P, and M of every machine but B |
| Anyone, from anyone else | Nothing (but see the handover, section 5.1) |

## 2. The connection

One connection per machine, always open: an `ssh <target> workriver link` child whose
standard streams are joined to the remote daemon's `/api/peer` WebSocket. It carries the
remote's "changed" notices and the page machine's pulls and pushes, nothing else.

- Measured (the sync probe, a real link to Tokyo, a 200 MB database): on a connection kept
  open, one hop p95 13.7 ms and a round trip through a consumer p95 24.0 ms; opening a new
  exec channel on a shared ssh master for each exchange, about 214 ms. So the connection
  stays open.
- That probe had the notice on a second connection. **One connection for both is an
  assumption to verify in N5**: short messages and wake-ups must keep their tiers while a
  backlog or a whole content is being sent. Batches are bounded and fair between streams.
- Large things travel on other channels (section 7).
- Offline is: the child is gone, or the remote does not answer an application-level ping on
  the connection (an ssh that is up while the daemon behind it is not must count as
  offline). ssh keep-alive bounds a black-holed link to about 30 seconds.
- Reconnect with back-off (2 s doubling to 60 s; at once after the machine wakes; at once on
  the user's "reconnect").
- In the probe two remote hosts lost ssh mid-test, cause unknown. N5's acceptance covers a
  connection killed mid-transfer, a remote reboot, a killed remote daemon, a black hole, and
  an ssh that stays up with a dead daemon.

## 3. The exchange

```
hello      both ways: machine id, app version, schema version, the page machine on record,
           progress of every stream (seq, id)
changed    remote → page machine: my stream has a new packet
pull       page machine → remote: your stream after my progress
push       page machine → remote: P and the other machines' streams after your progress
```

- **Versions first.** If the app or schema version differs, neither side syncs; the page
  shows both versions on that machine and its intents. Only sync stops: the team there works
  on.
- **Two ways to send, one format, one apply path** ([data.md](data.md) sections 5.3, 5.4):
  - increments, when the sender still holds every packet after the receiver's progress and
    the chains agree;
  - else the whole content of that stream at the sender's watermark, then increments.
- The whole content serves a new machine, a machine offline past the retention limit, a
  machine across an upgrade, and a machine whose project-level data must be replaced.
- A machine's own stream is never replaced from outside.
- After the push at a (re)connect has brought the remote's P to the head reported in
  `hello`, the remote takes up inputs ([inputs.md](inputs.md) section 1.6).
- Pull and push are independent: a failure of one direction does not stop the other.

## 4. Retention, stops, repair

- A packet may be deleted once every registered machine has applied it. The page machine
  knows every machine's progress and tells each how far it may delete.
- What is kept for an offline machine is limited (a count or an age, **[two-way]**). Past
  it, that machine gets whole contents when it returns. What it owns stays its own.
- So the packet table is bounded, and there is no growth "for ever".

When sync of a stream stops, the page says which of these it is (round 2's P2-3):

| What happened | What the system does | What the user sees and does |
|---|---|---|
| A gap in `seq` | Asks again from its progress | Nothing, unless it repeats |
| The sender no longer has the packets | Sends the whole content | Nothing |
| A conflict or a failed check at apply | Stops that stream for that peer. Keeps the packet for diagnosis. Does not overwrite | The stream, the table and row, the last good watermark. The user may order "replace this machine's copy of that stream": a whole content from the page machine |
| The same `seq` with another `id` (diverged) | Stops | The same; for P see section 5.3 |
| The only holder of a stream has lost data | Nothing can be sent | The last good watermark and which machine is frozen |

While a stream is stopped the other streams go on, and what depends on the stopped one is
marked stale.

## 5. The page machine: handover and emergency activation

The newest `hub` row says who the page machine is. There is no arbitration: no epochs, no
list of the loser's changes, no handling of two machines both taking over. The two paths
below make the old machine stop first, or void its tail.

### 5.1 Normal handover (the old page machine A is online)

The user, on A: "hand the page to B".

1. Pre-check: B reports whether it has an ssh route to every machine. The user fills in
   what is missing, on B.
2. A prompts each manager once to record unfinished things as `todo`, then closes the
   managers and makes the page read-only. From here A refuses new writes to P.
3. A writes the handover as the last packet of P that it writes: a `hub` row naming B.
   It is on disk: after a restart A reads it and knows it is no longer the page machine.
4. A pushes everything to B until B confirms that packet. This step is retried; it has no
   cancel.
5. On applying that packet B is the page machine: it starts the page and the managers,
   continues P from the next `seq`, connects to the other machines.
6. A machine C that still has A on record accepts from B only the continuation of P from
   its own progress, **after checking** that the continuation contains the handover packet
   naming B.

To settle in N6 (round 2's P1-8): the exact stop point and what a crash before step 3 means
(A is still the page machine and reopens); that the only thing A may still do after step 3
is repeat step 4, and B confirms a repeat; proof that the managers and any merge in progress
have ended or are known interrupted before step 3.

### 5.2 Emergency activation (A will not come back)

The user, on B: `workriver hub activate --emergency`.

- B first reads the P progress of every machine it can reach. From a machine whose P is a
  longer continuation **of the same chain** as B's, B takes the missing packets.
- The confirmation shows: up to which watermark B has data (the packet's time), and that
  everything A wrote after it is lost.
- B writes a `hub` row naming itself, `how = emergency`, as the next packet of P, and starts
  the page and the managers.
- Other machines accept B on that packet. This rests on the user's confirmation on B;
  workriver does not verify that A is gone.

**What is void**: the whole unsynced tail of A's project stream — the manager's project-level
changes, the user's inputs, the user's and the manager's words in channels. When unsure,
void. **What stays**: everything that had synced before the watermark. **What is not
undone**: facts outside — a result already executed on a team machine and its receipt, merged
code. Receipts whose input is gone are listed ([inputs.md](inputs.md) section 4.11).

### 5.3 The old machine returns

A returns still believing it is the page machine. When B connects:

1. A's P differs from B's after the watermark, and B's P holds the emergency packet.
2. A stops the page and the managers and writes P no more.
3. A's copy of P is replaced by the whole content of P from B
   ([data.md](data.md) section 5.4): one transaction, all or nothing; until it commits A
   shows itself as "set aside", not as a page.
4. A's own machine stream is untouched and is pulled from where B's progress stands.
5. A team on A whose intent is no longer in P is stopped as if abandoned; what it did
   remains in M(A).

The same holds for any machine that was unreachable at the activation and holds a different
tail of P.

If A was in fact alive and in use, two machines wrote and merged for a while. workriver
does not handle that. The command's confirmation says so.

## 6. Upgrade

Manual, machine by machine, in three steps:

1. **Sync clean** (best effort): let every machine catch up.
2. **Each machine upgrades** and runs the same migration locally. The migration converts
   its tables, the rows it wrote while offline included, and deletes its packets.
3. **Reconnect.** Machines that were in step continue with increments. For a machine that
   was not, both sides send whole contents once; then increments resume.

A machine on another version than the page machine's is marked on the machine page and does
not sync. Its team keeps working.

## 7. What is not synced

| Thing | Where it is | How it is seen |
|---|---|---|
| Code | git | Through the git remote only. workriver carries no code |
| A code diff | The site's repository | The page machine runs git there through scan's ssh runner |
| An attachment's bytes | `attachment.held_by` | Fetched on demand |
| An agent's output; an approval request's full text | The agent's machine | Fetched on demand; followed while open |
| Machine load | Each machine's own samples | Fetched on demand |

Fetching uses separate exec channels on the shared ssh master (`ssh <target> workriver fetch
…`), never the sync connection. A fetch is authorized as the object it reads
([runtime.md](runtime.md) section 4.2). When the machine is offline the page says so in
place.

**Premise**: a project worked on from several machines has a git remote they all reach. A
project without one can be used on one machine only.
