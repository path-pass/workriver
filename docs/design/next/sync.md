# next, revision 3.5: sync between machines, changing the page machine, upgrade

**Status: DIRECTION** for segments N5 and N6, **except section 5, which is FIXED NOW** (it
decides what a machine accepts and when it may serve; N1's tables carry it). The main
document is [README.md](README.md).

What this rests on is fixed in [data.md](data.md) (streams, packets, the whole content,
schema changes) and [inputs.md](inputs.md) (the gate that releases effects) and [delivery.md](delivery.md)
(what became of everything sent to an agent).

## 1. Topology

- The page machine is the hub. Only it opens connections, pulls and pushes.
- It forwards every machine's stream to the others. Every machine holds everything.
- It forwards and does not change another's stream. A machine's own stream is never
  rewritten from outside, whoever the page machine is.
- Other machines answer, and are not connected to each other.

| Receiver | Accepts |
|---|---|
| The page machine, from machine B | M(B) only |
| Machine B, from the page machine it remembers as the highest (section 5.2) | P, and M of every machine but B |
| A machine starting `workriver serve`, from the previous page machine, stopped | That machine's final P and its own stream (section 5.1) |
| Anyone, from anyone else | Nothing |

## 2. The connection

Sync runs inside each machine's daemon. A local commit, a peer notice or a connection
opening wakes the exchange. The daemon does not poll for changes.

As revision 3: one connection per machine, always open (an `ssh <target> workriver link`
child joined to the remote daemon's `/api/peer`), carrying the remote's "changed" notices,
the page machine's pulls and pushes, and an application-level ping. Measured on a kept-open
connection: one hop p95 13.7 ms, a round trip p95 24.0 ms. Notices and data on one
connection is an assumption to verify in N5 under a backlog. Offline is: the child is gone,
or the ping is not answered. Reconnect with back-off.

## 3. The exchange

```
hello      both ways: machine id, app version, schema version,
           the page machine it remembers as the highest: (number, machine),
           progress of every stream (seq, id) and whether its copy is based on the present schema
ping       either way
changed    remote → page machine: my stream has a new packet
pull       page machine → remote: your stream after my progress
push       page machine → remote: P and the other machines' streams after your progress;
           with every push of P, P's head
```

- **Versions first.** If the app or schema version differs, neither side syncs. Only sync
  stops: the team there works on.
- **The page machine next** (section 5.2).
- **Two ways to send, one format, one apply path** ([data.md](data.md) 5.3, 5.4):
  increments when the sender still holds every packet after the receiver's progress, the
  chain agrees and the receiver's copy is based on the present schema; the whole content
  when the receiver is new, is behind the retained packets, or is not based.
- **A disagreement is not a reason to send the whole content.** The same `seq` with another
  `id` under the same page machine is a divergence: stop and show. It is replaced only by
  the user's explicit repair (section 4), or, for P, by a page machine with a higher number.
- **The receiver's readiness** ([inputs.md](inputs.md) section 1.6) belongs to the session:
  it compares its P with the head that session reported last, and is cleared when the
  session fails or the peer's identity changes.
- Pull and push are independent.

N5 sends and applies a whole content in chunks. The link refuses an absurd frame length
before allocating for it. Measure peak memory on both sides as the stream grows: neither
side may need memory proportional to the whole content. During a large replacement, check
that a concurrent local write can use the single write connection without a long wait.
With sidecar notices arriving, also measure from a close's commit until the consumer
publishes it to the bound connection ([perf.md](perf.md) item 22).
The replacement still follows the rollback rules of [data.md](data.md) section 5.4.

## 4. Retention, stops, repair

As revision 3: a packet may be deleted once every registered machine has applied it; what is
kept for an offline machine is limited. When a stream stops the page says which it is: a gap
(asked again); packets no longer held (the whole content is sent); a conflict, a failed
check or a divergence (stopped). A retry of a packet below the retained floor cannot be
compared and is passed over; it changes nothing.

**Repair** is the user's explicit act on the page: "replace machine M's copy of stream S".
The page machine sends that one stream whole and the receiver replaces that one copy. It
never replaces a machine's own stream.

## 5. Changing the page machine — FIXED NOW

Any machine can be the page machine, **but only because the user runs `workriver serve` on
it by hand**, and that start checks. There is no transfer while the previous page machine
keeps running.

One operator is assumed: the user does not start the page service on two machines at once,
and does not start the old one again while a switch is under way.

### 5.1 What `workriver serve` does **[one-way]**

Two things are compared: **A**, the newest `hub` row in the project stream this machine has
applied; and **R**, the highest page machine this machine remembers having seen
(`meta.seen_hub_n`, `seen_hub_machine`), written before it ever acted on it. Both are
(number, machine).

When `workriver serve` starts on machine X, the first row that applies:

| What X finds | What happens |
|---|---|
| **R is higher than A, or the same number with another machine** | **X does not serve.** Its project stream is not the one of the page machine it has seen. It must first take P whole from that machine (rule 2 below); or, for the same number, the user must resolve the dispute (rule 3) |
| No `hub` row and nothing remembered | X is the first page machine: number 1, `how = first` |
| A names X (and R equals A) | X serves. On every such start, `sync` re-bases X's own P before writing or forwarding it ([data.md](data.md) section 5.5) |
| A names another machine Y. **Y is reachable and its page service is stopped** | X takes from Y its **final project stream** (as increments, or whole if Y no longer holds the packets) and **Y's own stream**, up to one watermark Y reports while stopped. Then X writes a `hub` row with the next number, `how = switch`, as the next packet of P, and serves |
| A names Y. **Y is reachable and still serving** | X refuses to start and says so: "Y is serving the page. Stop it there first" |
| A names Y. **Y cannot be reached** | X refuses, unless the user confirms an emergency (`workriver serve --emergency`). The confirmation shows up to which watermark X has P (that packet's time) and says that what Y wrote after it is lost, with the two costs of 5.3. Then X writes a `hub` row with the next number, `how = emergency`, and serves |

- **A clean stop of the page service** lets each manager finish its turn, closes the
  managers, and settles what was handed to them; then nothing is in progress. **A killed
  service** can leave deliveries `handed` or `taken`. The switch is the same in both
  cases: every delivery row that exists is kept. What waits for the role `manager` goes
  back to `unclaimed` and the new manager gets it; what waits for the old manager by name
  ends `moot`; what a killed service left in progress ends `unknown`, because the new page machine
  cannot read the old one's sidecar files
  ([delivery.md](delivery.md) rows 9 and 17a; [inputs.md](inputs.md) 4.10).
- X takes Y's own stream too, so that what X says about Y's agents (a manager closed, a
  request gone) comes from Y's facts and is never guessed.
- "Reachable" means X's ssh route to Y works and Y's daemon answers that it is not serving.
- **Emergency activation is for the page machine only.** A team machine that does not come
  back is handled by superseding its intents.

### 5.2 The three rules of the number **[one-way]**

1. **Every time a machine takes the role the number goes up by one**, in the `hub` row.
   Every machine remembers the highest page machine it has seen, number and machine, written
   before it acts on it, and **accepts project data only from that machine**. P from a lower
   number is refused. **The exchange verifies a push of P.** Before each packet commits,
   or before a whole replacement commits, the read-only check refuses a `hub` number above
   the announced one, or that number held by another machine. An earlier number is allowed
   because the announced row may arrive in the last packet. At the end of the push, the
   newest `hub` row must equal the announced (number, machine). If it does not, stop the
   stream for that peer and show the reason. Each packet has its own transaction.
2. **A page machine that sees a higher number stops its page service**, and does not serve
   again until it has taken P whole from that machine. This follows from 5.1's first row
   and needs no state of its own: what it remembers is above what it has applied. Its own
   machine stream is untouched.
3. **Two machines with the same number** (each activated in an emergency while apart) stop
   syncing with each other. **A third machine that sees both refuses project data from
   both** until one of them holds a higher number. So that this lasts: on seeing its
   remembered number held by another machine, a machine leaves the remembered pair as it is
   and sets a dispute mark for that number (`meta.hub_dispute`); while the mark stands it
   accepts project data from no holder of that number, the remembered one included; only
   remembering a higher number clears it. The user says which stays by running
   `workriver serve --keep` on it: allowed only on a machine that has itself seen such a
   dispute at its own number; it writes a `hub` row with the next number, `how = keep`. Rule
   2 does the rest.

What follows, without more rules:

- A machine that receives P from a higher number takes increments if they continue its own
  progress exactly; if not, it takes P whole. Either way it ends with that page machine's P.
- After P was replaced, a team whose intent is no longer in P is stopped like an abandoned
  one ([inputs.md](inputs.md) section 1.6).
- **What a team machine already executed is not undone because its input was voided.**

### 5.3 What an emergency costs

The rule is "void". The worst outcome is that something is said or handled twice. The first
version accepts that. There is no compensation: delivery rows of the voided tail are not carried over, nothing
is looked up, nothing lists what was lost, no claim is transferred.

Two costs are known and are not fixed:

1. **A message the old page machine had already handed to its manager is handed to the new
   manager again.** The delivery row that said `handed` was in the voided tail of P.
2. **What a team machine did on an input that was in the voided tail stays done, with
   nothing to show why.** A gate stays answered though its answer is gone; an agent stays
   closed though the order is gone. A delivery that still waited there for a thing that is gone ends `moot`,
   `input_lost`; one already handed ends by its evidence ([delivery.md](delivery.md) section 7).

The confirmation before an emergency says both.

### 5.4 What is not here

No chain of handover records and no validation of one; no rules for the moment of a
handover; no "set aside" state (what a machine remembers against what it has applied is
enough); no list of inputs lost in an emergency; no reconciling of deliveries after one; no
taking a longer tail of P from other machines before an emergency.

## 6. Upgrade

Manual, machine by machine:

1. **Sync clean** (best effort).
2. **Each machine upgrades** and runs the same migration locally.
3. **Reconnect. Every stream is sent whole once**, each beginning at its writer: the page
   machine sends P; it pulls each machine's own stream whole and forwards that. Then
   increments resume. **Being re-based does not excuse a disagreement**: a whole content
   whose watermark is the receiver's `seq` with another `id` is still a divergence.

A machine on another version than the page machine's is marked on the machine page and does
not sync. Its team keeps working on its own stream.

## 7. What is not synced

Code goes through git only. A code diff is computed on the line's team's machine, at the
place of the line's repository there ([data.md](data.md) section 6.1). An attachment's bytes, an agent's
output, an approval request's full text and machine load are fetched on demand over separate
exec channels, each authorized as the object it reads ([permissions.md](permissions.md)
section 7.2).

**Premise**: a repository worked on from several machines records a remote URL they all
reach. A repository that records a local path lives on that machine only.
