# next, revision 3.1: sync between machines, changing the page machine, upgrade

**Status: DIRECTION** for segments N5 and N6, **except section 5's three rules of the page
machine number, which are FIXED NOW** (they decide what a machine accepts and N1's tables
carry them). The main document is [README.md](README.md).

What this rests on is fixed in [data.md](data.md) (streams, packets, the whole content,
schema changes) and [inputs.md](inputs.md) (the gate that releases effects, receipts).

## 1. Topology

- The page machine is the hub. Only it opens connections, pulls and pushes.
- It forwards every machine's stream to the others. Every machine holds everything.
- It forwards and does not change another's stream.
- Other machines answer, and are not connected to each other.

| Receiver | Accepts |
|---|---|
| The page machine, from machine B | M(B) only |
| Machine B, from the page machine with the highest number B has seen | P, and M of every machine but B |
| A machine about to take the role, from the previous page machine, stopped | The rest of P (section 5.1) |
| Anyone, from anyone else | Nothing |

## 2. The connection

As revision 3: one connection per machine, always open (an `ssh <target> workriver link`
child joined to the remote daemon's `/api/peer`), carrying the remote's "changed" notices and
the page machine's pulls and pushes. Measured on a kept-open connection: one hop p95 13.7 ms,
a round trip p95 24.0 ms. Notices and data on one connection is an assumption to verify in
N5 under a backlog. Offline is: the child is gone, or the remote does not answer an
application-level ping. Reconnect with back-off. N5's acceptance covers a connection killed
mid-transfer, a remote reboot, a killed remote daemon, a black hole, an ssh that stays up
with a dead daemon.

## 3. The exchange

```
hello      both ways: machine id, app version, schema version,
           the page machine number it holds and whose it is,
           progress of every stream (seq, id) and whether its copy is based on the present schema
changed    remote → page machine: my stream has a new packet
pull       page machine → remote: your stream after my progress
push       page machine → remote: P and the other machines' streams after your progress;
           with every push of P, P's head
```

- **Versions first.** If the app or schema version differs, neither side syncs. Only sync
  stops: the team there works on.
- **The page machine number next** (section 5).
- **Two ways to send, one format, one apply path** ([data.md](data.md) 5.3, 5.4):
  increments when the sender still holds every packet after the receiver's progress and the
  chain agrees and the receiver's copy is based on the present schema; else the whole
  content at the sender's watermark, then increments.
- A machine's own stream is never replaced from outside.
- **The receiver's readiness** ([inputs.md](inputs.md) section 1.6) compares its P with the
  head the page machine reported **last**, not with the one in `hello`.
- Pull and push are independent.

## 4. Retention, stops, repair

As revision 3: a packet may be deleted once every registered machine has applied it; what is
kept for an offline machine is limited; when a stream stops the page says whether it is a gap
(asked again), packets no longer held (the whole content is sent), a conflict or a failed
check (stopped; the user may order that copy replaced by a whole content), a divergence, or
a lost only copy. A retry of a packet below the retained floor cannot be compared and is
passed over; it changes nothing. While a stream is stopped the others go on.

## 5. Changing the page machine

Any machine can be the page machine, **but only because the user runs `workriver serve` on
it by hand**, and that start checks. There is no transfer while the previous page machine
keeps running.

### 5.1 The two cases **[one-way]**

When `workriver serve` starts on machine X:

| What X finds | What happens |
|---|---|
| The newest `hub` row X has names X | X serves. (An ordinary restart.) |
| No `hub` row anywhere | X is the first page machine: `n = 1`, `how = first` |
| It names another machine Y. **Y is reachable and its page service is stopped** | X pulls from Y what Y has of P beyond X's progress. Then X writes a `hub` row with `n + 1`, `how = switch`, as the next packet of P, and serves. **Nothing is lost and nothing is in flight** |
| It names Y. **Y is reachable and still serving** | X refuses to start and says so: "Y is serving the page. Stop it there first" |
| It names Y. **Y cannot be reached** | X refuses, unless the user confirms an emergency (`workriver serve --emergency`). The confirmation shows up to which watermark X has P (that packet's time) and says that what Y wrote after it is lost. Then X writes a `hub` row with `n + 1`, `how = emergency`, and serves |

- The managers stop with the page service and start with it. So when a page service is
  stopped, no manager is running and no turn of one is in progress.
- "Reachable" means X's ssh route to Y works and Y's daemon answers.
- **Emergency activation is for the page machine only.** A team machine that does not come
  back is handled by superseding its intents.

### 5.2 The three rules of the number — FIXED NOW **[one-way]**

1. **Every time a machine takes the role the number goes up by one**, in the `hub` row,
   which is synced. Every machine remembers the highest number it has seen
   (`meta.seen_hub_n`, written before it acts on it) and **accepts project data only from
   the machine that holds that number**. P from a lower number is refused.
2. **A page machine that sees a higher number stops its page service**, drops what it has of
   P that the other does not, and takes P whole from the other
   ([data.md](data.md) section 5.4). Until that whole content is applied it does not serve
   and takes up no input. Its own machine stream is untouched.
3. **Two machines with the same number** (each activated in an emergency while apart) stop
   syncing with each other and ask the user which stays. The user answers by running
   `workriver serve --keep` on that one: it takes the next number, and rule 2 does the rest.

What follows from them, without more rules:

- A machine that receives P from a higher number takes increments if they line up with its
  progress; if not, it takes P whole. Either way it ends with that page machine's P.
- After P was replaced, a team whose intent is no longer in P is stopped like an abandoned
  one ([inputs.md](inputs.md) section 1.6).
- **What a team machine already executed is not undone because its input was voided.**

### 5.3 What an emergency costs

The rule is "void". The worst outcome is that something is said or handled twice. The first
version accepts that. There is no compensation: old receipts are not carried over, nothing
lists what was lost, no claim is transferred.

Two costs are known and are not fixed:

1. **A message the old page machine had already handed to its manager is handed to the new
   manager again.** The receipt of the first hand-over was in the voided tail of P. Nothing
   shows the first.
2. **What a team machine did on an input that was in the voided tail stays done, with
   nothing to show why.** A gate stays answered though its answer is gone; an agent stays
   closed though the order is gone. An action that was still in flight there ends "cannot be
   confirmed: the input is gone" on that machine, and the page has no input to show it on.

The confirmation before an emergency says both.

### 5.4 What revision 3 had and this model removes

The chain of handover records and its validation at every exchange; the rules for the moment
of a handover (deliveries accepted but not issued at the cut, a running manager made quiet);
a durable "set aside" state; a list of inputs lost in an emergency that had taken effect; any
reconciling of receipts after an emergency; taking a longer tail of P from other machines
before an emergency activation.

## 6. Upgrade

Manual, machine by machine:

1. **Sync clean** (best effort).
2. **Each machine upgrades** and runs the same migration locally. It converts its tables,
   the rows it wrote while offline included, and deletes its packets.
3. **Reconnect. Every stream is sent whole once**, each beginning at its writer: the page
   machine sends P; it pulls each machine's own stream whole and forwards that. Then
   increments resume.

A machine on another version than the page machine's is marked on the machine page and does
not sync. Its team keeps working.

## 7. What is not synced

As revision 3: code goes through the git remote only; a code diff is computed on the site's
machine; an attachment's bytes, an agent's output, an approval request's full text and
machine load are fetched on demand over separate exec channels, each authorized as the
object it reads ([permissions.md](permissions.md)).

**Premise**: a project worked on from several machines has a git remote they all reach.
